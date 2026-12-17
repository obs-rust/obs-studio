#include "libobs/build/libobs.pch.h"

/* The C reference's obs_scene_resize() and obs_scene_resize_group(), which
 * the static resize_scene() and resize_group() of
 * obs-scene-resize-fields.c.h call: the original statics of
 * obs-scene-resize.c.h, later in the same group (#7084). The hybrid's are
 * the Rust ones. */
static void resize_scene(obs_scene_t *scene);
static void resize_group(obs_sceneitem_t *group, bool scene_resize);
void obs_scene_resize(obs_scene_t *scene);
void obs_scene_resize_group(obs_sceneitem_t *group, bool scene_resize);

void obs_scene_resize(obs_scene_t *scene)
{
	resize_scene(scene);
}

void obs_scene_resize_group(obs_sceneitem_t *group, bool scene_resize)
{
	resize_group(group, scene_resize);
}
