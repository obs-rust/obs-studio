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

#include "libobs/build/libobs.pch.h"

void handle_encoder_group_reconfigure_request(obs_encoder_t *encoder);

_Static_assert(OBS_ENCODER_GPU_GATES_WAIT_FRAMES_FLUSHED == NUM_ENCODE_TEXTURE_FRAMES_TO_WAIT,
	       "NUM_ENCODE_TEXTURE_FRAMES_TO_WAIT");
_Static_assert(OBS_ENCODER_GPU_GATES_FORMAT_P010 == VIDEO_FORMAT_P010, "VIDEO_FORMAT_P010");

#define NBSP "\xC2\xA0"
static const char *gpu_encode_frame_name = "gpu_encode_frame";
static const uint32_t gpu_encode_invalid_handle = UINT32_MAX;

struct gpu_encode_job {
	obs_encoder_t *encoder;
	struct obs_tex_frame tf;
	uint64_t lock_key;
	uint64_t expected_next_key;
	uint64_t actual_next_key;
	struct encoder_packet pkt;
	bool received;
	bool success;
	bool send_off_done;
	bool shares_output;
	bool shares_non_interleaved_output;
	bool has_successor;
};

struct gpu_encode_output_ref {
	struct obs_output *output;
	size_t job_index;
	bool non_interleaved;
};

struct gpu_encode_frame_sync {
	pthread_mutex_t mutex;
	pthread_cond_t cond;
	bool *encode_done;
	size_t waiters;
	bool active;
};

struct gpu_encode_worker {
	pthread_t thread;
	os_sem_t *start_sem;
	os_sem_t *done_sem;
	struct gpu_encode_job *job;
	struct gpu_encode_frame_sync *sync;
	size_t job_index;
	volatile bool stop;
	bool started;
};

struct gpu_encode_pool {
	DARRAY(struct gpu_encode_worker *) workers;
};

/* The key an encoder hands on, never its own lock key: an encoder that leaves
 * the lock key in place has discarded its input. The two would both be 0 for
 * the only encoder of a repeated frame. */
static uint64_t gpu_encode_next_key(size_t lock_count, size_t num_encoders, uint64_t lock_key)
{
	const uint64_t next_key = obs_encoder_gpu_gates_next_key(lock_count, num_encoders, lock_key);
	return next_key != lock_key ? next_key : lock_key + 1;
}

static void gpu_encode_run_job(struct gpu_encode_job *job, struct gpu_encode_frame_sync *sync, size_t job_index)
{
	obs_encoder_t *encoder = job->encoder;
	uint64_t next_key = job->expected_next_key;
	bool received = false;
	bool success = false;

	/* Get the frame encode request timestamp. This
	 * needs to be read just before the encode request.
	 */
	uint64_t fer_ts = os_gettime_ns();

	profile_start(gpu_encode_frame_name);
	const uint64_t profiler_start = obs_encoder_profiler_begin();
	if (encoder->info.encode_texture2) {
		struct encoder_texture tex = {0};

		tex.handle = job->tf.handle;
		tex.tex[0] = job->tf.tex;
		tex.tex[1] = job->tf.tex_uv;
		tex.tex[2] = NULL;
		success = encoder->info.encode_texture2(encoder->context.data, &tex, encoder->cur_pts, job->lock_key,
							&next_key, &job->pkt, &received);
	} else {
		success = encoder->info.encode_texture(encoder->context.data, job->tf.handle, encoder->cur_pts,
						       job->lock_key, &next_key, &job->pkt, &received);
	}
	obs_encoder_profiler_end(encoder, profiler_start);
	profile_end(gpu_encode_frame_name);

	/* Read before the key is advanced below. A packet received by the same
	 * call is an older frame's. */
	const bool discarded = success && next_key == job->lock_key;

	/* On keyed-mutex hosts (shared handle valid), if an encoder returns
	 * without advancing the keyed mutex while a downstream encoder waits on
	 * expected_next_key (= lock_key + 1), wait for predecessors to finish
	 * their encode calls and advance the keyed mutex so downstream encoders
	 * cannot deadlock. */
	if (sync && sync->active) {
		if (next_key != job->expected_next_key && job->has_successor) {
			pthread_mutex_lock(&sync->mutex);
			sync->waiters++;
			while (job_index > 0 && !sync->encode_done[job_index - 1])
				pthread_cond_wait(&sync->cond, &sync->mutex);
			sync->waiters--;
			pthread_mutex_unlock(&sync->mutex);

			struct obs_tex_frame advance = job->tf;
			advance.lock_key = job->lock_key;
			obs_enter_graphics();
			obs_host_tex_frame_acquire(&advance);
			obs_host_tex_frame_release(&advance);
			obs_leave_graphics();
			next_key = job->expected_next_key;
		}

		pthread_mutex_lock(&sync->mutex);
		sync->encode_done[job_index] = true;
		if (sync->waiters > 0)
			pthread_cond_broadcast(&sync->cond);
		pthread_mutex_unlock(&sync->mutex);
	}

	job->actual_next_key = next_key;
	job->success = success;
	job->received = received;

	/* Generate and enqueue the frame timing metrics, namely
	 * the CTS (composition time), FER (frame encode request), FERC
	 * (frame encode request complete) and current PTS. PTS is used to
	 * associate the frame timing data with the encode packet. A discarded
	 * input never gets a packet, so its entry would never be removed. */
	if (!discarded && obs_encoder_gpu_gates_record_timing(job->tf.timestamp)) {
		struct encoder_packet_time *ept = da_push_back_new(encoder->encoder_packet_times);
		// Get the frame encode request complete timestamp
		if (success) {
			ept->ferc = os_gettime_ns();
		} else {
			// Encode had error, set ferc to 0
			ept->ferc = 0;
		}

		ept->pts = encoder->cur_pts;
		ept->cts = job->tf.timestamp;
		ept->fer = fer_ts;
	}

	/* Disjoint outputs and successful interleaved AV outputs deliver in
	 * parallel. Shared non-interleaved outputs (default_encoded_callback
	 * has no mutex) and failures on a shared output (full_stop writes
	 * output->stop_code) run sequentially on gpu_encode_thread after join. */
	bool defer_send_off = job->shares_non_interleaved_output || (!success && job->shares_output);
	if (!defer_send_off) {
		send_off_encoder_packet(encoder, success, received, &job->pkt);
		job->send_off_done = true;
		encoder->cur_pts = obs_encoder_audio_start_video_pts(encoder->cur_pts, encoder->timebase_num,
								     encoder->frame_rate_divisor);
	}
}

static void *gpu_encode_worker_thread(void *data)
{
	struct gpu_encode_worker *worker = data;

	os_set_thread_name("obs gpu encode worker");

	while (os_sem_wait(worker->start_sem) == 0) {
		if (os_atomic_load_bool(&worker->stop))
			break;

		gpu_encode_run_job(worker->job, worker->sync, worker->job_index);
		profile_reenable_thread();

		os_sem_post(worker->done_sem);
	}

	return NULL;
}

static bool gpu_encode_pool_ensure(struct gpu_encode_pool *pool, size_t needed)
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

static void gpu_encode_pool_destroy(struct gpu_encode_pool *pool)
{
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
}

static void gpu_encode_mark_shared_outputs(struct darray *output_refs_da, struct gpu_encode_job *jobs, size_t num_jobs)
{
	DARRAY(struct gpu_encode_output_ref) refs;
	refs.da = *output_refs_da;
	da_resize(refs, 0);

	for (size_t j = 0; j < num_jobs; j++) {
		obs_encoder_t *encoder = jobs[j].encoder;
		pthread_mutex_lock(&encoder->outputs_mutex);
		for (size_t o = 0; o < encoder->outputs.num; o++) {
			struct obs_output *out = encoder->outputs.array[o];
			struct gpu_encode_output_ref ref = {
				.output = out,
				.job_index = j,
				.non_interleaved = (out->info.flags & OBS_OUTPUT_AUDIO) == 0,
			};
			da_push_back(refs, &ref);
		}
		pthread_mutex_unlock(&encoder->outputs_mutex);
	}

	for (size_t a = 0; a < refs.num; a++) {
		for (size_t b = a + 1; b < refs.num; b++) {
			if (refs.array[a].output == refs.array[b].output &&
			    refs.array[a].job_index != refs.array[b].job_index) {
				size_t ja = refs.array[a].job_index;
				size_t jb = refs.array[b].job_index;
				jobs[ja].shares_output = true;
				jobs[jb].shares_output = true;
				if (refs.array[a].non_interleaved) {
					jobs[ja].shares_non_interleaved_output = true;
					jobs[jb].shares_non_interleaved_output = true;
				}
			}
		}
	}

	*output_refs_da = refs.da;
}

static void *gpu_encode_thread(void *data)
{
	struct obs_core_video_mix *video = data;
	uint64_t interval = video_output_get_frame_time(video->video);
	DARRAY(obs_encoder_t *) encoders;
	DARRAY(struct gpu_encode_job) jobs;
	DARRAY(struct gpu_encode_output_ref) output_refs;
	DARRAY(bool) encode_done;
	struct gpu_encode_pool pool = {0};
	struct gpu_encode_frame_sync sync = {0};
	bool sync_initialized = false;
	int wait_frames = NUM_ENCODE_TEXTURE_FRAMES_TO_WAIT;

	da_init(encoders);
	da_init(jobs);
	da_init(output_refs);
	da_init(encode_done);

	if (pthread_mutex_init(&sync.mutex, NULL) == 0) {
		if (pthread_cond_init(&sync.cond, NULL) == 0) {
			sync_initialized = true;
		} else {
			pthread_mutex_destroy(&sync.mutex);
		}
	}

	os_set_thread_name("obs gpu encode thread");
	const char *gpu_encode_thread_name = profile_store_name(
		obs_get_profiler_name_store(), "obs_gpu_encode_thread(%g" NBSP "ms)", (double)interval / 1000000.);
	profile_register_root(gpu_encode_thread_name, interval);

	while (os_sem_wait(video->gpu_encode_semaphore) == 0) {
		struct obs_tex_frame tf;
		uint64_t timestamp;
		uint64_t lock_key;
		uint64_t next_key;
		size_t lock_count = 0;

		if (os_atomic_load_bool(&video->gpu_encode_stop))
			break;

		if (obs_encoder_gpu_gates_warming(wait_frames)) {
			wait_frames = obs_encoder_gpu_gates_warm_next(wait_frames);
			continue;
		}

		profile_start(gpu_encode_thread_name);

		os_event_reset(video->gpu_encode_inactive);

		/* -------------- */

		pthread_mutex_lock(&video->gpu_encoder_mutex);

		deque_pop_front(&video->gpu_encoder_queue, &tf, sizeof(tf));
		timestamp = tf.timestamp;
		lock_key = tf.lock_key;
		next_key = tf.lock_key;

		video_output_inc_texture_frames(video->video);

		for (size_t i = 0; i < video->gpu_encoders.num; i++) {
			obs_encoder_t *encoder = obs_encoder_get_ref(video->gpu_encoders.array[i]);
			if (encoder)
				da_push_back(encoders, &encoder);
		}

		pthread_mutex_unlock(&video->gpu_encoder_mutex);

		/* -------------- */

		da_resize(jobs, 0);

		for (size_t i = 0; i < encoders.num; i++) {
			uint32_t skip = 0;

			obs_encoder_t *encoder = encoders.array[i];
			obs_weak_encoder_t **paired = encoder->paired_encoders.array;
			size_t num_paired = encoder->paired_encoders.num;

			if (os_atomic_load_bool(&encoder->gpu_encode_failed))
				continue;

			if (encoder->encoder_group && !encoder->start_ts) {
				struct obs_encoder_group *group = encoder->encoder_group;
				bool ready = false;
				pthread_mutex_lock(&group->mutex);
				ready = obs_encoder_audio_start_group_ready(group->start_timestamp, timestamp);
				pthread_mutex_unlock(&group->mutex);
				if (!ready)
					continue;
			}

			if (!os_atomic_load_bool(&encoder->first_received) && num_paired) {
				bool wait_for_audio = false;

				for (size_t idx = 0; !wait_for_audio && idx < num_paired; idx++) {
					obs_encoder_t *enc = obs_weak_encoder_get_encoder(paired[idx]);
					if (!enc)
						continue;

					if (!os_atomic_load_bool(&enc->first_received) ||
					    obs_encoder_audio_start_paired_late(enc->first_raw_ts, timestamp)) {
						wait_for_audio = true;
					}

					obs_encoder_release(enc);
				}

				if (wait_for_audio)
					continue;
			}

			if (video_pause_check(&encoder->pause, timestamp))
				continue;

			// an explicit counter is used instead of remainder calculation
			// to allow multiple encoders started at the same time to start on
			// the same frame
			skip = encoder->frame_rate_divisor_counter;
			encoder->frame_rate_divisor_counter = obs_encoder_gpu_gates_divisor_inc(skip);
			if (obs_encoder_gpu_gates_divisor_wrap(encoder->frame_rate_divisor_counter,
							       encoder->frame_rate_divisor))
				encoder->frame_rate_divisor_counter = 0;
			if (obs_encoder_gpu_gates_divisor_skip(skip))
				continue;

			handle_encoder_group_reconfigure_request(encoder);

			if (encoder->reconfigure_requested) {
				encoder->reconfigure_requested = false;
				/* Timed for the source profiler (#6085), outside
				 * the encode time */
				const uint64_t start = obs_settings_profiler_begin();
				encoder->info.update(encoder->context.data, encoder->context.settings);
				obs_encoder_settings_profiler_end(encoder, SOURCE_PROFILER_SETTINGS_UPDATE, start);
			}

			if (!encoder->start_ts) {
				encoder->start_ts = timestamp;
				os_atomic_set_bool(&encoder->start_ts_set, true);
			}

			next_key = gpu_encode_next_key(++lock_count, encoders.num, next_key);

			struct obs_encoder_packet_timebase timebase = obs_encoder_packet_ts_timebase(
				encoder->timebase_num, encoder->timebase_den, encoder->frame_rate_divisor);

			struct gpu_encode_job *job = da_push_back_new(jobs);
			job->encoder = encoder;
			job->tf = tf;
			job->lock_key = lock_key;
			job->expected_next_key = next_key;
			job->actual_next_key = next_key;
			job->pkt.timebase_num = timebase.num;
			job->pkt.timebase_den = timebase.den;
			job->pkt.encoder = encoder;

			lock_key = next_key;
		}

		if (jobs.num == 1) {
			gpu_encode_run_job(&jobs.array[0], NULL, 0);
			next_key = jobs.array[0].actual_next_key;
		} else if (jobs.num > 1) {
			for (size_t j = 0; j < jobs.num; j++)
				jobs.array[j].has_successor = (j + 1 < jobs.num);

			gpu_encode_mark_shared_outputs(&output_refs.da, jobs.array, jobs.num);

			bool can_parallel = (sync_initialized || tf.handle == gpu_encode_invalid_handle) &&
					    gpu_encode_pool_ensure(&pool, jobs.num - 1);

			if (can_parallel) {
				sync.active = (tf.handle != gpu_encode_invalid_handle);
				if (sync.active) {
					da_resize(encode_done, jobs.num);
					memset(encode_done.array, 0, jobs.num * sizeof(bool));
					sync.encode_done = encode_done.array;
					sync.waiters = 0;
				} else {
					sync.encode_done = NULL;
				}

				for (size_t j = 1; j < jobs.num; j++) {
					struct gpu_encode_worker *w = pool.workers.array[j - 1];
					w->job = &jobs.array[j];
					w->sync = &sync;
					w->job_index = j;
					os_sem_post(w->start_sem);
				}

				gpu_encode_run_job(&jobs.array[0], &sync, 0);

				for (size_t j = 1; j < jobs.num; j++)
					os_sem_wait(pool.workers.array[j - 1]->done_sem);

				for (size_t j = 0; j < jobs.num; j++) {
					struct gpu_encode_job *job = &jobs.array[j];
					if (!job->send_off_done) {
						send_off_encoder_packet(job->encoder, job->success, job->received,
									&job->pkt);
						job->send_off_done = true;
						job->encoder->cur_pts = obs_encoder_audio_start_video_pts(
							job->encoder->cur_pts, job->encoder->timebase_num,
							job->encoder->frame_rate_divisor);
					}
				}

				next_key = jobs.array[jobs.num - 1].actual_next_key;
			} else {
				/* Fallback when worker creation failed: run sequentially with
				 * chained keyed-mutex handoff identical to single-threaded path. */
				uint64_t seq_lock_key = tf.lock_key;
				uint64_t seq_next_key = tf.lock_key;
				for (size_t j = 0; j < jobs.num; j++) {
					struct gpu_encode_job *job = &jobs.array[j];
					seq_next_key = gpu_encode_next_key(j + 1, encoders.num, seq_next_key);
					job->lock_key = seq_lock_key;
					job->expected_next_key = seq_next_key;
					job->actual_next_key = seq_next_key;
					job->has_successor = false;
					job->shares_output = false;
					job->shares_non_interleaved_output = false;
					gpu_encode_run_job(job, NULL, j);
					seq_lock_key = job->actual_next_key;
					seq_next_key = job->actual_next_key;
				}
				next_key = seq_next_key;
			}
		}

		/* -------------- */

		pthread_mutex_lock(&video->gpu_encoder_mutex);

		tf.lock_key = next_key;

		tf.count = obs_encoder_gpu_gates_count_next(tf.count);
		if (obs_encoder_gpu_gates_requeue(tf.count)) {
			tf.timestamp = obs_encoder_gpu_gates_requeue_ts(tf.timestamp, interval);
			deque_push_front(&video->gpu_encoder_queue, &tf, sizeof(tf));

			video_output_inc_texture_skipped_frames(video->video);
		} else {
			deque_push_back(&video->gpu_encoder_avail_queue, &tf, sizeof(tf));
		}

		pthread_mutex_unlock(&video->gpu_encoder_mutex);

		/* -------------- */

		os_event_signal(video->gpu_encode_inactive);

		for (size_t i = 0; i < encoders.num; i++)
			obs_encoder_release(encoders.array[i]);

		da_resize(encoders, 0);
		da_resize(jobs, 0);

		profile_end(gpu_encode_thread_name);
		profile_reenable_thread();
	}

	gpu_encode_pool_destroy(&pool);
	if (sync_initialized) {
		pthread_cond_destroy(&sync.cond);
		pthread_mutex_destroy(&sync.mutex);
	}
	da_free(encode_done);
	da_free(output_refs);
	da_free(jobs);
	da_free(encoders);
	return NULL;
}

bool init_gpu_encoding(struct obs_core_video_mix *video);
bool init_gpu_encoding(struct obs_core_video_mix *video)
{
	const struct video_output_info *info = video_output_get_info(video->video);

	video->gpu_encode_stop = false;

	deque_reserve(&video->gpu_encoder_avail_queue, NUM_ENCODE_TEXTURES);
	for (size_t i = 0; i < NUM_ENCODE_TEXTURES; i++) {
		gs_texture_t *tex = NULL;
		gs_texture_t *tex_uv = NULL;

		if (obs_encoder_gpu_gates_p010((int)info->format)) {
			gs_texture_create_p010(&tex, &tex_uv, info->width, info->height,
					       GS_RENDER_TARGET | GS_SHARED_KM_TEX);
		} else {
			gs_texture_create_nv12(&tex, &tex_uv, info->width, info->height,
					       GS_RENDER_TARGET | GS_SHARED_KM_TEX);
		}
		if (!tex) {
			return false;
		}

		uint32_t handle = obs_host_texture_shared_handle(tex);

		struct obs_tex_frame frame = {.tex = tex, .tex_uv = tex_uv, .handle = handle};

		deque_push_back(&video->gpu_encoder_avail_queue, &frame, sizeof(frame));
	}

	if (os_sem_init(&video->gpu_encode_semaphore, 0) != 0)
		return false;
	if (os_event_init(&video->gpu_encode_inactive, OS_EVENT_TYPE_MANUAL) != 0)
		return false;
	if (pthread_create(&video->gpu_encode_thread, NULL, gpu_encode_thread, video) != 0)
		return false;

	os_event_signal(video->gpu_encode_inactive);

	video->gpu_encode_thread_initialized = true;
	return true;
}

void stop_gpu_encoding_thread(struct obs_core_video_mix *video);
void stop_gpu_encoding_thread(struct obs_core_video_mix *video)
{
	if (video->gpu_encode_thread_initialized) {
		os_atomic_set_bool(&video->gpu_encode_stop, true);
		os_sem_post(video->gpu_encode_semaphore);
		pthread_join(video->gpu_encode_thread, NULL);
		video->gpu_encode_thread_initialized = false;
	}
}

void free_gpu_encoding(struct obs_core_video_mix *video);
void free_gpu_encoding(struct obs_core_video_mix *video)
{
	if (video->gpu_encode_semaphore) {
		os_sem_destroy(video->gpu_encode_semaphore);
		video->gpu_encode_semaphore = NULL;
	}
	if (video->gpu_encode_inactive) {
		os_event_destroy(video->gpu_encode_inactive);
		video->gpu_encode_inactive = NULL;
	}

#define free_deque(x)                                               \
	do {                                                        \
		while (x.size) {                                    \
			struct obs_tex_frame frame;                 \
			deque_pop_front(&x, &frame, sizeof(frame)); \
			gs_texture_destroy(frame.tex);              \
			gs_texture_destroy(frame.tex_uv);           \
		}                                                   \
		deque_free(&x);                                     \
	} while (false)

	free_deque(video->gpu_encoder_queue);
	free_deque(video->gpu_encoder_avail_queue);
#undef free_deque
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef NBSP
