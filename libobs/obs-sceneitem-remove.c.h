#include "libobs/build/libobs.pch.h"

/* obs_sceneitem_remove(), moved verbatim from obs-scene.c.h (#6039). It
 * still calls the static full_lock(), full_unlock() and
 * obs_sceneitem_remove_internal() of obs-scene.c.h, earlier in this unity
 * group. */

void obs_sceneitem_remove(obs_sceneitem_t *item)
{
	obs_scene_t *scene;

	if (!item || item->removed)
		return;

	scene = item->parent;

	assert(scene != NULL);
	assert(scene->source != NULL);

	full_lock(scene);
	obs_sceneitem_remove_internal(item);
	full_unlock(scene);

	obs_sceneitem_release(item);
}
