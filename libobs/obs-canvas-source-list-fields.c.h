#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_canvas_insert_source() and
 * obs_canvas_remove_source() (obs-core::canvas_source_list, #6604): the source
 * and canvas layouts, the references, the canvas name table, the signals and
 * the scene enumerations stay C. The original is in obs-canvas-source-list.c.h
 * (group libobs.ported-canvas-source-list). */

uint32_t obs_canvas_source_list_flags(const obs_canvas_t *canvas);
bool obs_canvas_source_list_is_scene(const obs_source_t *source);
void obs_canvas_source_list_get_ref(obs_source_t *source);
bool obs_canvas_source_list_has_canvas(const obs_source_t *source);
void obs_canvas_source_list_set_weak(obs_source_t *source, obs_canvas_t *canvas);
void obs_canvas_source_list_insert_name(obs_canvas_t *canvas, obs_source_t *source);
void obs_canvas_source_list_signal(const char *signal, obs_canvas_t *canvas, obs_source_t *source);
obs_canvas_t *obs_canvas_source_list_canvas(obs_source_t *source);
void obs_canvas_source_list_release_weak(obs_source_t *source);
void obs_canvas_source_list_remove_name(obs_canvas_t *canvas, obs_source_t *source);
bool obs_canvas_source_list_uses_canvas_mutex(const obs_source_t *source, const obs_canvas_t *canvas);
void obs_canvas_source_list_restore_mutex(obs_source_t *source);
void obs_canvas_source_list_release_source(obs_source_t *source);
bool obs_canvas_source_list_is_group(const obs_source_t *source);
void obs_canvas_source_list_enum_scenes(obs_canvas_t *canvas, bool (*callback)(void *, obs_source_t *), void *param);
obs_scene_t *obs_canvas_source_list_scene(const obs_source_t *source);
void obs_canvas_source_list_enum_items(obs_scene_t *scene, bool (*callback)(obs_scene_t *, obs_sceneitem_t *, void *),
				       void *param);
obs_source_t *obs_canvas_source_list_item_source(const obs_sceneitem_t *item);
void obs_canvas_source_list_remove_item(obs_sceneitem_t *item);
void obs_canvas_source_list_release_canvas(obs_canvas_t *canvas);
void obs_canvas_source_list_clear(obs_source_t *source);

uint32_t obs_canvas_source_list_flags(const obs_canvas_t *canvas)
{
	return canvas->flags;
}

bool obs_canvas_source_list_is_scene(const obs_source_t *source)
{
	return obs_source_is_scene(source);
}

void obs_canvas_source_list_get_ref(obs_source_t *source)
{
	obs_source_get_ref(source);
}

bool obs_canvas_source_list_has_canvas(const obs_source_t *source)
{
	return source->canvas != NULL;
}

void obs_canvas_source_list_set_weak(obs_source_t *source, obs_canvas_t *canvas)
{
	source->canvas = obs_canvas_get_weak_canvas(canvas);
}

void obs_canvas_source_list_insert_name(obs_canvas_t *canvas, obs_source_t *source)
{
	obs_context_data_insert_name(&source->context, &canvas->sources_mutex, &canvas->sources);
}

void obs_canvas_source_list_signal(const char *signal, obs_canvas_t *canvas, obs_source_t *source)
{
	canvas_dosignal_source(signal, canvas, source);
}

obs_canvas_t *obs_canvas_source_list_canvas(obs_source_t *source)
{
	return obs_weak_canvas_get_canvas(source->canvas);
}

void obs_canvas_source_list_release_weak(obs_source_t *source)
{
	obs_weak_canvas_release(source->canvas);
}

void obs_canvas_source_list_remove_name(obs_canvas_t *canvas, obs_source_t *source)
{
	obs_context_data_remove_name(&source->context, &canvas->sources_mutex, &canvas->sources);
}

bool obs_canvas_source_list_uses_canvas_mutex(const obs_source_t *source, const obs_canvas_t *canvas)
{
	return source->context.mutex == &canvas->sources_mutex;
}

void obs_canvas_source_list_restore_mutex(obs_source_t *source)
{
	source->context.mutex = &obs->data.sources_mutex;
}

void obs_canvas_source_list_release_source(obs_source_t *source)
{
	obs_source_release(source);
}

bool obs_canvas_source_list_is_group(const obs_source_t *source)
{
	return obs_source_is_group(source);
}

void obs_canvas_source_list_enum_scenes(obs_canvas_t *canvas, bool (*callback)(void *, obs_source_t *), void *param)
{
	obs_canvas_enum_scenes(canvas, callback, param);
}

obs_scene_t *obs_canvas_source_list_scene(const obs_source_t *source)
{
	return obs_scene_from_source(source);
}

void obs_canvas_source_list_enum_items(obs_scene_t *scene, bool (*callback)(obs_scene_t *, obs_sceneitem_t *, void *),
				       void *param)
{
	obs_scene_enum_items(scene, callback, param);
}

obs_source_t *obs_canvas_source_list_item_source(const obs_sceneitem_t *item)
{
	return item->source;
}

void obs_canvas_source_list_remove_item(obs_sceneitem_t *item)
{
	obs_sceneitem_remove(item);
}

void obs_canvas_source_list_release_canvas(obs_canvas_t *canvas)
{
	obs_canvas_release(canvas);
}

void obs_canvas_source_list_clear(obs_source_t *source)
{
	source->canvas = NULL;
}
