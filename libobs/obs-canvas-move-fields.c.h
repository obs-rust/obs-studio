#include "libobs/build/libobs.pch.h"

obs_source_t *obs_canvas_move_scene_source(const obs_scene_t *scene);
obs_source_t *obs_canvas_move_scene_source(const obs_scene_t *scene)
{
	return scene->source;
}

obs_source_t *obs_canvas_move_item_source(const obs_sceneitem_t *item);
obs_source_t *obs_canvas_move_item_source(const obs_sceneitem_t *item)
{
	return item->source;
}

/* The Rust obs_canvas_remove_source() and obs_canvas_insert_source() (#6604),
 * called through C so the Tier 3 oracle can stand in for them. */
void obs_canvas_move_remove(obs_source_t *source);
void obs_canvas_move_remove(obs_source_t *source)
{
	obs_canvas_remove_source(source);
}

void obs_canvas_move_insert(obs_canvas_t *canvas, obs_source_t *source);
void obs_canvas_move_insert(obs_canvas_t *canvas, obs_source_t *source)
{
	obs_canvas_insert_source(canvas, source);
}

/* The reference a group keeps while it moves after the scene is unlocked
 * (#8021), through C so the Tier 3 oracle can stand in for them. */
obs_source_t *obs_canvas_move_get_ref(obs_source_t *source);
obs_source_t *obs_canvas_move_get_ref(obs_source_t *source)
{
	return obs_source_get_ref(source);
}

void obs_canvas_move_release(obs_source_t *source);
void obs_canvas_move_release(obs_source_t *source)
{
	obs_source_release(source);
}
