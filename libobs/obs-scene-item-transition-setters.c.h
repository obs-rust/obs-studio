#include "libobs/build/libobs.pch.h"

/* The render thread reads an item's show/hide transition under the parent
 * scene's video lock: swap it under that lock, and take and drop the
 * references outside it, since a release can destroy the source (#6509). */
obs_scene_t *obs_sceneitem_fields_lock(const obs_sceneitem_t *item);
void obs_sceneitem_fields_unlock(obs_scene_t *scene);

void obs_sceneitem_set_transition(obs_sceneitem_t *item, bool show, obs_source_t *transition)
{
	if (!item)
		return;

	obs_source_t *replacement = obs_source_get_ref(transition);
	obs_scene_t *scene = obs_sceneitem_fields_lock(item);
	obs_source_t **target = show ? &item->show_transition : &item->hide_transition;
	obs_source_t *old = *target;
	*target = replacement;
	obs_sceneitem_fields_unlock(scene);
	if (old)
		obs_source_release(old);
}

void obs_sceneitem_set_transition_duration(obs_sceneitem_t *item, bool show, uint32_t duration_ms)
{
	if (!item)
		return;
	if (show)
		item->show_transition_duration = duration_ms;
	else
		item->hide_transition_duration = duration_ms;
}
