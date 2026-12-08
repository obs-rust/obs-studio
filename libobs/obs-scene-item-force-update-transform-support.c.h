#include "libobs/build/libobs.pch.h"

/* The unity-local helper of obs-scene.c.h that the original
 * obs_sceneitem_force_update_transform() calls, for the C reference's
 * isolated group libobs.ported-scene-item-force-update-transform (#5694). It
 * forwards to the live adapter obs-scene-item-force-update-transform-fields.c.h
 * in libobs.core-source, which calls the helper itself, so the original runs
 * the same code as before. */
void obs_sceneitem_force_update_item_transform(obs_sceneitem_t *item, bool update_tex);

static void update_item_transform(struct obs_scene_item *item, bool update_tex)
{
	obs_sceneitem_force_update_item_transform(item, update_tex);
}
