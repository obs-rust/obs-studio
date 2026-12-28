#include "libobs/build/libobs.pch.h"

/* Collects a reference to each group of the scene, in the scene's order. The
 * groups move after the scene is unlocked: leaving a canvas locks that
 * canvas's scenes, which must not happen inside this scene's lock (#8021). */
static bool enum_move_cb(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	UNUSED_PARAMETER(scene);

	DARRAY(obs_source_t *) *groups = param;
	obs_source_t *source = item->source;

	if (obs_source_is_group(source)) {
		source = obs_source_get_ref(source);
		if (source)
			da_push_back(*groups, &source);
	}

	return true;
}

void obs_canvas_move_scene(obs_scene_t *scene, obs_canvas_t *dst)
{
	obs_source_t *source = scene->source;
	obs_canvas_remove_source(source);
	obs_canvas_insert_source(dst, source);

	/* Also move all groups within this scene */
	DARRAY(obs_source_t *) groups;
	da_init(groups);
	obs_scene_enum_items(scene, enum_move_cb, &groups);
	for (size_t i = 0; i < groups.num; i++) {
		obs_canvas_remove_source(groups.array[i]);
		obs_canvas_insert_source(dst, groups.array[i]);
		obs_source_release(groups.array[i]);
	}
	da_free(groups);
}
