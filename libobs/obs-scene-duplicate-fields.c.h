#include "libobs/build/libobs.pch.h"

/* The steps of obs_scene_duplicate(), dup_child(), dup_group() and new_ref().
 * The Rust core runs them in the original's order; C keeps the items' and
 * scenes' fields (the list links included), the canvas, the scene creation,
 * the filter and private-settings copies, the source lookups, copies,
 * references and releases, obs_scene_add() and the static full_lock(),
 * full_unlock(), create_id(), create_private_id(), scene_load_cx(),
 * scene_load_cy(), scene_store_size(), duplicate_item_data() and
 * resize_scene() of obs-scene.c.h (later in this unity group; the scene's
 * other paths, the group insert and ungroup call them too), so no layout is
 * mirrored. The original in the reference-only group reaches the static ones
 * through the calls below, which keep their signatures. */
static inline void full_lock(struct obs_scene *scene);
static inline void full_unlock(struct obs_scene *scene);
static inline obs_scene_t *create_id(obs_canvas_t *canvas, const char *id, const char *name);
static inline obs_scene_t *create_private_id(obs_canvas_t *canvas, const char *id, const char *name);
static inline uint32_t scene_load_cx(const struct obs_scene *scene);
static inline uint32_t scene_load_cy(const struct obs_scene *scene);
static inline void scene_store_size(struct obs_scene *scene, uint32_t cx, uint32_t cy);
static inline void duplicate_item_data(struct obs_scene_item *dst, struct obs_scene_item *src,
				       bool defer_texture_update, bool duplicate_hotkeys);
static void resize_scene(obs_scene_t *scene);

void obs_scene_duplicate_null(void);
void obs_scene_duplicate_lock(obs_scene_t *scene);
void obs_scene_duplicate_unlock(obs_scene_t *scene);
obs_sceneitem_t *obs_scene_duplicate_first(obs_scene_t *scene);
obs_sceneitem_t *obs_scene_duplicate_next(obs_sceneitem_t *item);
void obs_scene_duplicate_item_addref(obs_sceneitem_t *item);
void obs_scene_duplicate_item_release(obs_sceneitem_t *item);
obs_canvas_t *obs_scene_duplicate_canvas(obs_scene_t *scene);
const char *obs_scene_duplicate_id(obs_scene_t *scene);
obs_scene_t *obs_scene_duplicate_create_id(obs_canvas_t *canvas, const char *id, const char *name);
obs_scene_t *obs_scene_duplicate_create_private_id(obs_canvas_t *canvas, const char *id, const char *name);
void obs_scene_duplicate_canvas_release(obs_canvas_t *canvas);
uint32_t obs_scene_duplicate_load_cx(const struct obs_scene *scene);
uint32_t obs_scene_duplicate_load_cy(const struct obs_scene *scene);
void obs_scene_duplicate_store_size(struct obs_scene *scene, uint32_t cx, uint32_t cy);
void obs_scene_duplicate_copy_fields(obs_scene_t *new_scene, obs_scene_t *scene);
void obs_scene_duplicate_copy_filters(obs_scene_t *new_scene, obs_scene_t *scene);
void obs_scene_duplicate_copy_private_settings(obs_scene_t *new_scene, obs_scene_t *scene);
bool obs_scene_duplicate_is_group(obs_scene_t *scene);
bool obs_scene_duplicate_item_is_group(obs_sceneitem_t *item);
obs_source_t *obs_scene_duplicate_item_source(obs_sceneitem_t *item);
obs_scene_t *obs_scene_duplicate_group_scene(obs_source_t *source);
obs_source_t *obs_scene_duplicate_scene_source(obs_scene_t *scene);
const char *obs_scene_duplicate_source_name(obs_source_t *source);
obs_source_t *obs_scene_duplicate_get_ref(obs_source_t *source);
obs_source_t *obs_scene_duplicate_source(obs_source_t *source, const char *name, bool create_private);
obs_sceneitem_t *obs_scene_duplicate_add(obs_scene_t *scene, obs_source_t *source);
void obs_scene_duplicate_item_data(struct obs_scene_item *dst, struct obs_scene_item *src, bool defer_texture_update,
				   bool duplicate_hotkeys);
void obs_scene_duplicate_release(obs_source_t *source);
void obs_scene_duplicate_resize(obs_scene_t *scene);

/* The original's obs_ptr_valid(scene, "obs_scene_duplicate") on a NULL scene:
 * its LOG_DEBUG line, word for word. */
void obs_scene_duplicate_null(void)
{
	obs_scene_t *scene = NULL;
	(void)obs_ptr_valid(scene, "obs_scene_duplicate");
}

void obs_scene_duplicate_lock(obs_scene_t *scene)
{
	full_lock(scene);
}

void obs_scene_duplicate_unlock(obs_scene_t *scene)
{
	full_unlock(scene);
}

obs_sceneitem_t *obs_scene_duplicate_first(obs_scene_t *scene)
{
	return scene->first_item;
}

obs_sceneitem_t *obs_scene_duplicate_next(obs_sceneitem_t *item)
{
	return item->next;
}

void obs_scene_duplicate_item_addref(obs_sceneitem_t *item)
{
	obs_sceneitem_addref(item);
}

void obs_scene_duplicate_item_release(obs_sceneitem_t *item)
{
	obs_sceneitem_release(item);
}

obs_canvas_t *obs_scene_duplicate_canvas(obs_scene_t *scene)
{
	return obs_source_get_canvas(scene->source);
}

const char *obs_scene_duplicate_id(obs_scene_t *scene)
{
	return scene->source->info.id;
}

obs_scene_t *obs_scene_duplicate_create_id(obs_canvas_t *canvas, const char *id, const char *name)
{
	return create_id(canvas, id, name);
}

obs_scene_t *obs_scene_duplicate_create_private_id(obs_canvas_t *canvas, const char *id, const char *name)
{
	return create_private_id(canvas, id, name);
}

void obs_scene_duplicate_canvas_release(obs_canvas_t *canvas)
{
	obs_canvas_release(canvas);
}

uint32_t obs_scene_duplicate_load_cx(const struct obs_scene *scene)
{
	return scene_load_cx(scene);
}

uint32_t obs_scene_duplicate_load_cy(const struct obs_scene *scene)
{
	return scene_load_cy(scene);
}

void obs_scene_duplicate_store_size(struct obs_scene *scene, uint32_t cx, uint32_t cy)
{
	scene_store_size(scene, cx, cy);
}

/* The original's field copies, in its order. */
void obs_scene_duplicate_copy_fields(obs_scene_t *new_scene, obs_scene_t *scene)
{
	new_scene->is_group = scene->is_group;
	scene_store_size(new_scene, scene_load_cx(scene), scene_load_cy(scene));
	os_atomic_store_bool(&new_scene->custom_size, os_atomic_load_bool(&scene->custom_size));
	new_scene->absolute_coordinates = scene->absolute_coordinates;
	new_scene->last_width = scene->last_width;
	new_scene->last_height = scene->last_height;
}

void obs_scene_duplicate_copy_filters(obs_scene_t *new_scene, obs_scene_t *scene)
{
	obs_source_copy_filters(new_scene->source, scene->source);
}

void obs_scene_duplicate_copy_private_settings(obs_scene_t *new_scene, obs_scene_t *scene)
{
	obs_data_apply(new_scene->source->private_settings, scene->source->private_settings);
}

bool obs_scene_duplicate_is_group(obs_scene_t *scene)
{
	return scene->is_group;
}

bool obs_scene_duplicate_item_is_group(obs_sceneitem_t *item)
{
	return item->is_group;
}

obs_source_t *obs_scene_duplicate_item_source(obs_sceneitem_t *item)
{
	return item->source;
}

obs_scene_t *obs_scene_duplicate_group_scene(obs_source_t *source)
{
	return obs_group_from_source(source);
}

obs_source_t *obs_scene_duplicate_scene_source(obs_scene_t *scene)
{
	return obs_scene_get_source(scene);
}

const char *obs_scene_duplicate_source_name(obs_source_t *source)
{
	return obs_source_get_name(source);
}

obs_source_t *obs_scene_duplicate_get_ref(obs_source_t *source)
{
	return obs_source_get_ref(source);
}

obs_source_t *obs_scene_duplicate_source(obs_source_t *source, const char *name, bool create_private)
{
	return obs_source_duplicate(source, name, create_private);
}

/* obs_scene_add(), but the caller releases the item (#7853): it keeps the
 * reference that the Rust obs_scene_add_internal() gives. */
obs_sceneitem_t *obs_scene_duplicate_add(obs_scene_t *scene, obs_source_t *source)
{
	obs_sceneitem_t *item = obs_scene_add_attach(scene, source, NULL, 0);

	if (item)
		obs_scene_add_signal(scene, item);
	return item;
}

void obs_scene_duplicate_item_data(struct obs_scene_item *dst, struct obs_scene_item *src, bool defer_texture_update,
				   bool duplicate_hotkeys)
{
	duplicate_item_data(dst, src, defer_texture_update, duplicate_hotkeys);
}

void obs_scene_duplicate_release(obs_source_t *source)
{
	obs_source_release(source);
}

void obs_scene_duplicate_resize(obs_scene_t *scene)
{
	resize_scene(scene);
}
