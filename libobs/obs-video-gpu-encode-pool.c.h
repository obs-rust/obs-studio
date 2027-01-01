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

/* The worker threads of gpu_encode_thread() (#6573), moved out of
 * obs-video-gpu-encode.c.h (#7707). gpu_encode_thread() runs the first job
 * of a frame itself and hands each other job to one worker; a worker keeps
 * its thread for the next frame. The job is a callback with an index, so
 * the pool knows nothing of encoders. */

#include "libobs/build/libobs.pch.h"

struct gpu_encode_worker {
	pthread_t thread;
	os_sem_t *start_sem;
	os_sem_t *done_sem;
	gpu_encode_pool_job_t job;
	void *param;
	size_t job_index;
	volatile bool stop;
	bool started;
};

struct gpu_encode_pool {
	DARRAY(struct gpu_encode_worker *) workers;
};

static void *gpu_encode_worker_thread(void *data)
{
	struct gpu_encode_worker *worker = data;

	os_set_thread_name("obs gpu encode worker");

	while (os_sem_wait(worker->start_sem) == 0) {
		if (os_atomic_load_bool(&worker->stop))
			break;

		worker->job(worker->param, worker->job_index);

		os_sem_post(worker->done_sem);
	}

	return NULL;
}

struct gpu_encode_pool *obs_gpu_encode_pool_create(void)
{
	return bzalloc(sizeof(struct gpu_encode_pool));
}

bool obs_gpu_encode_pool_ensure(struct gpu_encode_pool *pool, size_t needed)
{
	while (pool->workers.num < needed) {
		struct gpu_encode_worker *w = bzalloc(sizeof(*w));
		if (os_sem_init(&w->start_sem, 0) != 0) {
			bfree(w);
			return false;
		}
		if (os_sem_init(&w->done_sem, 0) != 0) {
			os_sem_destroy(w->start_sem);
			bfree(w);
			return false;
		}
		if (pthread_create(&w->thread, NULL, gpu_encode_worker_thread, w) != 0) {
			os_sem_destroy(w->done_sem);
			os_sem_destroy(w->start_sem);
			bfree(w);
			return false;
		}
		w->started = true;
		da_push_back(pool->workers, &w);
	}
	return true;
}

void obs_gpu_encode_pool_run(struct gpu_encode_pool *pool, size_t count, gpu_encode_pool_job_t job, void *param)
{
	if (!count)
		return;

	for (size_t j = 1; j < count; j++) {
		struct gpu_encode_worker *w = pool->workers.array[j - 1];
		w->job = job;
		w->param = param;
		w->job_index = j;
		os_sem_post(w->start_sem);
	}

	job(param, 0);

	for (size_t j = 1; j < count; j++)
		os_sem_wait(pool->workers.array[j - 1]->done_sem);
}

void obs_gpu_encode_pool_destroy(struct gpu_encode_pool *pool)
{
	if (!pool)
		return;

	for (size_t i = 0; i < pool->workers.num; i++) {
		struct gpu_encode_worker *w = pool->workers.array[i];
		if (w->started) {
			os_atomic_set_bool(&w->stop, true);
			os_sem_post(w->start_sem);
			pthread_join(w->thread, NULL);
		}
		if (w->done_sem)
			os_sem_destroy(w->done_sem);
		if (w->start_sem)
			os_sem_destroy(w->start_sem);
		bfree(w);
	}
	da_free(pool->workers);
	bfree(pool);
}
