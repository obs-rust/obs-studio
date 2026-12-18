#include "libobs/build/libobs.pch.h"

/* The C reference's obs_scene_video_tick(), which the static
 * scene_video_tick() of obs-scene-video-tick-fields.c.h calls: the original
 * static of obs-scene-video-tick.c.h, later in the same group (#7164). The
 * hybrid's is the Rust one. */
static void scene_video_tick(void *data, float seconds);
void obs_scene_video_tick(void *data, float seconds);

void obs_scene_video_tick(void *data, float seconds)
{
	scene_video_tick(data, seconds);
}
