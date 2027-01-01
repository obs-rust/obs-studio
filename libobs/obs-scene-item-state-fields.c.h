#include "libobs/build/libobs.pch.h"

/* The address of a scene item's state slot, for its Rust owner (#7704):
 * obs-scene's ffi::item_state keeps the item's removed flag, active reference
 * count and user visibility there, and mirrors them into the C fields. The
 * slot follows fields whose size depends on the platform, so Rust does not
 * compute its offset. */
void **obs_sceneitem_state_slot(obs_sceneitem_t *item);
void **obs_sceneitem_state_slot(obs_sceneitem_t *item)
{
	return &item->state;
}
