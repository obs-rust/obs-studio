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

/* One frame's jobs of gpu_encode_thread(), moved out of
 * obs-video-gpu-encode.c.h (#7707): the keyed-mutex key chain, the choice
 * between one job, the pool and the sequential fallback, and the send-offs
 * the parallel jobs deferred to after the join. */

#include "libobs/build/libobs.pch.h"

/* The key an encoder hands on, never its own lock key: an encoder that leaves
 * the lock key in place has discarded its input. The two would both be 0 for
 * the only encoder of a repeated frame. */
static uint64_t gpu_encode_next_key(size_t lock_count, size_t num_encoders, uint64_t lock_key)
{
	const uint64_t next_key = obs_encoder_gpu_gates_next_key(lock_count, num_encoders, lock_key);
	return next_key != lock_key ? next_key : lock_key + 1;
}

/* A pooled job: run_job() with the frame's sync, if any. */
struct gpu_encode_dispatch_pooled {
	const struct gpu_encode_dispatch *d;
	struct gpu_encode_sync *sync;
};

static void gpu_encode_dispatch_pool_job(void *param, size_t index)
{
	const struct gpu_encode_dispatch_pooled *pooled = param;
	pooled->d->run_job(pooled->d->param, index, pooled->sync, true);
}

uint64_t obs_gpu_encode_dispatch(const struct gpu_encode_dispatch *d)
{
	void *param = d->param;
	const size_t num_jobs = d->num_jobs;
	uint64_t lock_key = d->lock_key;
	uint64_t next_key = d->lock_key;

	for (size_t j = 0; j < num_jobs; j++) {
		struct gpu_encode_job_state *job = d->job(param, j);
		next_key = gpu_encode_next_key(j + 1, d->num_encoders, next_key);
		job->lock_key = lock_key;
		job->expected_next_key = next_key;
		job->actual_next_key = next_key;
		lock_key = next_key;
	}

	if (num_jobs == 1) {
		d->run_job(param, 0, NULL, false);
		next_key = d->job(param, 0)->actual_next_key;
	} else if (num_jobs > 1) {
		for (size_t j = 0; j < num_jobs; j++)
			d->job(param, j)->has_successor = (j + 1 < num_jobs);

		d->mark_shared(param);

		bool can_parallel = (d->sync || !d->shared_handle) && obs_gpu_encode_pool_ensure(d->pool, num_jobs - 1);

		if (can_parallel) {
			const bool sync_active = d->shared_handle;
			if (sync_active)
				obs_gpu_encode_sync_begin(d->sync, num_jobs);

			struct gpu_encode_dispatch_pooled pooled = {.d = d, .sync = sync_active ? d->sync : NULL};
			obs_gpu_encode_pool_run(d->pool, num_jobs, gpu_encode_dispatch_pool_job, &pooled);

			for (size_t j = 0; j < num_jobs; j++) {
				struct gpu_encode_job_state *job = d->job(param, j);
				if (!job->send_off_done) {
					d->send_off(param, j);
					job->send_off_done = true;
				}
			}

			next_key = d->job(param, num_jobs - 1)->actual_next_key;
		} else {
			/* Fallback when worker creation failed: run sequentially with
			 * chained keyed-mutex handoff identical to single-threaded path. */
			uint64_t seq_lock_key = d->lock_key;
			uint64_t seq_next_key = d->lock_key;
			for (size_t j = 0; j < num_jobs; j++) {
				struct gpu_encode_job_state *job = d->job(param, j);
				seq_next_key = gpu_encode_next_key(j + 1, d->num_encoders, seq_next_key);
				job->lock_key = seq_lock_key;
				job->expected_next_key = seq_next_key;
				job->actual_next_key = seq_next_key;
				job->has_successor = false;
				job->shares_output = false;
				job->shares_non_interleaved_output = false;
				d->run_job(param, j, NULL, false);
				seq_lock_key = job->actual_next_key;
				seq_next_key = job->actual_next_key;
			}
			next_key = seq_next_key;
		}
	}

	return next_key;
}
