#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_canvas_insert_source() and
 * obs_canvas_remove_source() (obs-core::canvas_source_list, #6604): the source
 * and canvas layouts, the references, the signals and the scene enumerations
 * stay C; the canvas's list is a registry of obs-core (#7702). The original is in obs-canvas-source-list.c.h
 * (group libobs.ported-canvas-source-list). */

/* What obs_canvas_source_list_leave_dying() did. */
enum obs_canvas_source_list_leave {
	/* the source is not in the canvas's list (any more) */
	OBS_CANVAS_LEAVE_NOT_LISTED,
	/* another thread holds the list: try again */
	OBS_CANVAS_LEAVE_BUSY,
	OBS_CANVAS_LEAVE_DONE,
	/* done, and the canvas's reference on the source is the caller's now */
	OBS_CANVAS_LEAVE_DONE_HELD,
};

bool obs_canvas_source_list_is_scene(const obs_source_t *source);
void obs_canvas_source_list_get_ref(obs_source_t *source);
bool obs_canvas_source_list_has_canvas(const obs_source_t *source);
void obs_canvas_source_list_set_weak(obs_source_t *source, obs_canvas_t *canvas);
void obs_canvas_source_list_insert_name(obs_canvas_t *canvas, obs_source_t *source);
void obs_canvas_source_list_signal(const char *signal, obs_canvas_t *canvas, obs_source_t *source);
obs_weak_canvas_t *obs_canvas_source_list_weak(const obs_source_t *source);
obs_canvas_t *obs_canvas_source_list_canvas(obs_weak_canvas_t *weak);
void obs_canvas_source_list_release_weak(obs_weak_canvas_t *weak);
bool obs_canvas_source_list_remove_name(obs_canvas_t *canvas, obs_source_t *source);
enum obs_canvas_source_list_leave obs_canvas_source_list_leave_dying(obs_source_t *source, obs_weak_canvas_t *weak);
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
void obs_canvas_source_list_clear(obs_source_t *source, obs_weak_canvas_t *weak);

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
	obs_weak_canvas_t *weak = obs_canvas_get_weak_canvas(canvas);

	pthread_mutex_lock(obs_source_canvas_link_mutex(source));
	source->canvas = weak;
	pthread_mutex_unlock(obs_source_canvas_link_mutex(source));
}

void obs_canvas_source_list_insert_name(obs_canvas_t *canvas, obs_source_t *source)
{
	pthread_mutex_t *link = obs_source_canvas_link_mutex(source);

	/* Before the insert: once listed, another thread can take it out. */
	pthread_mutex_lock(link);
	source->listed_in_canvas = true;
	pthread_mutex_unlock(link);
	obs_canvas_registry_insert(&canvas->sources_registry, &canvas->sources_mutex, &source->context);
}

void obs_canvas_source_list_signal(const char *signal, obs_canvas_t *canvas, obs_source_t *source)
{
	canvas_dosignal_source(signal, canvas, source);
}

obs_weak_canvas_t *obs_canvas_source_list_weak(const obs_source_t *source)
{
	return obs_source_canvas_getter_weak(source);
}

obs_canvas_t *obs_canvas_source_list_canvas(obs_weak_canvas_t *weak)
{
	return obs_weak_canvas_get_canvas(weak);
}

void obs_canvas_source_list_release_weak(obs_weak_canvas_t *weak)
{
	obs_weak_canvas_release(weak);
}

/* The caller holds canvas->sources_mutex and the source is in the list. */
static void obs_canvas_source_list_unlist(obs_canvas_t *canvas, obs_source_t *source)
{
	obs_canvas_registry_remove(&canvas->sources_registry, &source->context);
	source->listed_in_canvas = false;
}

/* False when another thread took the source out of the canvas's list. A private
 * scene may know its canvas without being in the list; it is removed like a
 * listed one, as in the C. */
bool obs_canvas_source_list_remove_name(obs_canvas_t *canvas, obs_source_t *source)
{
	pthread_mutex_lock(&canvas->sources_mutex);
	bool listed = obs_canvas_registry_contains(&canvas->sources_registry, &source->context);
	if (listed)
		obs_canvas_source_list_unlist(canvas, source);
	pthread_mutex_unlock(&canvas->sources_mutex);
	return listed || source->context.private;
}

/* Takes the source out of the list of a canvas that has no strong reference
 * left. obs_canvas_destroy() frees that canvas once it has emptied the list,
 * and before that it takes each listed source's link mutex, with sources_mutex
 * held, to clear listed_in_canvas (obs_canvas_lifecycle_source_unlisted()). So
 * while this holds the link mutex and listed_in_canvas is set, the canvas is still there. The two
 * locks are taken in the opposite order here, so the second one is only tried
 * (#7744). */
enum obs_canvas_source_list_leave obs_canvas_source_list_leave_dying(obs_source_t *source, obs_weak_canvas_t *weak)
{
	enum obs_canvas_source_list_leave result = OBS_CANVAS_LEAVE_NOT_LISTED;
	pthread_mutex_t *link = obs_source_canvas_link_mutex(source);

	pthread_mutex_lock(link);
	if (weak && source->canvas == weak && source->listed_in_canvas) {
		obs_canvas_t *canvas = weak->canvas;
		if (pthread_mutex_trylock(&canvas->sources_mutex) == 0) {
			obs_canvas_source_list_unlist(canvas, source);
			/* This canvas's mutex is about to go (#2547). */
			source->context.mutex = &obs->data.sources_mutex;
			result = obs_canvas_rules_holds_scenes(obs_canvas_get_flags(canvas)) &&
						 obs_source_is_scene(source)
					 ? OBS_CANVAS_LEAVE_DONE_HELD
					 : OBS_CANVAS_LEAVE_DONE;
			pthread_mutex_unlock(&canvas->sources_mutex);
		} else {
			result = OBS_CANVAS_LEAVE_BUSY;
		}
	}
	pthread_mutex_unlock(link);
	return result;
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

/* Drops the source's own weak reference on the canvas, unless another thread
 * or a callback has already replaced it. */
void obs_canvas_source_list_clear(obs_source_t *source, obs_weak_canvas_t *weak)
{
	pthread_mutex_lock(obs_source_canvas_link_mutex(source));
	bool current = source->canvas == weak;
	if (current)
		source->canvas = NULL;
	pthread_mutex_unlock(obs_source_canvas_link_mutex(source));

	if (current)
		obs_weak_canvas_release(weak);
}
