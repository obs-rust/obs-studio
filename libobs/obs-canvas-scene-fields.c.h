#include "libobs/build/libobs.pch.h"

void *obs_canvas_scene_context_data(const obs_source_t *source);
void *obs_canvas_scene_context_data(const obs_source_t *source)
{
	return source->context.data;
}

obs_source_t *obs_canvas_scene_source(const obs_scene_t *scene);
obs_source_t *obs_canvas_scene_source(const obs_scene_t *scene)
{
	return scene->source;
}

/* The Rust obs_canvas_remove_source() (#6604), called through C so the Tier 3
 * oracle can stand in for it. */
void obs_canvas_scene_remove_source(obs_source_t *source);
void obs_canvas_scene_remove_source(obs_source_t *source)
{
	obs_canvas_remove_source(source);
}
