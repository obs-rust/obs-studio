#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust get_mix_for_video(): the core's
 * mixes_mutex, the mix list's length and entries, and each mix's video
 * output. The list and the mix layout stay in C; Rust decides the order of
 * the reads and which mix is returned. */
void obs_get_mix_for_video_lock(void);
void obs_get_mix_for_video_lock(void)
{
	pthread_mutex_lock(&obs->video.mixes_mutex);
}

void obs_get_mix_for_video_unlock(void);
void obs_get_mix_for_video_unlock(void)
{
	pthread_mutex_unlock(&obs->video.mixes_mutex);
}

size_t obs_get_mix_for_video_count(void);
size_t obs_get_mix_for_video_count(void)
{
	return obs->video.mixes.num;
}

struct obs_core_video_mix *obs_get_mix_for_video_at(size_t index);
struct obs_core_video_mix *obs_get_mix_for_video_at(size_t index)
{
	return obs->video.mixes.array[index];
}

video_t *obs_get_mix_for_video_video(const struct obs_core_video_mix *mix);
video_t *obs_get_mix_for_video_video(const struct obs_core_video_mix *mix)
{
	return mix->video;
}
