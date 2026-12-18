#include "libobs/build/libobs.pch.h"

/* The item and scene fields, the statics and the obs_data_* calls of
 * scene_save_item() and scene_save() (#7117), which the Rust
 * obs_scene_save_item() and obs_scene_save() run in the original's order;
 * C keeps the items' and scenes' layout, the atomics, the locks, the
 * coordinate conversions, get_ungrouped_transform() and the transition
 * objects, so no layout is mirrored. The names and the relative-keys choice
 * are Rust already (obs-scene::item_names). Hidden in libobs: not EXPORT.
 *
 * scene_save_item() and scene_save() stay static here for their callers in
 * this unity group: the scene and group source types' .save in
 * obs-scene.c.h and obs_sceneitem_save_item() in
 * obs-sceneitem-save-add-fields.c.h. The statics they call are in
 * obs-scene.c.h, later in this group. */
static void get_ungrouped_transform(obs_sceneitem_t *group, obs_sceneitem_t *item, struct vec2 *pos, struct vec2 *scale,
				    float *rot);
static inline void pos_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
static inline void size_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
static inline void item_canvas_scale(struct vec2 *dst, const obs_sceneitem_t *item);
static inline void full_lock(struct obs_scene *scene);
static inline void full_unlock(struct obs_scene *scene);
static inline uint32_t scene_load_cx(const struct obs_scene *scene);
static inline uint32_t scene_load_cy(const struct obs_scene *scene);

void obs_scene_save(void *data, obs_data_t *settings);
void obs_scene_save_item(obs_data_array_t *array, struct obs_scene_item *item, struct obs_scene_item *backup_group);

obs_data_t *obs_scene_save_data_create(void);
void obs_scene_save_data_release(obs_data_t *data);
void obs_scene_save_set_string(obs_data_t *data, const char *name, const char *val);
void obs_scene_save_set_bool(obs_data_t *data, const char *name, bool val);
void obs_scene_save_set_double(obs_data_t *data, const char *name, double val);
void obs_scene_save_set_int(obs_data_t *data, const char *name, long long val);
void obs_scene_save_set_vec2(obs_data_t *data, const char *name, const struct vec2 *val);
void obs_scene_save_set_obj(obs_data_t *data, const char *name, obs_data_t *obj);
void obs_scene_save_set_array(obs_data_t *data, const char *name, obs_data_array_t *array);
obs_data_array_t *obs_scene_save_array_create(void);
void obs_scene_save_array_push_back(obs_data_array_t *array, obs_data_t *obj);
void obs_scene_save_array_release(obs_data_array_t *array);

const char *obs_scene_save_item_name(const obs_sceneitem_t *item);
const char *obs_scene_save_item_uuid(const obs_sceneitem_t *item);
void obs_scene_save_item_pos(const obs_sceneitem_t *item, struct vec2 *pos);
void obs_scene_save_item_scale(const obs_sceneitem_t *item, struct vec2 *scale);
float obs_scene_save_item_rot(const obs_sceneitem_t *item);
void obs_scene_save_ungrouped_transform(obs_sceneitem_t *group, obs_sceneitem_t *item, struct vec2 *pos,
					struct vec2 *scale, float *rot);
bool obs_scene_save_item_visible(const obs_sceneitem_t *item);
bool obs_scene_save_item_locked(const obs_sceneitem_t *item);
void obs_scene_save_item_scale_ref(const obs_sceneitem_t *item, struct vec2 *scale_ref);
int obs_scene_save_item_align(const obs_sceneitem_t *item);
int obs_scene_save_item_bounds_type(const obs_sceneitem_t *item);
int obs_scene_save_item_bounds_align(const obs_sceneitem_t *item);
bool obs_scene_save_item_crop_to_bounds(const obs_sceneitem_t *item);
void obs_scene_save_item_crop(const obs_sceneitem_t *item, int *left, int *top, int *right, int *bottom);
int64_t obs_scene_save_item_id(const obs_sceneitem_t *item);
bool obs_scene_save_item_absolute(const obs_sceneitem_t *item);
void obs_scene_save_pos_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_scene_save_item_canvas_scale(struct vec2 *dst, const obs_sceneitem_t *item);
void obs_scene_save_item_bounds(const obs_sceneitem_t *item, struct vec2 *bounds);
void obs_scene_save_size_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
bool obs_scene_save_item_is_group(const obs_sceneitem_t *item);
obs_scene_t *obs_scene_save_group_scene(const obs_sceneitem_t *group);
int obs_scene_save_item_scale_filter(const obs_sceneitem_t *item);
int obs_scene_save_item_blend_method(const obs_sceneitem_t *item);
int obs_scene_save_item_blend_type(const obs_sceneitem_t *item);
obs_data_t *obs_scene_save_transition(obs_sceneitem_t *item, bool show);
obs_data_t *obs_scene_save_item_private_settings(const obs_sceneitem_t *item);

void obs_scene_save_full_lock(obs_scene_t *scene);
void obs_scene_save_full_unlock(obs_scene_t *scene);
obs_sceneitem_t *obs_scene_save_first(const obs_scene_t *scene);
obs_sceneitem_t *obs_scene_save_next(const obs_sceneitem_t *item);
int64_t obs_scene_save_id_counter(const obs_scene_t *scene);
bool obs_scene_save_custom_size(const obs_scene_t *scene);
uint32_t obs_scene_save_cx(const obs_scene_t *scene);
uint32_t obs_scene_save_cy(const obs_scene_t *scene);

static inline void scene_save_item(obs_data_array_t *array, struct obs_scene_item *item,
				   struct obs_scene_item *backup_group)
{
	obs_scene_save_item(array, item, backup_group);
}

static inline void scene_save(void *data, obs_data_t *settings)
{
	obs_scene_save(data, settings);
}

obs_data_t *obs_scene_save_data_create(void)
{
	return obs_data_create();
}

void obs_scene_save_data_release(obs_data_t *data)
{
	obs_data_release(data);
}

void obs_scene_save_set_string(obs_data_t *data, const char *name, const char *val)
{
	obs_data_set_string(data, name, val);
}

void obs_scene_save_set_bool(obs_data_t *data, const char *name, bool val)
{
	obs_data_set_bool(data, name, val);
}

void obs_scene_save_set_double(obs_data_t *data, const char *name, double val)
{
	obs_data_set_double(data, name, val);
}

void obs_scene_save_set_int(obs_data_t *data, const char *name, long long val)
{
	obs_data_set_int(data, name, val);
}

void obs_scene_save_set_vec2(obs_data_t *data, const char *name, const struct vec2 *val)
{
	obs_data_set_vec2(data, name, val);
}

void obs_scene_save_set_obj(obs_data_t *data, const char *name, obs_data_t *obj)
{
	obs_data_set_obj(data, name, obj);
}

void obs_scene_save_set_array(obs_data_t *data, const char *name, obs_data_array_t *array)
{
	obs_data_set_array(data, name, array);
}

obs_data_array_t *obs_scene_save_array_create(void)
{
	return obs_data_array_create();
}

void obs_scene_save_array_push_back(obs_data_array_t *array, obs_data_t *obj)
{
	obs_data_array_push_back(array, obj);
}

void obs_scene_save_array_release(obs_data_array_t *array)
{
	obs_data_array_release(array);
}

const char *obs_scene_save_item_name(const obs_sceneitem_t *item)
{
	return obs_source_get_name(item->source);
}

const char *obs_scene_save_item_uuid(const obs_sceneitem_t *item)
{
	return obs_source_get_uuid(item->source);
}

void obs_scene_save_item_pos(const obs_sceneitem_t *item, struct vec2 *pos)
{
	*pos = item->pos;
}

void obs_scene_save_item_scale(const obs_sceneitem_t *item, struct vec2 *scale)
{
	*scale = item->scale;
}

float obs_scene_save_item_rot(const obs_sceneitem_t *item)
{
	return item->rot;
}

void obs_scene_save_ungrouped_transform(obs_sceneitem_t *group, obs_sceneitem_t *item, struct vec2 *pos,
					struct vec2 *scale, float *rot)
{
	get_ungrouped_transform(group, item, pos, scale, rot);
}

bool obs_scene_save_item_visible(const obs_sceneitem_t *item)
{
	return os_atomic_load_bool(&item->user_visible);
}

bool obs_scene_save_item_locked(const obs_sceneitem_t *item)
{
	return item->locked;
}

void obs_scene_save_item_scale_ref(const obs_sceneitem_t *item, struct vec2 *scale_ref)
{
	*scale_ref = item->scale_ref;
}

int obs_scene_save_item_align(const obs_sceneitem_t *item)
{
	return (int)item->align;
}

int obs_scene_save_item_bounds_type(const obs_sceneitem_t *item)
{
	return (int)item->bounds_type;
}

int obs_scene_save_item_bounds_align(const obs_sceneitem_t *item)
{
	return (int)item->bounds_align;
}

bool obs_scene_save_item_crop_to_bounds(const obs_sceneitem_t *item)
{
	return item->crop_to_bounds;
}

void obs_scene_save_item_crop(const obs_sceneitem_t *item, int *left, int *top, int *right, int *bottom)
{
	*left = (int)item->crop.left;
	*top = (int)item->crop.top;
	*right = (int)item->crop.right;
	*bottom = (int)item->crop.bottom;
}

int64_t obs_scene_save_item_id(const obs_sceneitem_t *item)
{
	return item->id;
}

bool obs_scene_save_item_absolute(const obs_sceneitem_t *item)
{
	return item->absolute_coordinates;
}

void obs_scene_save_pos_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	pos_to_absolute(dst, v, item);
}

void obs_scene_save_item_canvas_scale(struct vec2 *dst, const obs_sceneitem_t *item)
{
	item_canvas_scale(dst, item);
}

void obs_scene_save_item_bounds(const obs_sceneitem_t *item, struct vec2 *bounds)
{
	*bounds = item->bounds;
}

void obs_scene_save_size_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	size_to_absolute(dst, v, item);
}

bool obs_scene_save_item_is_group(const obs_sceneitem_t *item)
{
	return item->is_group;
}

obs_scene_t *obs_scene_save_group_scene(const obs_sceneitem_t *group)
{
	return group->source->context.data;
}

int obs_scene_save_item_scale_filter(const obs_sceneitem_t *item)
{
	return (int)item->scale_filter;
}

int obs_scene_save_item_blend_method(const obs_sceneitem_t *item)
{
	return (int)item->blend_method;
}

int obs_scene_save_item_blend_type(const obs_sceneitem_t *item)
{
	return (int)item->blend_type;
}

obs_data_t *obs_scene_save_transition(obs_sceneitem_t *item, bool show)
{
	return obs_sceneitem_transition_save(item, show);
}

obs_data_t *obs_scene_save_item_private_settings(const obs_sceneitem_t *item)
{
	return item->private_settings;
}

void obs_scene_save_full_lock(obs_scene_t *scene)
{
	full_lock(scene);
}

void obs_scene_save_full_unlock(obs_scene_t *scene)
{
	full_unlock(scene);
}

obs_sceneitem_t *obs_scene_save_first(const obs_scene_t *scene)
{
	return scene->first_item;
}

obs_sceneitem_t *obs_scene_save_next(const obs_sceneitem_t *item)
{
	return item->next;
}

int64_t obs_scene_save_id_counter(const obs_scene_t *scene)
{
	return scene->id_counter;
}

bool obs_scene_save_custom_size(const obs_scene_t *scene)
{
	return os_atomic_load_bool(&scene->custom_size);
}

uint32_t obs_scene_save_cx(const obs_scene_t *scene)
{
	return scene_load_cx(scene);
}

uint32_t obs_scene_save_cy(const obs_scene_t *scene)
{
	return scene_load_cy(scene);
}
