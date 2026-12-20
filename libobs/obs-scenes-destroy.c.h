#include "libobs/build/libobs.pch.h"

/* scene_destroy(), the .destroy callback of the scene and group source
 * types, moved verbatim out of obs-scene.c.h (#7353), kept for the C
 * reference (group libobs.ported-scenes-destroy), where
 * obs-scenes-destroy-entry.c.h gives it the obs_scene_destroy_run() symbol
 * and forwards the remove_all_items() static it names. The hybrid runs the
 * Rust port (obs-scene::scene_destroy) over obs-scenes-destroy-fields.c.h,
 * whose static wrapper keeps the name for scene_info and group_info. */

static void scene_destroy(void *data)
{
	struct obs_scene *scene = data;

	remove_all_items(scene);

	pthread_mutex_destroy(&scene->video_mutex);
	pthread_mutex_destroy(&scene->audio_mutex);
	bfree(scene);
}
