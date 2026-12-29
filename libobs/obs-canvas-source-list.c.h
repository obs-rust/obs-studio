#include "libobs/build/libobs.pch.h"

void obs_canvas_insert_source(obs_canvas_t *canvas, obs_source_t *source)
{
	if (obs_canvas_rules_holds_scenes(canvas->flags) && obs_source_is_scene(source))
		obs_source_get_ref(source);
	if (source->canvas)
		obs_canvas_remove_source(source);

	source->canvas = obs_canvas_get_weak_canvas(canvas);
	pthread_mutex_lock(&canvas->sources_mutex);
	source->canvas_order = canvas->next_canvas_order++;
	obs_context_data_insert_name(&source->context, &canvas->sources_mutex, &canvas->sources);
	pthread_mutex_unlock(&canvas->sources_mutex);
	canvas_dosignal_source("source_add", canvas, source);
}

static bool remove_groups_items_cb(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	UNUSED_PARAMETER(scene);

	obs_source_t *source = param;
	if (item->source == source)
		obs_sceneitem_remove(item);

	return true;
}

static bool remove_groups_enum_cb(void *param, obs_source_t *scene_source)
{
	obs_source_t *source = param;
	obs_scene_t *scene = obs_scene_from_source(scene_source);

	obs_scene_enum_items(scene, remove_groups_items_cb, source);
	return true;
}

void obs_canvas_remove_source(obs_source_t *source)
{
	obs_canvas_t *canvas = obs_weak_canvas_get_canvas(source->canvas);
	/* Also when the canvas is gone: obs_free_data() releases the main
	 * canvas before it destroys the sources left alive (#2038). */
	obs_weak_canvas_release(source->canvas);
	if (canvas) {
		obs_context_data_remove_name(&source->context, &canvas->sources_mutex, &canvas->sources);

		/* The source has left the canvas name list, so its wait
		 * mutex is the global source mutex again. Keeping the canvas
		 * mutex here would dangle once the canvas is freed, and the
		 * deferred destroy reads it from the task thread (#2547). */
		if (source->context.mutex == &canvas->sources_mutex)
			source->context.mutex = &obs->data.sources_mutex;

		canvas_dosignal_source("source_remove", canvas, source);
		if (obs_canvas_rules_holds_scenes(canvas->flags) && obs_source_is_scene(source))
			obs_source_release(source);

		/* If source is a group, also remove it from all other scenes in the old canvas */
		if (obs_source_is_group(source))
			obs_canvas_enum_scenes(canvas, remove_groups_enum_cb, source);

		obs_canvas_release(canvas);
	}
	source->canvas = NULL;
}
