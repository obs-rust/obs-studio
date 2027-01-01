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

/* The signals of a mix's GPU encode thread, moved out of the mix
 * (obs-video.c.h, obs-video-gpu-encode.c.h, obs-gpu-encode-start-stop.c.h,
 * #7707): the semaphore the render posts once per queued frame, the stop flag
 * that ends the thread's loop, and the manual event that is set while the
 * thread is not encoding, which a stopping encoder waits on. It is created
 * idle (init_gpu_encoding() set the event right after it started the thread).
 * NULL does nothing, and waiting on it returns at once (false). */

#include "libobs/build/libobs.pch.h"

struct gpu_encode_signal {
	os_sem_t *wake;
	os_event_t *idle;
	volatile bool stop;
};

void obs_gpu_encode_signal_destroy(struct gpu_encode_signal *signal)
{
	if (!signal)
		return;

	if (signal->wake)
		os_sem_destroy(signal->wake);
	if (signal->idle)
		os_event_destroy(signal->idle);
	bfree(signal);
}

struct gpu_encode_signal *obs_gpu_encode_signal_create(void)
{
	struct gpu_encode_signal *signal = bzalloc(sizeof(struct gpu_encode_signal));

	if (os_sem_init(&signal->wake, 0) != 0 || os_event_init(&signal->idle, OS_EVENT_TYPE_MANUAL) != 0) {
		obs_gpu_encode_signal_destroy(signal);
		return NULL;
	}

	os_event_signal(signal->idle);
	return signal;
}

void obs_gpu_encode_signal_post(struct gpu_encode_signal *signal)
{
	if (signal)
		os_sem_post(signal->wake);
}

bool obs_gpu_encode_signal_wait(struct gpu_encode_signal *signal)
{
	if (!signal || os_sem_wait(signal->wake) != 0)
		return false;

	return !os_atomic_load_bool(&signal->stop);
}

void obs_gpu_encode_signal_stop(struct gpu_encode_signal *signal)
{
	if (!signal)
		return;

	os_atomic_set_bool(&signal->stop, true);
	os_sem_post(signal->wake);
}

void obs_gpu_encode_signal_busy(struct gpu_encode_signal *signal)
{
	if (signal)
		os_event_reset(signal->idle);
}

void obs_gpu_encode_signal_idle(struct gpu_encode_signal *signal)
{
	if (signal)
		os_event_signal(signal->idle);
}

void obs_gpu_encode_signal_wait_idle(struct gpu_encode_signal *signal)
{
	if (signal)
		os_event_wait(signal->idle);
}
