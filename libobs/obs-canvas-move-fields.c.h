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
