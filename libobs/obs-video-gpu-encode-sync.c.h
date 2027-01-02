/******************************************************************************
    Copyright (C) 2023 by Lain Bailey <lain@obsproject.com>

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

/* The keyed-mutex hand-off of gpu_encode_thread()'s parallel jobs (#6573),
 * moved out of obs-video-gpu-encode.c.h (#7707). A job that did not advance
 * the keyed mutex waits until the job before it has finished its encode
 * call; every job marks itself done when its encode call has returned. */

#include "libobs/build/libobs.pch.h"

struct gpu_encode_sync {
	pthread_mutex_t mutex;
	pthread_cond_t cond;
	DARRAY(bool) encode_done;
	size_t waiters;
};

struct gpu_encode_sync *obs_gpu_encode_sync_create(void)
{
	struct gpu_encode_sync *sync = bzalloc(sizeof(*sync));

	if (pthread_mutex_init(&sync->mutex, NULL) != 0) {
		bfree(sync);
		return NULL;
	}
	if (pthread_cond_init(&sync->cond, NULL) != 0) {
		pthread_mutex_destroy(&sync->mutex);
		bfree(sync);
		return NULL;
	}
	return sync;
}

void obs_gpu_encode_sync_begin(struct gpu_encode_sync *sync, size_t jobs)
{
	da_resize(sync->encode_done, jobs);
	if (jobs)
		memset(sync->encode_done.array, 0, jobs * sizeof(bool));
	sync->waiters = 0;
}

void obs_gpu_encode_sync_wait_predecessor(struct gpu_encode_sync *sync, size_t job_index)
{
	pthread_mutex_lock(&sync->mutex);
	sync->waiters++;
	while (job_index > 0 && !sync->encode_done.array[job_index - 1])
		pthread_cond_wait(&sync->cond, &sync->mutex);
	sync->waiters--;
	pthread_mutex_unlock(&sync->mutex);
}

void obs_gpu_encode_sync_done(struct gpu_encode_sync *sync, size_t job_index)
{
	pthread_mutex_lock(&sync->mutex);
	sync->encode_done.array[job_index] = true;
	if (sync->waiters > 0)
		pthread_cond_broadcast(&sync->cond);
	pthread_mutex_unlock(&sync->mutex);
}

void obs_gpu_encode_sync_destroy(struct gpu_encode_sync *sync)
{
	if (!sync)
		return;

	pthread_cond_destroy(&sync->cond);
	pthread_mutex_destroy(&sync->mutex);
	da_free(sync->encode_done);
	bfree(sync);
}
