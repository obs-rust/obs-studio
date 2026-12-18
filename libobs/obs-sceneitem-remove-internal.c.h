#include "libobs/build/libobs.pch.h"

/* obs_sceneitem_remove_internal(), moved verbatim out of obs-scene.c.h, kept
 * for the C reference (group libobs.ported-sceneitem-remove-internal), where
 * obs_sceneitem_remove_internal_run() in
 * obs-sceneitem-remove-internal-entry.c.h calls it and gives it the two
 * statics of obs-scene.c.h it names. The hybrid runs the Rust port
 * (obs-scene::item_remove_internal, #7203) over
 * obs-sceneitem-remove-internal-fields.c.h. */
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
