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

_Static_assert(OBS_ENCODER_GPU_GATES_WAIT_FRAMES_FLUSHED == NUM_ENCODE_TEXTURE_FRAMES_TO_WAIT,
	       "NUM_ENCODE_TEXTURE_FRAMES_TO_WAIT");
_Static_assert(OBS_ENCODER_GPU_GATES_FORMAT_P010 == VIDEO_FORMAT_P010, "VIDEO_FORMAT_P010");

#define NBSP "\xC2\xA0"
static const uint32_t gpu_encode_invalid_handle = UINT32_MAX;

struct gpu_encode_job {
	obs_encoder_t *encoder;
	struct obs_tex_frame tf;
	struct encoder_packet pkt;
	struct gpu_encode_job_state state;
};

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

	obs_gpu_encode_mark_shared(refs.array, refs.num);
	for (size_t r = 0; r < refs.num; r++) {
		struct gpu_encode_job *job = &jobs[refs.array[r].job_index];
		job->state.shares_output |= refs.array[r].shares;
		job->state.shares_non_interleaved_output |= refs.array[r].shares_non_interleaved;
	}

	*output_refs_da = refs.da;
}

/* A frame's jobs for obs_gpu_encode_dispatch(). */
struct gpu_encode_frame {
	struct gpu_encode_job *jobs;
	size_t num_jobs;
	struct darray *output_refs;
};

static struct gpu_encode_job_state *gpu_encode_frame_job(void *param, size_t index)
{
	struct gpu_encode_frame *frame = param;
	return &frame->jobs[index].state;
}

static void gpu_encode_frame_mark_shared(void *param)
{
	struct gpu_encode_frame *frame = param;
	gpu_encode_mark_shared_outputs(frame->output_refs, frame->jobs, frame->num_jobs);
}

static void gpu_encode_frame_run_job(void *param, size_t index, struct gpu_encode_sync *sync, bool pooled)
{
	struct gpu_encode_frame *frame = param;
	struct gpu_encode_job *job = &frame->jobs[index];
	obs_gpu_encode_run_job(job->encoder, &job->tf, &job->pkt, &job->state, sync, index);
	/* A worker thread, as each worker did after its job */
	if (pooled && index != 0)
		profile_reenable_thread();
}

static void gpu_encode_frame_send_off(void *param, size_t index)
{
	struct gpu_encode_frame *frame = param;
	struct gpu_encode_job *job = &frame->jobs[index];
	obs_gpu_encode_send_off(job->encoder, &job->pkt, &job->state);
}

static void *gpu_encode_thread(void *data)
{
	struct obs_core_video_mix *video = data;
	uint64_t interval = video_output_get_frame_time(video->video);
	DARRAY(obs_encoder_t *) encoders;
	DARRAY(struct gpu_encode_job) jobs;
	DARRAY(struct gpu_encode_output_ref) output_refs;
	struct gpu_encode_pool *pool = obs_gpu_encode_pool_create();
	struct gpu_encode_sync *sync = obs_gpu_encode_sync_create();
	int wait_frames = NUM_ENCODE_TEXTURE_FRAMES_TO_WAIT;

	da_init(encoders);
	da_init(jobs);
	da_init(output_refs);

	os_set_thread_name("obs gpu encode thread");
	const char *gpu_encode_thread_name = profile_store_name(
		obs_get_profiler_name_store(), "obs_gpu_encode_thread(%g" NBSP "ms)", (double)interval / 1000000.);
	profile_register_root(gpu_encode_thread_name, interval);

	while (obs_gpu_encode_signal_wait(video->gpu_encode_signal)) {
		struct obs_tex_frame tf;
		uint64_t timestamp;
		uint64_t next_key;

		if (obs_encoder_gpu_gates_warming(wait_frames)) {
			wait_frames = obs_encoder_gpu_gates_warm_next(wait_frames);
			continue;
		}

		profile_start(gpu_encode_thread_name);

		obs_gpu_encode_signal_busy(video->gpu_encode_signal);

		/* -------------- */

		pthread_mutex_lock(&video->gpu_encoder_mutex);

		obs_gpu_encode_queue_pop(video->gpu_encode_frames, &tf);
		timestamp = tf.timestamp;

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
			obs_encoder_t *encoder = encoders.array[i];
			struct obs_encoder_packet_timebase timebase;

			if (!obs_gpu_encode_accept(encoder, timestamp, &timebase))
				continue;

			struct gpu_encode_job *job = da_push_back_new(jobs);
			job->encoder = encoder;
			job->tf = tf;
			job->pkt.timebase_num = timebase.num;
			job->pkt.timebase_den = timebase.den;
			job->pkt.encoder = encoder;
		}

		struct gpu_encode_frame frame = {
			.jobs = jobs.array,
			.num_jobs = jobs.num,
			.output_refs = &output_refs.da,
		};
		const struct gpu_encode_dispatch dispatch = {
			.param = &frame,
			.num_jobs = jobs.num,
			.num_encoders = encoders.num,
			.lock_key = tf.lock_key,
			.shared_handle = tf.handle != gpu_encode_invalid_handle,
			.pool = pool,
			.sync = sync,
			.job = gpu_encode_frame_job,
			.mark_shared = gpu_encode_frame_mark_shared,
			.run_job = gpu_encode_frame_run_job,
			.send_off = gpu_encode_frame_send_off,
		};
		next_key = obs_gpu_encode_dispatch(&dispatch);

		/* -------------- */

		pthread_mutex_lock(&video->gpu_encoder_mutex);

		tf.lock_key = next_key;

		tf.count = obs_encoder_gpu_gates_count_next(tf.count);
		if (obs_encoder_gpu_gates_requeue(tf.count)) {
			tf.timestamp = obs_encoder_gpu_gates_requeue_ts(tf.timestamp, interval);
			obs_gpu_encode_queue_requeue(video->gpu_encode_frames, &tf);

			video_output_inc_texture_skipped_frames(video->video);
		} else {
			obs_gpu_encode_queue_add(video->gpu_encode_frames, &tf);
		}

		pthread_mutex_unlock(&video->gpu_encoder_mutex);

		/* -------------- */

		obs_gpu_encode_signal_idle(video->gpu_encode_signal);

		for (size_t i = 0; i < encoders.num; i++)
			obs_encoder_release(encoders.array[i]);

		da_resize(encoders, 0);
		da_resize(jobs, 0);

		profile_end(gpu_encode_thread_name);
		profile_reenable_thread();
	}

	obs_gpu_encode_pool_destroy(pool);
	obs_gpu_encode_sync_destroy(sync);
	da_free(output_refs);
	da_free(jobs);
	da_free(encoders);
	return NULL;
}

bool init_gpu_encoding(struct obs_core_video_mix *video);
bool init_gpu_encoding(struct obs_core_video_mix *video)
{
	const struct video_output_info *info = video_output_get_info(video->video);

	if (!video->gpu_encode_frames)
		video->gpu_encode_frames = obs_gpu_encode_queue_create();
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

		obs_gpu_encode_queue_add(video->gpu_encode_frames, &frame);
	}

	/* A new signal: not stopped, no post, idle from the start (the
	 * original set its event right after it started the thread). */
	obs_gpu_encode_signal_destroy(video->gpu_encode_signal);
	video->gpu_encode_signal = obs_gpu_encode_signal_create();
	if (!video->gpu_encode_signal)
		return false;
	video->gpu_encode_thread_handle = obs_gpu_encode_thread_start(gpu_encode_thread, video);
	return video->gpu_encode_thread_handle != NULL;
}

void stop_gpu_encoding_thread(struct obs_core_video_mix *video);
void stop_gpu_encoding_thread(struct obs_core_video_mix *video)
{
	if (video->gpu_encode_thread_handle) {
		obs_gpu_encode_signal_stop(video->gpu_encode_signal);
		obs_gpu_encode_thread_join(video->gpu_encode_thread_handle);
		video->gpu_encode_thread_handle = NULL;
	}
}

void free_gpu_encoding(struct obs_core_video_mix *video);
void free_gpu_encoding(struct obs_core_video_mix *video)
{
	obs_gpu_encode_signal_destroy(video->gpu_encode_signal);
	video->gpu_encode_signal = NULL;

	if (video->gpu_encode_frames) {
		struct obs_tex_frame frame;
		while (obs_gpu_encode_queue_drain(video->gpu_encode_frames, &frame)) {
			gs_texture_destroy(frame.tex);
			gs_texture_destroy(frame.tex_uv);
		}
		obs_gpu_encode_queue_destroy(video->gpu_encode_frames);
		video->gpu_encode_frames = NULL;
	}
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef NBSP
