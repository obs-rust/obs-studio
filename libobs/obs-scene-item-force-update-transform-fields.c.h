#include "libobs/build/libobs.pch.h"

/* update_item_transform() (its defer check, source size reads and the
 * item_transform signal) stays in obs-scene.c.h in this unity group. Rust
 * obs_sceneitem_force_update_transform() clears the flag and calls this with
 * update_tex false only when it was set; the C reference's
 * obs-scene-item-force-update-transform-support.c.h forwards here too. */
static void update_item_transform(struct obs_scene_item *item, bool update_tex);
void obs_sceneitem_force_update_item_transform(obs_sceneitem_t *item, bool update_tex);

void obs_sceneitem_force_update_item_transform(obs_sceneitem_t *item, bool update_tex)
{
	update_item_transform(item, update_tex);
}
