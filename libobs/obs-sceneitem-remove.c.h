#include "libobs/build/libobs.pch.h"

/* obs_sceneitem_remove(), moved verbatim from obs-scene.c.h (#6039); the C
 * reference compiles it in its own group. full_lock(), full_unlock() and
 * obs_sceneitem_remove_internal() are static in obs-scene.c.h, in
 * libobs.core-source, which obs-sceneitem-remove-fields.c.h hands over. */
void obs_sceneitem_remove_lock(obs_scene_t *scene);
void obs_sceneitem_remove_detach(obs_sceneitem_t *item);
void obs_sceneitem_remove_unlock(obs_scene_t *scene);

#define full_lock obs_sceneitem_remove_lock
#define full_unlock obs_sceneitem_remove_unlock
#define obs_sceneitem_remove_internal obs_sceneitem_remove_detach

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

#undef obs_sceneitem_remove_internal
#undef full_unlock
#undef full_lock
