#include "libobs/build/libobs.pch.h"

/* obs_sceneitem_remove_internal(): the per-item unlink (#7203), run with the
 * scene's full lock held by obs_sceneitem_remove(), remove_all_items() and
 * update_transforms_and_prune_sources() through their adapters, moved
 * verbatim from obs-scene.c.h. It sorts after obs-scene.c.h in the
 * core-source unity group, which declares it, so the file-local
 * detach_sceneitem() and signal_item_remove() are in scope. */
static void obs_sceneitem_remove_internal(obs_sceneitem_t *item)
{
	obs_scene_t *parent = item->parent;
	item->removed = true;

	obs_sceneitem_select(item, false);
	obs_sceneitem_set_visibility(item, false);

	detach_sceneitem(item);
	signal_item_remove(parent, item);

	obs_sceneitem_set_transition(item, true, NULL);
	obs_sceneitem_set_transition(item, false, NULL);
}
