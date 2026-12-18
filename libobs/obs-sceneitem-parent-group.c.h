#include "libobs/build/libobs.pch.h"

/* get_sceneitem_parent_group(), moved verbatim out of obs-scene.c.h, kept for
 * the C reference (group libobs.ported-sceneitem-parent-group), where
 * obs_sceneitem_parent_group_run() in obs-sceneitem-parent-group-entry.c.h
 * calls it. The hybrid runs the Rust port (obs-scene::item_parent_group,
 * #7222) over obs-sceneitem-parent-group-fields.c.h. */
static obs_sceneitem_t *get_sceneitem_parent_group(obs_scene_t *scene, obs_sceneitem_t *group_subitem)
{
	if (group_subitem->is_group)
		return NULL;

	obs_sceneitem_t *item = scene->first_item;
	while (item) {
		if (item->is_group && item->source->context.data == group_subitem->parent)
			return item;
		item = item->next;
	}

	return NULL;
}
