#include "libobs/build/libobs.pch.h"

/* scene_destroy(), the .destroy callback of the scene and group source
 * types, moved verbatim out of obs-scene.c.h (#7353); scene_info and
 * group_info reach it through a declaration there. */

static void scene_destroy(void *data)
{
	struct obs_scene *scene = data;

	remove_all_items(scene);

	pthread_mutex_destroy(&scene->video_mutex);
	pthread_mutex_destroy(&scene->audio_mutex);
	bfree(scene);
}
