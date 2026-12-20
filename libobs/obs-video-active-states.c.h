#include "libobs/build/libobs-ported-video-active-states.pch.h"

/* clear_base_frame_data(), clear_raw_frame_data(), clear_gpu_frame_data(),
 * update_active_state() and update_active_states(), moved out of obs-video.c.h
 * byte for byte (#7182). The five stay static; obs_video_active_states_update()
 * below is the non-static entry obs-video.c.h calls, declared in
 * obs-video-active-states.h and private to libobs. */

static void clear_base_frame_data(struct obs_core_video_mix *video)
{
	os_atomic_store_bool(&video->texture_rendered, false);
	video->texture_converted = false;
	deque_free(&video->vframe_info_buffer);
	video->cur_texture = 0;
}

static void clear_raw_frame_data(struct obs_core_video_mix *video)
{
	memset(video->textures_copied, 0, sizeof(video->textures_copied));
	deque_free(&video->vframe_info_buffer);
}

static void clear_gpu_frame_data(struct obs_core_video_mix *video)
{
	deque_free(&video->vframe_info_buffer_gpu);
}

static inline void update_active_state(struct obs_core_video_mix *video)
{
	struct obs_video_step_activation_input input = {
		.raw_was_active = video->raw_was_active,
		.gpu_was_active = video->gpu_was_active,
		.was_active = video->was_active,
	};

	input.raw_active = os_atomic_load_long(&video->raw_active);
	input.gpu_encoder_active = os_atomic_load_long(&video->gpu_encoder_active);

	const struct obs_video_step_activation step = obs_video_step_activation(&input);

	if (step.clear_base)
		clear_base_frame_data(video);
	if (step.clear_raw)
		clear_raw_frame_data(video);
	if (step.clear_gpu)
		clear_gpu_frame_data(video);

	video->gpu_was_active = step.gpu_active;
	video->raw_was_active = step.raw_active;
	video->was_active = step.active;
}

static inline void update_active_states(void)
{
	pthread_mutex_lock(&obs->video.mixes_mutex);
	for (size_t i = 0, num = obs->video.mixes.num; i < num; i++)
		update_active_state(obs->video.mixes.array[i]);
	pthread_mutex_unlock(&obs->video.mixes_mutex);
}

void obs_video_active_states_update(void)
{
	update_active_states();
}
