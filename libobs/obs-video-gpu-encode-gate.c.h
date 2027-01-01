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

/* The teardown gate of a mix's GPU encoders, moved out of the mix
 * (obs-gpu-encode-start-stop.c.h, obs-video-mix-init.c.h,
 * obs-video-free.c.h, #7707): the lifecycle mutex, the teardown condition,
 * the tearing-down flag and the count of stops that still wait for the pool
 * to go inactive (#7093). NULL does nothing, is not tearing down, has no
 * waiter, and waiting on it fails. */

#include "libobs/build/libobs.pch.h"

struct gpu_encode_gate {
	pthread_mutex_t mutex;
	pthread_cond_t cond;
	bool tearing_down;
	long stop_waiters;
};

struct gpu_encode_gate *obs_gpu_encode_gate_create(void)
{
	struct gpu_encode_gate *gate = bzalloc(sizeof(struct gpu_encode_gate));

	if (pthread_mutex_init(&gate->mutex, NULL) != 0) {
		bfree(gate);
		return NULL;
	}
	if (pthread_cond_init(&gate->cond, NULL) != 0) {
		pthread_mutex_destroy(&gate->mutex);
		bfree(gate);
		return NULL;
	}
	gate->tearing_down = false;
	return gate;
}

void obs_gpu_encode_gate_destroy(struct gpu_encode_gate *gate)
{
	if (!gate)
		return;

	pthread_cond_destroy(&gate->cond);
	pthread_mutex_destroy(&gate->mutex);
	bfree(gate);
}

void obs_gpu_encode_gate_lock(struct gpu_encode_gate *gate)
{
	if (gate)
		pthread_mutex_lock(&gate->mutex);
}

void obs_gpu_encode_gate_unlock(struct gpu_encode_gate *gate)
{
	if (gate)
		pthread_mutex_unlock(&gate->mutex);
}

bool obs_gpu_encode_gate_wait(struct gpu_encode_gate *gate)
{
	return gate && pthread_cond_wait(&gate->cond, &gate->mutex) == 0;
}

bool obs_gpu_encode_gate_wake(struct gpu_encode_gate *gate)
{
	return !gate || pthread_cond_broadcast(&gate->cond) == 0;
}

bool obs_gpu_encode_gate_tearing_down(struct gpu_encode_gate *gate)
{
	return gate && gate->tearing_down;
}

void obs_gpu_encode_gate_set_tearing_down(struct gpu_encode_gate *gate, bool tearing_down)
{
	if (gate)
		gate->tearing_down = tearing_down;
}

void obs_gpu_encode_gate_add_waiter(struct gpu_encode_gate *gate)
{
	if (gate)
		gate->stop_waiters++;
}

bool obs_gpu_encode_gate_remove_waiter(struct gpu_encode_gate *gate)
{
	return gate && --gate->stop_waiters == 0;
}

bool obs_gpu_encode_gate_has_waiters(struct gpu_encode_gate *gate)
{
	return gate && gate->stop_waiters != 0;
}
