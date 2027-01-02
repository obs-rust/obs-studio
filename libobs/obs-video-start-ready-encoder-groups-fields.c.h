#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_video_start_ready_encoder_groups(): the
 * core's ready list and its encoder_group_mutex. Rust decides when it is
 * locked, read or cleared, in the original's order. As in the original, the
 * list is read only under its mutex. A group has its own owner
 * (obs-encoder-group-fields.c.h, #7706). */
void obs_video_start_ready_encoder_groups_lock(struct obs_core_video *video);
void obs_video_start_ready_encoder_groups_lock(struct obs_core_video *video)
{
	pthread_mutex_lock(&video->encoder_group_mutex);
}

void obs_video_start_ready_encoder_groups_unlock(struct obs_core_video *video);
void obs_video_start_ready_encoder_groups_unlock(struct obs_core_video *video)
{
	pthread_mutex_unlock(&video->encoder_group_mutex);
}

size_t obs_video_start_ready_encoder_groups_count(const struct obs_core_video *video);
size_t obs_video_start_ready_encoder_groups_count(const struct obs_core_video *video)
{
	return video->ready_encoder_groups.num;
}

obs_weak_encoder_t *obs_video_start_ready_encoder_groups_at(const struct obs_core_video *video, size_t index);
obs_weak_encoder_t *obs_video_start_ready_encoder_groups_at(const struct obs_core_video *video, size_t index)
{
	return video->ready_encoder_groups.array[index];
}

void obs_video_start_ready_encoder_groups_clear(struct obs_core_video *video);
void obs_video_start_ready_encoder_groups_clear(struct obs_core_video *video)
{
	da_clear(video->ready_encoder_groups);
}
