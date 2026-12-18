#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust update_active_states() (#7182): the core's
 * mixes_mutex and mix list, each mix's activity flags and atomic counters,
 * and the three frame-data clears. The list and the mix layout stay in C;
 * Rust decides the order of the reads, clears and write-backs. */

void obs_video_active_states_lock(void);
void obs_video_active_states_lock(void)
{
	pthread_mutex_lock(&obs->video.mixes_mutex);
}

void obs_video_active_states_unlock(void);
void obs_video_active_states_unlock(void)
{
	pthread_mutex_unlock(&obs->video.mixes_mutex);
}

size_t obs_video_active_states_count(void);
size_t obs_video_active_states_count(void)
{
	return obs->video.mixes.num;
}

struct obs_core_video_mix *obs_video_active_states_at(size_t index);
struct obs_core_video_mix *obs_video_active_states_at(size_t index)
{
	return obs->video.mixes.array[index];
}

bool obs_video_active_states_raw_was_active(const struct obs_core_video_mix *mix);
bool obs_video_active_states_raw_was_active(const struct obs_core_video_mix *mix)
{
	return mix->raw_was_active;
}

bool obs_video_active_states_gpu_was_active(const struct obs_core_video_mix *mix);
bool obs_video_active_states_gpu_was_active(const struct obs_core_video_mix *mix)
{
	return mix->gpu_was_active;
}

bool obs_video_active_states_was_active(const struct obs_core_video_mix *mix);
bool obs_video_active_states_was_active(const struct obs_core_video_mix *mix)
{
	return mix->was_active;
}

long obs_video_active_states_raw_active(const struct obs_core_video_mix *mix);
long obs_video_active_states_raw_active(const struct obs_core_video_mix *mix)
{
	return os_atomic_load_long(&mix->raw_active);
}

long obs_video_active_states_gpu_encoder_active(const struct obs_core_video_mix *mix);
long obs_video_active_states_gpu_encoder_active(const struct obs_core_video_mix *mix)
{
	return os_atomic_load_long(&mix->gpu_encoder_active);
}

void obs_video_active_states_clear_base_frame_data(struct obs_core_video_mix *mix);
void obs_video_active_states_clear_base_frame_data(struct obs_core_video_mix *mix)
{
	os_atomic_store_bool(&mix->texture_rendered, false);
	mix->texture_converted = false;
	deque_free(&mix->vframe_info_buffer);
	mix->cur_texture = 0;
}

void obs_video_active_states_clear_raw_frame_data(struct obs_core_video_mix *mix);
void obs_video_active_states_clear_raw_frame_data(struct obs_core_video_mix *mix)
{
	memset(mix->textures_copied, 0, sizeof(mix->textures_copied));
	deque_free(&mix->vframe_info_buffer);
}

void obs_video_active_states_clear_gpu_frame_data(struct obs_core_video_mix *mix);
void obs_video_active_states_clear_gpu_frame_data(struct obs_core_video_mix *mix)
{
	deque_free(&mix->vframe_info_buffer_gpu);
}

void obs_video_active_states_set_gpu_was_active(struct obs_core_video_mix *mix, bool active);
void obs_video_active_states_set_gpu_was_active(struct obs_core_video_mix *mix, bool active)
{
	mix->gpu_was_active = active;
}

void obs_video_active_states_set_raw_was_active(struct obs_core_video_mix *mix, bool active);
void obs_video_active_states_set_raw_was_active(struct obs_core_video_mix *mix, bool active)
{
	mix->raw_was_active = active;
}

void obs_video_active_states_set_was_active(struct obs_core_video_mix *mix, bool active);
void obs_video_active_states_set_was_active(struct obs_core_video_mix *mix, bool active)
{
	mix->was_active = active;
}
