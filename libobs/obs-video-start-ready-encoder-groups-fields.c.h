#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_video_start_ready_encoder_groups(). The
 * core's ready list and its encoder_group_mutex, an encoder's group, and the
 * group's mutex, counts, start timestamp and members stay in C; Rust decides
 * when each is locked, read or written, in the original's order. As in the
 * original, the list and the group fields are read only under their
 * mutexes.
 * The group's lock and members have their own owner (obs-encoder-group-fields.c.h,
 * #7706). */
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

uint32_t obs_video_start_ready_encoder_groups_group_started(const struct obs_encoder_group *group);
uint32_t obs_video_start_ready_encoder_groups_group_started(const struct obs_encoder_group *group)
{
	return group->num_encoders_started;
}

uint64_t obs_video_start_ready_encoder_groups_group_start(const struct obs_encoder_group *group);
uint64_t obs_video_start_ready_encoder_groups_group_start(const struct obs_encoder_group *group)
{
	return group->start_timestamp;
}

void obs_video_start_ready_encoder_groups_set_group_start(struct obs_encoder_group *group, uint64_t start);
void obs_video_start_ready_encoder_groups_set_group_start(struct obs_encoder_group *group, uint64_t start)
{
	group->start_timestamp = start;
}
