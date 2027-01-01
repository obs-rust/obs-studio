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

/* The thread of a mix's GPU encode loop, moved out of the mix
 * (obs-video-gpu-encode.c.h, #7707): init_gpu_encoding() started it with
 * pthread_create() into the mix's pthread_t and set
 * gpu_encode_thread_initialized; stop_gpu_encoding_thread() joined it and
 * cleared the flag. A handle is a started thread; NULL is none. */

#include "libobs/build/libobs.pch.h"

struct gpu_encode_thread_handle {
	pthread_t thread;
};

struct gpu_encode_thread_handle *obs_gpu_encode_thread_start(gpu_encode_thread_fn fn, void *param)
{
	struct gpu_encode_thread_handle *thread = bzalloc(sizeof(struct gpu_encode_thread_handle));

	if (pthread_create(&thread->thread, NULL, fn, param) != 0) {
		bfree(thread);
		return NULL;
	}
	return thread;
}

void obs_gpu_encode_thread_join(struct gpu_encode_thread_handle *thread)
{
	if (!thread)
		return;

	pthread_join(thread->thread, NULL);
	bfree(thread);
}
