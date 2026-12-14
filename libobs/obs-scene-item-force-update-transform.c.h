#include "libobs/build/libobs.pch.h"

/* The helper is obs-scene-item-transform-update.c.h's now: obs-scene.c.h
 * moved it out, so this group's own C unit provides it. */

void obs_sceneitem_force_update_transform(obs_sceneitem_t *item)
{
	if (!item)
		return;

	if (os_atomic_set_bool(&item->update_transform, false))
		update_item_transform(item, false);
}
