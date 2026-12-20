#include "libobs/build/libobs.pch.h"

/* The fields and calls of move_active_child() and
 * obs_sceneitem_move_hotkeys() (#7287), which the Rust
 * obs_scene_move_active_child_run() and obs_sceneitem_move_hotkeys_run() run
 * in the original's order; C keeps the items' and scenes' fields, the
 * active-child calls, the hotkey pair calls and init_hotkeys() (static in
 * obs-sceneitem-init-hotkeys-fields.c.h, earlier in this unity group), so no
 * layout is mirrored. Hidden in libobs: not EXPORT.
 *
 * Both stay static here for the adapters that declare them:
 * obs-scene-reorder-items2-fields.c.h (both),
 * obs-sceneitem-group-add-remove-fields.c.h and
 * obs-scene-insert-group-fields.c.h (move_active_child()). The C reference's
 * obs-scenes-move-item-state-entry.c.h gives the originals the same
 * symbols. */
void obs_scene_move_active_child_run(obs_scene_t *from, obs_scene_t *to, obs_sceneitem_t *item);
void obs_sceneitem_move_hotkeys_run(obs_scene_t *parent, obs_sceneitem_t *item);

long obs_scene_move_item_state_active_refs(const obs_sceneitem_t *item);
obs_source_t *obs_scene_move_item_state_scene_source(const obs_scene_t *scene);
obs_source_t *obs_scene_move_item_state_item_source(const obs_sceneitem_t *item);
void obs_scene_move_item_state_add_active_child(obs_source_t *parent, obs_source_t *child);
void obs_scene_move_item_state_remove_active_child(obs_source_t *parent, obs_source_t *child);
obs_hotkey_pair_id obs_scene_move_item_state_pair(const obs_sceneitem_t *item);
void obs_scene_move_item_state_pair_save(obs_hotkey_pair_id pair, obs_data_array_t **data0, obs_data_array_t **data1);
void obs_scene_move_item_state_pair_unregister(obs_hotkey_pair_id pair);
const char *obs_scene_move_item_state_source_name(obs_source_t *source);
void obs_scene_move_item_state_init_hotkeys(obs_scene_t *parent, obs_sceneitem_t *item, const char *name);
void obs_scene_move_item_state_pair_load(obs_hotkey_pair_id pair, obs_data_array_t *data0, obs_data_array_t *data1);
void obs_scene_move_item_state_array_release(obs_data_array_t *array);

static inline void move_active_child(obs_scene_t *from, obs_scene_t *to, obs_sceneitem_t *item)
{
	obs_scene_move_active_child_run(from, to, item);
}

static inline void obs_sceneitem_move_hotkeys(obs_scene_t *parent, obs_sceneitem_t *item)
{
	obs_sceneitem_move_hotkeys_run(parent, item);
}

long obs_scene_move_item_state_active_refs(const obs_sceneitem_t *item)
{
	return os_atomic_load_long(&item->active_refs);
}

obs_source_t *obs_scene_move_item_state_scene_source(const obs_scene_t *scene)
{
	return scene->source;
}

obs_source_t *obs_scene_move_item_state_item_source(const obs_sceneitem_t *item)
{
	return item->source;
}

void obs_scene_move_item_state_add_active_child(obs_source_t *parent, obs_source_t *child)
{
	obs_source_add_active_child(parent, child);
}

void obs_scene_move_item_state_remove_active_child(obs_source_t *parent, obs_source_t *child)
{
	obs_source_remove_active_child(parent, child);
}

obs_hotkey_pair_id obs_scene_move_item_state_pair(const obs_sceneitem_t *item)
{
	return item->toggle_visibility;
}

void obs_scene_move_item_state_pair_save(obs_hotkey_pair_id pair, obs_data_array_t **data0, obs_data_array_t **data1)
{
	obs_hotkey_pair_save(pair, data0, data1);
}

void obs_scene_move_item_state_pair_unregister(obs_hotkey_pair_id pair)
{
	obs_hotkey_pair_unregister(pair);
}

const char *obs_scene_move_item_state_source_name(obs_source_t *source)
{
	return obs_source_get_name(source);
}

void obs_scene_move_item_state_init_hotkeys(obs_scene_t *parent, obs_sceneitem_t *item, const char *name)
{
	init_hotkeys(parent, item, name);
}

void obs_scene_move_item_state_pair_load(obs_hotkey_pair_id pair, obs_data_array_t *data0, obs_data_array_t *data1)
{
	obs_hotkey_pair_load(pair, data0, data1);
}

void obs_scene_move_item_state_array_release(obs_data_array_t *array)
{
	obs_data_array_release(array);
}
