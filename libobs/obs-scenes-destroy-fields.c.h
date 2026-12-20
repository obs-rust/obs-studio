#include "libobs/build/libobs.pch.h"

/* The calls of scene_destroy() (#7353), which the Rust
 * obs_scene_destroy_run() makes in the original's order; C keeps
 * remove_all_items(), the scene's two mutexes and the free, so no layout is
 * mirrored. Hidden in libobs: not EXPORT.
 *
 * scene_destroy() stays static here for scene_info and group_info in
 * obs-scene.c.h, earlier in this group, which declares it. The C
 * reference's obs-scenes-destroy-entry.c.h gives the original the same
 * symbol and reaches remove_all_items() through
 * obs_scene_destroy_remove_all_items(). */
void obs_scene_destroy_run(void *data);

void obs_scene_destroy_remove_all_items(obs_scene_t *scene);
void obs_scene_destroy_video_mutex(obs_scene_t *scene);
void obs_scene_destroy_audio_mutex(obs_scene_t *scene);
void obs_scene_destroy_free(obs_scene_t *scene);

static void scene_destroy(void *data)
{
	obs_scene_destroy_run(data);
}

void obs_scene_destroy_remove_all_items(obs_scene_t *scene)
{
	remove_all_items(scene);
}

void obs_scene_destroy_video_mutex(obs_scene_t *scene)
{
	pthread_mutex_destroy(&scene->video_mutex);
}

void obs_scene_destroy_audio_mutex(obs_scene_t *scene)
{
	pthread_mutex_destroy(&scene->audio_mutex);
}

void obs_scene_destroy_free(obs_scene_t *scene)
{
	bfree(scene);
}
