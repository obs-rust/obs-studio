#include "libobs/build/libobs.pch.h"

/* The item and scene fields, the statics and the obs_data_* calls of
 * scene_load_item() and scene_load() (#7148), which the Rust
 * obs_scene_load_item() and obs_scene_load() run in the original's order;
 * C keeps the items' and scenes' layout, the atomics, the lookups, the
 * coordinate conversions, the signal, the warnings, remove_all_items() and
 * obs_scene_add_internal(), so no layout is mirrored. The names and the
 * coordinate keys are Rust already (obs-scene::item_names). Hidden in
 * libobs: not EXPORT.
 *
 * scene_load_item() and scene_load() stay static here for their callers in
 * this unity group: the scene and group source types' .load in
 * obs-scene.c.h and obs_sceneitems_add_load() in
 * obs-sceneitem-save-add-fields.c.h. The statics they call are in
 * obs-scene.c.h, later in this group; the original in the reference-only
 * group reaches them through obs_scene_load_remove_all_items(),
 * obs_scene_load_store_size(), obs_scene_load_pos_from_absolute() and
 * obs_scene_load_add_internal(). */
static void remove_all_items(struct obs_scene *scene);
static inline void scene_store_size(struct obs_scene *scene, uint32_t cx, uint32_t cy);
static inline void pos_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
static inline void size_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
static obs_sceneitem_t *obs_scene_add_internal(obs_scene_t *scene, obs_source_t *source, obs_sceneitem_t *insert_after,
					       int64_t id);
extern const struct obs_source_info group_info;

/* Private immediate reconciliation; supplied by the C reference or Rust. */
void obs_sceneitem_set_visibility(struct obs_scene_item *item, bool vis);

void obs_scene_load(void *data, obs_data_t *settings);
void obs_scene_load_item(struct obs_scene *scene, obs_data_t *item_data);

bool obs_scene_load_name_equal(const char *name, const char *known);
const char *obs_scene_load_get_string(obs_data_t *data, const char *name);
bool obs_scene_load_get_bool(obs_data_t *data, const char *name);
long long obs_scene_load_get_int(obs_data_t *data, const char *name);
double obs_scene_load_get_double(obs_data_t *data, const char *name);
void obs_scene_load_get_vec2(obs_data_t *data, const char *name, obs_sceneitem_t *item, int field);
obs_data_t *obs_scene_load_get_obj(obs_data_t *data, const char *name);
obs_data_array_t *obs_scene_load_get_array(obs_data_t *data, const char *name);
bool obs_scene_load_has_user_value(obs_data_t *data, const char *name);
void obs_scene_load_set_default_int(obs_data_t *data, const char *name, long long val);
obs_data_t *obs_scene_load_data_create(void);
void obs_scene_load_data_release(obs_data_t *data);
size_t obs_scene_load_array_count(obs_data_array_t *array);
obs_data_t *obs_scene_load_array_item(obs_data_array_t *array, size_t idx);
void obs_scene_load_array_release(obs_data_array_t *array);

void obs_scene_load_remove_all_items(obs_scene_t *scene);
void obs_scene_load_store_size(obs_scene_t *scene, uint32_t cx, uint32_t cy);
void obs_scene_load_set_custom_size(obs_scene_t *scene);
void obs_scene_load_set_id_counter(obs_scene_t *scene, int64_t value);
bool obs_scene_load_private_absolute(void);
void obs_scene_load_set_scene_absolute(obs_scene_t *scene, bool value);
const char *obs_scene_load_scene_name(const obs_scene_t *scene);
void obs_scene_load_signal_item_add(obs_scene_t *scene, obs_sceneitem_t *item);

obs_source_t *obs_scene_load_source_by_uuid(const char *uuid);
obs_source_t *obs_scene_load_source_by_name(const char *name);
void obs_scene_load_source_release(obs_source_t *source);
bool obs_scene_load_source_is_group(const obs_source_t *source);
void obs_scene_load_warn_not_found(const char *name);
void obs_scene_load_warn_not_added(const char *name, const char *scene_name);

obs_sceneitem_t *obs_scene_load_add_internal(obs_scene_t *scene, obs_source_t *source, obs_sceneitem_t *insert_after,
					     int64_t id);
void obs_scene_load_set_is_group(obs_sceneitem_t *item, bool value);
void obs_scene_load_set_rot(obs_sceneitem_t *item, float value);
void obs_scene_load_set_align(obs_sceneitem_t *item, uint32_t value);
bool obs_scene_load_item_absolute(const obs_sceneitem_t *item);
void obs_scene_load_pos_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_scene_load_item_pos_from_absolute(obs_sceneitem_t *item);
void obs_scene_load_item_bounds_from_absolute(obs_sceneitem_t *item);
void obs_scene_load_release_private_settings(obs_sceneitem_t *item);
void obs_scene_load_set_private_settings(obs_sceneitem_t *item, obs_data_t *data);
void obs_scene_load_set_visibility(obs_sceneitem_t *item, bool value);
void obs_scene_load_set_locked(obs_sceneitem_t *item, bool value);
void obs_scene_load_set_bounds_type(obs_sceneitem_t *item, uint32_t value);
void obs_scene_load_set_bounds_align(obs_sceneitem_t *item, uint32_t value);
void obs_scene_load_set_crop_to_bounds(obs_sceneitem_t *item, bool value);
void obs_scene_load_set_crop(obs_sceneitem_t *item, int left, int top, int right, int bottom);
void obs_scene_load_set_scale_filter(obs_sceneitem_t *item, int value);
void obs_scene_load_set_blend_method(obs_sceneitem_t *item, int value);
void obs_scene_load_set_blend_type(obs_sceneitem_t *item, int value);
void obs_scene_load_transition(obs_sceneitem_t *item, obs_data_t *data, bool show);
void obs_scene_load_update_transform(obs_sceneitem_t *item);
void obs_scene_load_item_release(obs_sceneitem_t *item);

static inline void scene_load_item(struct obs_scene *scene, obs_data_t *item_data)
{
	obs_scene_load_item(scene, item_data);
}

static inline void scene_load(void *data, obs_data_t *settings)
{
	obs_scene_load(data, settings);
}

/* The compare the name lookups take: libobs's own astrcmpi. */
bool obs_scene_load_name_equal(const char *name, const char *known)
{
	return astrcmpi(name, known) == 0;
}

const char *obs_scene_load_get_string(obs_data_t *data, const char *name)
{
	return obs_data_get_string(data, name);
}

bool obs_scene_load_get_bool(obs_data_t *data, const char *name)
{
	return obs_data_get_bool(data, name);
}

long long obs_scene_load_get_int(obs_data_t *data, const char *name)
{
	return obs_data_get_int(data, name);
}

double obs_scene_load_get_double(obs_data_t *data, const char *name)
{
	return obs_data_get_double(data, name);
}

/* field: 0 pos, 1 scale, 2 scale_ref, 3 bounds (obs-scene::scene_load's
 * Field). A missing key leaves the field as it is. */
void obs_scene_load_get_vec2(obs_data_t *data, const char *name, obs_sceneitem_t *item, int field)
{
	struct vec2 *dst = field == 0   ? &item->pos
			   : field == 1 ? &item->scale
			   : field == 2 ? &item->scale_ref
					: &item->bounds;
	obs_data_get_vec2(data, name, dst);
}

obs_data_t *obs_scene_load_get_obj(obs_data_t *data, const char *name)
{
	return obs_data_get_obj(data, name);
}

obs_data_array_t *obs_scene_load_get_array(obs_data_t *data, const char *name)
{
	return obs_data_get_array(data, name);
}

bool obs_scene_load_has_user_value(obs_data_t *data, const char *name)
{
	return obs_data_has_user_value(data, name);
}

void obs_scene_load_set_default_int(obs_data_t *data, const char *name, long long val)
{
	obs_data_set_default_int(data, name, val);
}

obs_data_t *obs_scene_load_data_create(void)
{
	return obs_data_create();
}

void obs_scene_load_data_release(obs_data_t *data)
{
	obs_data_release(data);
}

size_t obs_scene_load_array_count(obs_data_array_t *array)
{
	return obs_data_array_count(array);
}

obs_data_t *obs_scene_load_array_item(obs_data_array_t *array, size_t idx)
{
	return obs_data_array_item(array, idx);
}

void obs_scene_load_array_release(obs_data_array_t *array)
{
	obs_data_array_release(array);
}

void obs_scene_load_remove_all_items(obs_scene_t *scene)
{
	remove_all_items(scene);
}

void obs_scene_load_store_size(obs_scene_t *scene, uint32_t cx, uint32_t cy)
{
	scene_store_size(scene, cx, cy);
}

void obs_scene_load_set_custom_size(obs_scene_t *scene)
{
	os_atomic_store_bool(&scene->custom_size, true);
}

void obs_scene_load_set_id_counter(obs_scene_t *scene, int64_t value)
{
	full_lock(scene);
	scene->id_counter = value;
	full_unlock(scene);
}

bool obs_scene_load_private_absolute(void)
{
	return obs_data_get_bool(obs->data.private_data, "AbsoluteCoordinates");
}

void obs_scene_load_set_scene_absolute(obs_scene_t *scene, bool value)
{
	scene->absolute_coordinates = value;
}

const char *obs_scene_load_scene_name(const obs_scene_t *scene)
{
	return obs_source_get_name(scene->source);
}

void obs_scene_load_signal_item_add(obs_scene_t *scene, obs_sceneitem_t *item)
{
	struct calldata params;
	uint8_t stack[128];

	calldata_init_fixed(&params, stack, sizeof(stack));
	calldata_set_ptr(&params, "scene", scene);
	calldata_set_ptr(&params, "item", item);
	signal_handler_signal(scene->source->context.signals, "item_add", &params);
}

obs_source_t *obs_scene_load_source_by_uuid(const char *uuid)
{
	return obs_get_source_by_uuid(uuid);
}

obs_source_t *obs_scene_load_source_by_name(const char *name)
{
	return obs_get_source_by_name(name);
}

void obs_scene_load_source_release(obs_source_t *source)
{
	obs_source_release(source);
}

bool obs_scene_load_source_is_group(const obs_source_t *source)
{
	return strcmp(source->info.id, group_info.id) == 0;
}

void obs_scene_load_warn_not_found(const char *name)
{
	blog(LOG_WARNING,
	     "[scene_load_item] Source %s not "
	     "found!",
	     name);
}

void obs_scene_load_warn_not_added(const char *name, const char *scene_name)
{
	blog(LOG_WARNING,
	     "[scene_load_item] Could not add source '%s' "
	     "to scene '%s'!",
	     name, scene_name);
}

obs_sceneitem_t *obs_scene_load_add_internal(obs_scene_t *scene, obs_source_t *source, obs_sceneitem_t *insert_after,
					     int64_t id)
{
	return obs_scene_add_internal(scene, source, insert_after, id);
}

void obs_scene_load_set_is_group(obs_sceneitem_t *item, bool value)
{
	item->is_group = value;
}

void obs_scene_load_set_rot(obs_sceneitem_t *item, float value)
{
	item->rot = value;
}

void obs_scene_load_set_align(obs_sceneitem_t *item, uint32_t value)
{
	item->align = value;
}

bool obs_scene_load_item_absolute(const obs_sceneitem_t *item)
{
	return item->absolute_coordinates;
}

void obs_scene_load_pos_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	pos_from_absolute(dst, v, item);
}

void obs_scene_load_item_pos_from_absolute(obs_sceneitem_t *item)
{
	pos_from_absolute(&item->pos, &item->pos, item);
}

void obs_scene_load_item_bounds_from_absolute(obs_sceneitem_t *item)
{
	size_from_absolute(&item->bounds, &item->bounds, item);
}

void obs_scene_load_release_private_settings(obs_sceneitem_t *item)
{
	obs_data_release(item->private_settings);
}

void obs_scene_load_set_private_settings(obs_sceneitem_t *item, obs_data_t *data)
{
	item->private_settings = data;
}

void obs_scene_load_set_visibility(obs_sceneitem_t *item, bool value)
{
	obs_sceneitem_set_visibility(item, value);
}

void obs_scene_load_set_locked(obs_sceneitem_t *item, bool value)
{
	obs_sceneitem_set_locked(item, value);
}

void obs_scene_load_set_bounds_type(obs_sceneitem_t *item, uint32_t value)
{
	item->bounds_type = (enum obs_bounds_type)value;
}

void obs_scene_load_set_bounds_align(obs_sceneitem_t *item, uint32_t value)
{
	item->bounds_align = value;
}

void obs_scene_load_set_crop_to_bounds(obs_sceneitem_t *item, bool value)
{
	item->crop_to_bounds = value;
}

void obs_scene_load_set_crop(obs_sceneitem_t *item, int left, int top, int right, int bottom)
{
	struct obs_sceneitem_crop crop = {
		.left = left,
		.top = top,
		.right = right,
		.bottom = bottom,
	};
	obs_sceneitem_set_crop(item, &crop);
}

void obs_scene_load_set_scale_filter(obs_sceneitem_t *item, int value)
{
	item->scale_filter = (enum obs_scale_type)value;
}

void obs_scene_load_set_blend_method(obs_sceneitem_t *item, int value)
{
	item->blend_method = (enum obs_blending_method)value;
}

void obs_scene_load_set_blend_type(obs_sceneitem_t *item, int value)
{
	item->blend_type = (enum obs_blending_type)value;
}

void obs_scene_load_transition(obs_sceneitem_t *item, obs_data_t *data, bool show)
{
	obs_sceneitem_transition_load(item, data, show);
}

/* The reference the Rust obs_scene_add_internal() gives its caller (#7740). */
void obs_scene_load_item_release(obs_sceneitem_t *item)
{
	obs_sceneitem_release(item);
}

void obs_scene_load_update_transform(obs_sceneitem_t *item)
{
	update_item_transform(item, false);
}
