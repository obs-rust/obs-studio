#include "libobs/build/libobs.pch.h"

/* The item's fields and the calls of obs_sceneitem_remove_internal()
 * (#7203), which the Rust obs_sceneitem_remove_internal_run() runs in the
 * original's order; C keeps the item's layout, detach_sceneitem() and
 * signal_item_remove() of obs-scene.c.h (earlier in this unity group),
 * obs_sceneitem_select(), obs_sceneitem_set_visibility() and
 * obs_sceneitem_set_transition(), so no layout is mirrored. Hidden in
 * libobs: not EXPORT.
 *
 * obs_sceneitem_remove_internal() stays static here for the adapters of
 * obs_sceneitem_remove(), remove_all_items() and
 * update_transforms_and_prune_sources() in this group; obs-scene.c.h
 * declares it. The C reference's obs-sceneitem-remove-internal-entry.c.h
 * calls obs_sceneitem_remove_internal_detach() and
 * obs_sceneitem_remove_internal_signal() for the two statics of
 * obs-scene.c.h the original names. */
void obs_sceneitem_remove_internal_run(obs_sceneitem_t *item);

obs_scene_t *obs_sceneitem_remove_internal_parent(const obs_sceneitem_t *item);
void obs_sceneitem_remove_internal_set_removed(obs_sceneitem_t *item);
void obs_sceneitem_remove_internal_select(obs_sceneitem_t *item, bool select);
void obs_sceneitem_remove_internal_set_visibility(obs_sceneitem_t *item, bool visible);
void obs_sceneitem_remove_internal_detach(obs_sceneitem_t *item);
void obs_sceneitem_remove_internal_signal(obs_scene_t *parent, obs_sceneitem_t *item);
void obs_sceneitem_remove_internal_clear_transition(obs_sceneitem_t *item, bool show);

static inline void obs_sceneitem_remove_internal(obs_sceneitem_t *item)
{
	obs_sceneitem_remove_internal_run(item);
}

obs_scene_t *obs_sceneitem_remove_internal_parent(const obs_sceneitem_t *item)
{
	return item->parent;
}

void obs_sceneitem_remove_internal_set_removed(obs_sceneitem_t *item)
{
	os_atomic_store_bool(&item->removed, true);
}

void obs_sceneitem_remove_internal_select(obs_sceneitem_t *item, bool select)
{
	obs_sceneitem_select(item, select);
}

void obs_sceneitem_remove_internal_set_visibility(obs_sceneitem_t *item, bool visible)
{
	obs_sceneitem_set_visibility(item, visible);
}

void obs_sceneitem_remove_internal_detach(obs_sceneitem_t *item)
{
	detach_sceneitem(item);
}

/* With the parent read before the detach. */
void obs_sceneitem_remove_internal_signal(obs_scene_t *parent, obs_sceneitem_t *item)
{
	signal_item_remove(parent, item);
}

void obs_sceneitem_remove_internal_clear_transition(obs_sceneitem_t *item, bool show)
{
	obs_sceneitem_set_transition(item, show, NULL);
}
