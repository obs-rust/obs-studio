#include "libobs/build/libobs.pch.h"

/* get_sceneitem_parent_group(), moved verbatim out of obs-scene.c.h (#7222):
 * the group item of `scene` whose sub-scene is `group_subitem`'s parent, for
 * obs_sceneitem_get_group() (through obs_sceneitem_parent_group_lookup() of
 * obs-scene.c.h) and obs_scene_reorder_items2(). Both hold the scene's full
 * lock. It sorts after obs-scene.c.h in the core-source unity group, which
 * declares it. */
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
