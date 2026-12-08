#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_canvas_get_scene_by_name() shim (#5639):
 * source lookup, scene conversion and source release stay behind one-call
 * adapters so tests and oracles can trace every call without colliding with
 * the real Rust exports of obs_scene_from_source() and obs_source_release(). */

obs_source_t *obs_canvas_get_scene_by_name_source(obs_canvas_t *canvas, const char *name);
obs_source_t *obs_canvas_get_scene_by_name_source(obs_canvas_t *canvas, const char *name)
{
	return obs_canvas_get_source_by_name(canvas, name);
}

obs_scene_t *obs_canvas_get_scene_by_name_from_source(const obs_source_t *source);
obs_scene_t *obs_canvas_get_scene_by_name_from_source(const obs_source_t *source)
{
	return obs_scene_from_source(source);
}

void obs_canvas_get_scene_by_name_release_source(obs_source_t *source);
void obs_canvas_get_scene_by_name_release_source(obs_source_t *source)
{
	obs_source_release(source);
}
