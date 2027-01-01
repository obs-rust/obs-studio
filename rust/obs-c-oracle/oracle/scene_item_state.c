/* Tier 3 (#7704): the original C reads and writes of a scene item's removed
 * flag, active reference count and user visibility, as the original files
 * made them (obs-scenes-add-internal.c.h, obs-sceneitem-remove-internal.c.h,
 * obs-scene-item-set-visible.c.h, obs-scene-item-set-visibility.c.h,
 * obs-scene-item-audio-actions.c.h and the readers), against the Rust owner
 * in obs_scene::ffi::item_state. The probe below runs one step on a
 * real-layout item. The production slot accessor
 * (libobs/obs-scene-item-state-fields.c.h) is compiled here, for every Rust
 * caller in the oracle library. */
#include "libobs/build/libobs.pch.h"
#include "scene_item_state_fields.inc"

enum {
	ITEM_STATE_LOAD_REMOVED = 0,
	ITEM_STATE_SET_REMOVED = 1,
	ITEM_STATE_LOAD_REFS = 2,
	ITEM_STATE_INC_REFS = 3,
	ITEM_STATE_DEC_REFS = 4,
	ITEM_STATE_SET_REFS = 5,
	ITEM_STATE_LOAD_VISIBLE = 6,
	ITEM_STATE_SET_VISIBLE = 7,
};

obs_sceneitem_t *oracle_scene_item_state_new(void);
void oracle_scene_item_state_free(obs_sceneitem_t *item);
long oracle_scene_item_state_step(obs_sceneitem_t *item, unsigned op, long arg);
void oracle_scene_item_state_fields(const obs_sceneitem_t *item, bool *removed, long *refs, bool *visible);

/* A new item with the original obs_scene_add_internal() defaults of these
 * fields, and no state. */
obs_sceneitem_t *oracle_scene_item_state_new(void)
{
	struct obs_scene_item *item = bzalloc(sizeof(struct obs_scene_item));
	os_atomic_set_bool(&item->user_visible, true);
	os_atomic_set_long(&item->active_refs, 1);
	return item;
}

void oracle_scene_item_state_free(obs_sceneitem_t *item)
{
	bfree(item);
}

/* One original expression; the value it returns, or 0. */
long oracle_scene_item_state_step(obs_sceneitem_t *item, unsigned op, long arg)
{
	switch (op) {
	case ITEM_STATE_LOAD_REMOVED:
		return os_atomic_load_bool(&item->removed);
	case ITEM_STATE_SET_REMOVED:
		os_atomic_store_bool(&item->removed, true);
		return 0;
	case ITEM_STATE_LOAD_REFS:
		return os_atomic_load_long(&item->active_refs);
	case ITEM_STATE_INC_REFS:
		return os_atomic_inc_long(&item->active_refs);
	case ITEM_STATE_DEC_REFS:
		return os_atomic_dec_long(&item->active_refs);
	case ITEM_STATE_SET_REFS:
		os_atomic_set_long(&item->active_refs, arg ? 1 : 0);
		return 0;
	case ITEM_STATE_LOAD_VISIBLE:
		return os_atomic_load_bool(&item->user_visible);
	case ITEM_STATE_SET_VISIBLE:
		os_atomic_set_bool(&item->user_visible, arg != 0);
		return 0;
	default:
		return -1;
	}
}

/* The item's C fields: with a Rust state, its mirror. */
void oracle_scene_item_state_fields(const obs_sceneitem_t *item, bool *removed, long *refs, bool *visible)
{
	*removed = os_atomic_load_bool(&item->removed);
	*refs = os_atomic_load_long(&item->active_refs);
	*visible = os_atomic_load_bool(&item->user_visible);
}
