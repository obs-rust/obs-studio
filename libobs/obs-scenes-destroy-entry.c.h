#include "libobs/build/libobs.pch.h"

/* The C reference's obs_scene_destroy_run(), which the static
 * scene_destroy() of obs-scenes-destroy-fields.c.h calls: the original
 * static of obs-scenes-destroy.c.h, later in this group (#7353). The
 * hybrid's is the Rust one.
 *
 * The original names the static remove_all_items() of the core-source
 * group, which is another group: this group forwards it to the live
 * adapter, which calls it, so the original runs the same code as before. */
void obs_scene_destroy_run(void *data);
void obs_scene_destroy_remove_all_items(obs_scene_t *scene);

static inline void remove_all_items(struct obs_scene *scene)
{
	obs_scene_destroy_remove_all_items(scene);
}

static void scene_destroy(void *data);

void obs_scene_destroy_run(void *data)
{
	scene_destroy(data);
}
