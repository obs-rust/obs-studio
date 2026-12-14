#include "libobs/build/libobs.pch.h"

/* update_item_transform() (its defer check, source size reads and the
 * item_transform signal) is obs-scene-item-transform-update.c.h's now, so
 * this group calls the ported function through the precompiled header's
 * declaration: the Rust shim in the hybrid, the C unit in the reference.
 * Rust obs_sceneitem_force_update_transform() clears the flag and calls this
 * with update_tex false only when it was set; the C reference's
 * obs-scene-item-force-update-transform-support.c.h forwards here too. */
void obs_sceneitem_force_update_item_transform(obs_sceneitem_t *item, bool update_tex);

void obs_sceneitem_force_update_item_transform(obs_sceneitem_t *item, bool update_tex)
{
	update_item_transform(item, update_tex);
}
