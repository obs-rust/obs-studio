/* Tier 3: the unchanged scene_save() and scene_save_item() of
 * libobs/obs-scene-save.c.h (#7117) as oracle_scene_save() and
 * oracle_scene_save_item(), against the Rust exports obs_scene_save() and
 * obs_scene_save_item(). Both run on the same real-layout scenes, sources
 * and items (a scene with plain items and a group, the group's scene, and a
 * group nested in it) and through the same recording stand-ins for the
 * obs_data_* calls, obs_source_get_name()/_uuid(),
 * obs_sceneitem_transition_save(), get_ungrouped_transform(),
 * pos_to_absolute(), size_to_absolute(), item_canvas_scale(), full_lock(),
 * full_unlock(), scene_load_cx() and scene_load_cy(); the export goes through
 * the production adapter (libobs/obs-scene-save-fields.c.h, compiled here),
 * the original reaches the static helpers through the same adapter, as in
 * the C reference. The names and obs_scene_item_save_relative() are the Rust
 * exports for both. Each call is logged in order with its object, a hash of
 * its key and its value (strings hashed, floats as bits); after the call
 * every data object's and array's reference count is logged. The obs_data_*
 * calls stay stand-ins here: MSVC may pull this member into a harness that
 * does not link Rust obs-data. Planted mutants of the original run through
 * the same probe. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define SS_TLS __declspec(thread)
#else
#define SS_TLS _Thread_local
#endif

enum ss_op {
	OP_CREATE = 1,
	OP_RELEASE,
	OP_SET_STRING,
	OP_SET_BOOL,
	OP_SET_DOUBLE,
	OP_SET_INT,
	OP_SET_VEC2,
	OP_SET_OBJ,
	OP_SET_ARRAY,
	OP_ARRAY_CREATE,
	OP_PUSH_BACK,
	OP_ARRAY_RELEASE,
	OP_NAME,
	OP_UUID,
	OP_TRANSITION,
	OP_UNGROUP,
	OP_POS_ABS,
	OP_SIZE_ABS,
	OP_CANVAS_SCALE,
	OP_LOCK,
	OP_UNLOCK,
	OP_CX,
	OP_CY,
	OP_REFS,
	OP_ARRAY_REFS,
};

#define SS_LOG_MAX 640
#define SS_ITEMS 7
#define SS_GROUP 3
#define SS_NESTED 5
#define SS_SCENES 3
#define SS_HANDLES 64
#define SS_ARRAYS 4
/* Handles 0 (the settings) and 1..7 (the items' private settings) exist
 * before the call. */
#define SS_FIRST_HANDLE (1 + SS_ITEMS)

struct ss_entry {
	unsigned op;
	unsigned a;
	uint64_t b;
	uint64_t c;
};

/* The call as the Rust test passes it. Items 0..2 are plain items of the
 * scene, item 3 a group the scene holds at `group_at`, items 4 and 5 the
 * group's children; with `nested`, item 5 is a group too, holding item 6. */
struct ss_script {
	/* 0: scene_save() of the scene; 1: scene_save_item(target, NULL);
	 * 2: scene_save_item(target, the group); 3: scene_save() of the
	 * group's scene. */
	uint32_t entry;
	uint32_t target;
	uint32_t count;
	int32_t group_at;
	uint32_t children;
	bool nested;
	bool custom_size;
	uint32_t absolute;
	uint32_t visible;
	uint32_t locked;
	uint32_t crop_to_bounds;
	uint32_t null_name;
	int32_t align[SS_ITEMS];
	int32_t bounds_type[SS_ITEMS];
	int32_t bounds_align[SS_ITEMS];
	int32_t scale_filter[SS_ITEMS];
	int32_t blend_method[SS_ITEMS];
	int32_t blend_type[SS_ITEMS];
	int32_t crop[SS_ITEMS][4];
	float pos[SS_ITEMS][2];
	float scale[SS_ITEMS][2];
	float bounds[SS_ITEMS][2];
	float scale_ref[SS_ITEMS][2];
	float rot[SS_ITEMS];
	uint32_t cx;
	uint32_t cy;
	int64_t id[SS_ITEMS];
	int64_t id_counter;
};

struct ss_log {
	unsigned count;
	struct ss_entry entries[SS_LOG_MAX];
};

struct ss_world {
	struct obs_scene scenes[SS_SCENES];
	struct obs_source sources[SS_ITEMS];
	struct obs_scene_item items[SS_ITEMS];
	int handle_refs[SS_HANDLES];
	int array_refs[SS_ARRAYS];
	char handles[SS_HANDLES];
	char arrays[SS_ARRAYS];
	unsigned next_handle;
	unsigned next_array;
};

struct ss_run {
	struct ss_log *log;
	const struct ss_script *script;
	struct ss_world *world;
};

static SS_TLS struct ss_run *current_run;

static const char *const names[SS_ITEMS] = {"src-0", "src-1", "src-2", "group", "child-4", "child-5", "nested-6"};
static const char *const uuids[SS_ITEMS] = {"uuid-0", "uuid-1", "uuid-2", "uuid-3", "uuid-4", "uuid-5", "uuid-6"};

static uint64_t hash(const char *s)
{
	if (!s)
		return 0;
	uint64_t h = 14695981039346656037ull;
	for (; *s; s++) {
		h ^= (uint64_t)(unsigned char)*s;
		h *= 1099511628211ull;
	}
	return h;
}

static uint32_t bits(float f)
{
	uint32_t u;
	memcpy(&u, &f, sizeof(u));
	return u;
}

static uint64_t bits2(const struct vec2 *v)
{
	return ((uint64_t)bits(v->x) << 32) | bits(v->y);
}

static unsigned which(const void *ptr)
{
	struct ss_world *w = current_run->world;
	if (!ptr)
		return 0;
	for (unsigned i = 0; i < SS_ITEMS; i++) {
		if (ptr == &w->items[i])
			return 10 + i;
		if (ptr == &w->sources[i])
			return 60 + i;
	}
	for (unsigned i = 0; i < SS_SCENES; i++) {
		if (ptr == &w->scenes[i])
			return 50 + i;
	}
	for (unsigned i = 0; i < SS_HANDLES; i++) {
		if (ptr == &w->handles[i])
			return 100 + i;
	}
	for (unsigned i = 0; i < SS_ARRAYS; i++) {
		if (ptr == &w->arrays[i])
			return 200 + i;
	}
	return 999;
}

static void record(unsigned op, const void *obj, uint64_t b, uint64_t c)
{
	struct ss_log *log = current_run->log;
	if (log->count < SS_LOG_MAX) {
		struct ss_entry *e = &log->entries[log->count];
		memset(e, 0, sizeof(*e));
		e->op = op;
		e->a = which(obj);
		e->b = b;
		e->c = c;
	}
	log->count++;
}

static int *handle_refs(const void *data)
{
	struct ss_world *w = current_run->world;
	for (unsigned i = 0; i < SS_HANDLES; i++) {
		if (data == &w->handles[i])
			return &w->handle_refs[i];
	}
	return NULL;
}

static int *array_refs(const void *array)
{
	struct ss_world *w = current_run->world;
	for (unsigned i = 0; i < SS_ARRAYS; i++) {
		if (array == &w->arrays[i])
			return &w->array_refs[i];
	}
	return NULL;
}

static void addref(int *refs)
{
	if (refs)
		(*refs)++;
}

static void unref(int *refs)
{
	if (refs)
		(*refs)--;
}

static obs_data_t *new_handle(void)
{
	struct ss_world *w = current_run->world;
	if (w->next_handle >= SS_HANDLES)
		abort();
	unsigned i = w->next_handle++;
	w->handle_refs[i] = 1;
	return (obs_data_t *)(void *)&w->handles[i];
}

static obs_data_t *rec_data_create(void)
{
	obs_data_t *data = new_handle();
	record(OP_CREATE, data, 0, 0);
	return data;
}

static void rec_data_release(obs_data_t *data)
{
	record(OP_RELEASE, data, 0, 0);
	unref(handle_refs(data));
}

static void rec_set_string(obs_data_t *data, const char *name, const char *val)
{
	record(OP_SET_STRING, data, hash(name), hash(val));
}

static void rec_set_bool(obs_data_t *data, const char *name, bool val)
{
	record(OP_SET_BOOL, data, hash(name), val);
}

static void rec_set_double(obs_data_t *data, const char *name, double val)
{
	uint64_t u;
	memcpy(&u, &val, sizeof(u));
	record(OP_SET_DOUBLE, data, hash(name), u);
}

static void rec_set_int(obs_data_t *data, const char *name, long long val)
{
	record(OP_SET_INT, data, hash(name), (uint64_t)val);
}

static void rec_set_vec2(obs_data_t *data, const char *name, const struct vec2 *val)
{
	record(OP_SET_VEC2, data, hash(name), bits2(val));
}

static void rec_set_obj(obs_data_t *data, const char *name, obs_data_t *obj)
{
	record(OP_SET_OBJ, data, hash(name), which(obj));
	addref(handle_refs(obj));
}

static void rec_set_array(obs_data_t *data, const char *name, obs_data_array_t *array)
{
	record(OP_SET_ARRAY, data, hash(name), which(array));
	addref(array_refs(array));
}

static obs_data_array_t *rec_array_create(void)
{
	struct ss_world *w = current_run->world;
	if (w->next_array >= SS_ARRAYS)
		abort();
	unsigned i = w->next_array++;
	w->array_refs[i] = 1;
	obs_data_array_t *array = (obs_data_array_t *)(void *)&w->arrays[i];
	record(OP_ARRAY_CREATE, array, 0, 0);
	return array;
}

static size_t rec_array_push_back(obs_data_array_t *array, obs_data_t *obj)
{
	record(OP_PUSH_BACK, array, which(obj), 0);
	addref(handle_refs(obj));
	return 0;
}

static void rec_array_release(obs_data_array_t *array)
{
	record(OP_ARRAY_RELEASE, array, 0, 0);
	unref(array_refs(array));
}

static unsigned source_index(const obs_source_t *source)
{
	return which(source) - 60;
}

static const char *rec_get_name(const obs_source_t *source)
{
	record(OP_NAME, source, 0, 0);
	unsigned i = source_index(source);
	if (i >= SS_ITEMS || (current_run->script->null_name >> i) & 1)
		return NULL;
	return names[i];
}

static const char *rec_get_uuid(const obs_source_t *source)
{
	record(OP_UUID, source, 0, 0);
	unsigned i = source_index(source);
	return i < SS_ITEMS ? uuids[i] : NULL;
}

static obs_data_t *rec_transition_save(struct obs_scene_item *item, bool show)
{
	obs_data_t *data = new_handle();
	record(OP_TRANSITION, item, show, which(data));
	return data;
}

static void rec_ungrouped(obs_sceneitem_t *group, obs_sceneitem_t *item, struct vec2 *pos, struct vec2 *scale,
			  float *rot)
{
	record(OP_UNGROUP, item, which(group), bits2(pos) ^ ((uint64_t)bits2(scale) << 1) ^ bits(*rot));
	pos->x += 3.5f + (float)which(group);
	pos->y -= 1.25f;
	scale->x *= 2.0f;
	scale->y *= 0.5f;
	*rot += 10.0f;
}

static inline void rec_pos_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	record(OP_POS_ABS, item, bits2(v), 0);
	dst->x = v->x * 100.0f + 1.0f;
	dst->y = v->y * 50.0f - 2.0f;
}

static inline void rec_size_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	record(OP_SIZE_ABS, item, bits2(v), 0);
	dst->x = v->x * 30.0f;
	dst->y = v->y * 40.0f + 0.5f;
}

static inline void rec_canvas_scale(struct vec2 *dst, const obs_sceneitem_t *item)
{
	record(OP_CANVAS_SCALE, item, 0, 0);
	dst->x = item->scale.x * 3.0f;
	dst->y = item->scale.y * 5.0f;
}

static inline void rec_full_lock(struct obs_scene *scene)
{
	record(OP_LOCK, scene, 0, 0);
}

static inline void rec_full_unlock(struct obs_scene *scene)
{
	record(OP_UNLOCK, scene, 0, 0);
}

static inline uint32_t rec_load_cx(const struct obs_scene *scene)
{
	record(OP_CX, scene, 0, 0);
	return (uint32_t)scene->cx;
}

static inline uint32_t rec_load_cy(const struct obs_scene *scene)
{
	record(OP_CY, scene, 0, 0);
	return (uint32_t)scene->cy;
}

/* For the adapter and the original alike. */
#define obs_data_create rec_data_create
#define obs_data_release rec_data_release
#define obs_data_set_string rec_set_string
#define obs_data_set_bool rec_set_bool
#define obs_data_set_double rec_set_double
#define obs_data_set_int rec_set_int
#define obs_data_set_vec2 rec_set_vec2
#define obs_data_set_obj rec_set_obj
#define obs_data_set_array rec_set_array
#define obs_data_array_create rec_array_create
#define obs_data_array_push_back rec_array_push_back
#define obs_data_array_release rec_array_release
#define obs_source_get_name rec_get_name
#define obs_source_get_uuid rec_get_uuid
#define obs_sceneitem_transition_save rec_transition_save

/* The statics of obs-scene.c.h the adapter hands over. */
#define get_ungrouped_transform rec_ungrouped
#define pos_to_absolute rec_pos_to_absolute
#define size_to_absolute rec_size_to_absolute
#define item_canvas_scale rec_canvas_scale
#define full_lock rec_full_lock
#define full_unlock rec_full_unlock
#define scene_load_cx rec_load_cx
#define scene_load_cy rec_load_cy
#define scene_save fields_scene_save
#define scene_save_item fields_scene_save_item

/* The production adapter the Rust exports call. */
#include "libobs/obs-scene-save-fields.c.h"
#undef scene_save_item
#undef scene_save
#undef scene_load_cy
#undef scene_load_cx
#undef full_unlock
#undef full_lock
#undef item_canvas_scale
#undef size_to_absolute
#undef pos_to_absolute
#undef get_ungrouped_transform

/* The original, which reaches the static helpers through the adapter, as in
 * the C reference, and calls the data stand-ins itself. */
#include "libobs/obs-scene-save.c.h"

void oracle_scene_save(void *data, obs_data_t *settings);
void oracle_scene_save_item(obs_data_array_t *array, struct obs_scene_item *item, struct obs_scene_item *backup_group);

void oracle_scene_save(void *data, obs_data_t *settings)
{
	scene_save(data, settings);
}

void oracle_scene_save_item(obs_data_array_t *array, struct obs_scene_item *item, struct obs_scene_item *backup_group)
{
	scene_save_item(array, item, backup_group);
}

typedef void (*scene_fn)(void *data, obs_data_t *settings);
typedef void (*item_fn)(obs_data_array_t *array, struct obs_scene_item *item, struct obs_scene_item *backup_group);

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool backup_false;
	bool skip_ungroup;
	bool invert_relative;
	bool scale_from_ungrouped;
	bool no_group_lock;
	bool push_before_children;
	bool child_not_backup;
	bool keep_show;
	bool always_size;
	bool array_before_unlock;
	bool visible_from_locked;
	bool rel_from_item;
	bool skip_private;
	bool counter_after_unlock;
};

static SS_TLS const struct mutant_shape *current_shape;

static void mutant_item(obs_data_array_t *array, struct obs_scene_item *item, struct obs_scene_item *backup_group)
{
	const struct mutant_shape *m = current_shape;
	obs_data_t *item_data = obs_data_create();
	const char *name = obs_source_get_name(item->source);
	const char *src_uuid = obs_source_get_uuid(item->source);
	struct vec2 pos = item->pos;
	struct vec2 scale = item->scale;
	float rot = item->rot;

	if (backup_group && !m->skip_ungroup)
		obs_scene_save_ungrouped_transform(backup_group, item, &pos, &scale, &rot);

	obs_data_set_string(item_data, "name", name);
	obs_data_set_string(item_data, "source_uuid", src_uuid);
	obs_data_set_bool(item_data, "visible", m->visible_from_locked ? item->locked : item->user_visible);
	obs_data_set_bool(item_data, "locked", item->locked);
	obs_data_set_double(item_data, "rot", (double)rot);
	obs_data_set_vec2(item_data, "scale_ref", &item->scale_ref);
	obs_data_set_int(item_data, "align", (int)item->align);
	obs_data_set_int(item_data, "bounds_type", (int)item->bounds_type);
	obs_data_set_int(item_data, "bounds_align", (int)item->bounds_align);
	obs_data_set_bool(item_data, "bounds_crop", item->crop_to_bounds);
	obs_data_set_int(item_data, "crop_left", (int)item->crop.left);
	obs_data_set_int(item_data, "crop_top", (int)item->crop.top);
	obs_data_set_int(item_data, "crop_right", (int)item->crop.right);
	obs_data_set_int(item_data, "crop_bottom", (int)item->crop.bottom);
	obs_data_set_int(item_data, "id", item->id);
	obs_data_set_bool(item_data, "group_item_backup", m->backup_false ? false : !!backup_group);

	bool relative = obs_scene_item_save_relative(item->absolute_coordinates);
	if (m->invert_relative)
		relative = !relative;
	if (relative) {
		struct vec2 tmp_abs;
		obs_scene_save_pos_to_absolute(&tmp_abs, &pos, item);
		obs_data_set_vec2(item_data, "pos", &tmp_abs);
		obs_data_set_vec2(item_data, "pos_rel", m->rel_from_item ? &item->pos : &pos);

		if (m->scale_from_ungrouped)
			tmp_abs = scale;
		else
			obs_scene_save_item_canvas_scale(&tmp_abs, item);
		obs_data_set_vec2(item_data, "scale", &tmp_abs);
		obs_data_set_vec2(item_data, "scale_rel", &scale);

		obs_scene_save_size_to_absolute(&tmp_abs, &item->bounds, item);
		obs_data_set_vec2(item_data, "bounds", &tmp_abs);
		obs_data_set_vec2(item_data, "bounds_rel", &item->bounds);
	} else {
		obs_data_set_vec2(item_data, "pos", &pos);
		obs_data_set_vec2(item_data, "scale", &scale);
		obs_data_set_vec2(item_data, "bounds", &item->bounds);
	}

	if (m->push_before_children)
		obs_data_array_push_back(array, item_data);

	if (item->is_group) {
		obs_scene_t *group_scene = item->source->context.data;
		if (!m->no_group_lock)
			obs_scene_save_full_lock(group_scene);
		for (obs_sceneitem_t *group_item = group_scene->first_item; group_item; group_item = group_item->next)
			mutant_item(array, group_item, m->child_not_backup ? NULL : item);
		if (!m->no_group_lock)
			obs_scene_save_full_unlock(group_scene);
	}

	obs_data_set_string(item_data, "scale_filter", obs_scene_item_scale_filter_name((int)item->scale_filter));
	obs_data_set_string(item_data, "blend_method", obs_scene_item_blend_method_name((int)item->blend_method));
	obs_data_set_string(item_data, "blend_type", obs_scene_item_blend_type_name((int)item->blend_type));

	obs_data_t *show_data = obs_sceneitem_transition_save(item, true);
	obs_data_set_obj(item_data, "show_transition", show_data);
	if (!m->keep_show)
		obs_data_release(show_data);

	obs_data_t *hide_data = obs_sceneitem_transition_save(item, false);
	obs_data_set_obj(item_data, "hide_transition", hide_data);
	obs_data_release(hide_data);

	if (!m->skip_private)
		obs_data_set_obj(item_data, "private_settings", item->private_settings);

	if (!m->push_before_children)
		obs_data_array_push_back(array, item_data);
	obs_data_release(item_data);
}

static void mutant_scene(void *data, obs_data_t *settings)
{
	const struct mutant_shape *m = current_shape;
	struct obs_scene *scene = data;
	obs_data_array_t *array = obs_data_array_create();

	obs_scene_save_full_lock(scene);
	for (struct obs_scene_item *item = scene->first_item; item; item = item->next)
		mutant_item(array, item, NULL);

	if (!m->counter_after_unlock)
		obs_data_set_int(settings, "id_counter", scene->id_counter);
	const bool custom_size = scene->custom_size;
	obs_data_set_bool(settings, "custom_size", custom_size);
	if (custom_size || m->always_size) {
		obs_data_set_int(settings, "cx", obs_scene_save_cx(scene));
		obs_data_set_int(settings, "cy", obs_scene_save_cy(scene));
	}
	if (m->array_before_unlock)
		obs_data_set_array(settings, "items", array);

	obs_scene_save_full_unlock(scene);

	if (m->counter_after_unlock)
		obs_data_set_int(settings, "id_counter", scene->id_counter);
	if (!m->array_before_unlock)
		obs_data_set_array(settings, "items", array);
	obs_data_array_release(array);
}

#define SS_MUTANTS 14

static const struct mutant_shape shapes[SS_MUTANTS] = {
	{.backup_false = true},        {.skip_ungroup = true},
	{.invert_relative = true},     {.scale_from_ungrouped = true},
	{.no_group_lock = true},       {.push_before_children = true},
	{.child_not_backup = true},    {.keep_show = true},
	{.always_size = true},         {.array_before_unlock = true},
	{.visible_from_locked = true}, {.rel_from_item = true},
	{.skip_private = true},        {.counter_after_unlock = true},
};

unsigned oracle_scene_save_probe(scene_fn scene_actual, item_fn item_actual, const struct ss_script *script);
unsigned oracle_scene_save_mutants(void);
unsigned oracle_scene_save_mutant_probe(unsigned index, const struct ss_script *script);

static void link_list(struct obs_scene *scene, struct obs_scene_item **list, unsigned count)
{
	scene->first_item = count ? list[0] : NULL;
	for (unsigned i = 0; i < count; i++) {
		list[i]->parent = scene;
		list[i]->next = i + 1 < count ? list[i + 1] : NULL;
		list[i]->prev = i ? list[i - 1] : NULL;
	}
}

static void build(struct ss_world *w, const struct ss_script *s)
{
	for (unsigned i = 0; i < SS_ITEMS; i++) {
		struct obs_scene_item *item = &w->items[i];
		item->source = &w->sources[i];
		item->absolute_coordinates = (s->absolute >> i) & 1;
		item->user_visible = (s->visible >> i) & 1;
		item->locked = (s->locked >> i) & 1;
		item->crop_to_bounds = (s->crop_to_bounds >> i) & 1;
		item->align = (uint32_t)s->align[i];
		item->bounds_type = (enum obs_bounds_type)s->bounds_type[i];
		item->bounds_align = (uint32_t)s->bounds_align[i];
		item->scale_filter = (enum obs_scale_type)s->scale_filter[i];
		item->blend_method = (enum obs_blending_method)s->blend_method[i];
		item->blend_type = (enum obs_blending_type)s->blend_type[i];
		item->crop.left = s->crop[i][0];
		item->crop.top = s->crop[i][1];
		item->crop.right = s->crop[i][2];
		item->crop.bottom = s->crop[i][3];
		item->id = s->id[i];
		item->pos.x = s->pos[i][0];
		item->pos.y = s->pos[i][1];
		item->scale.x = s->scale[i][0];
		item->scale.y = s->scale[i][1];
		item->bounds.x = s->bounds[i][0];
		item->bounds.y = s->bounds[i][1];
		item->scale_ref.x = s->scale_ref[i][0];
		item->scale_ref.y = s->scale_ref[i][1];
		item->rot = s->rot[i];
		item->private_settings = (obs_data_t *)(void *)&w->handles[1 + i];
		w->handle_refs[1 + i] = 1;
	}
	w->handle_refs[0] = 1;
	w->next_handle = SS_FIRST_HANDLE;

	struct obs_scene *scene = &w->scenes[0];
	struct obs_scene *group_scene = &w->scenes[1];
	struct obs_scene *nested_scene = &w->scenes[2];
	scene->id_counter = s->id_counter;
	scene->custom_size = s->custom_size;
	scene->cx = (long)s->cx;
	scene->cy = (long)s->cy;
	group_scene->is_group = true;
	group_scene->custom_size = true;
	group_scene->cx = 77;
	group_scene->cy = 55;
	group_scene->id_counter = 3;
	nested_scene->is_group = true;
	nested_scene->custom_size = true;

	struct obs_scene_item *list[SS_ITEMS];
	unsigned count = s->count > SS_GROUP ? SS_GROUP : s->count;
	unsigned n = 0;
	for (unsigned i = 0; i < count; i++) {
		if (s->group_at == (int32_t)i)
			list[n++] = &w->items[SS_GROUP];
		list[n++] = &w->items[i];
	}
	if (s->group_at >= (int32_t)count)
		list[n++] = &w->items[SS_GROUP];
	link_list(scene, list, n);

	w->items[SS_GROUP].is_group = true;
	w->sources[SS_GROUP].context.data = group_scene;
	unsigned children = s->children > 2 ? 2 : s->children;
	for (unsigned i = 0; i < children; i++)
		list[i] = &w->items[4 + i];
	link_list(group_scene, list, children);

	if (s->nested) {
		w->items[SS_NESTED].is_group = true;
		w->sources[SS_NESTED].context.data = nested_scene;
		list[0] = &w->items[6];
		link_list(nested_scene, list, 1);
	}
}

static void run(struct ss_log *log, scene_fn scene_entry, item_fn item_entry, const struct ss_script *s)
{
	/* Large, so on the heap; each run has its own (tests run in parallel). */
	struct ss_world *w = calloc(1, sizeof(*w));
	if (!w)
		abort();
	struct ss_run state = {.log = log, .script = s, .world = w};
	current_run = &state;
	build(w, s);

	obs_data_t *settings = (obs_data_t *)(void *)&w->handles[0];
	obs_data_array_t *array = NULL;
	if (s->entry == 1 || s->entry == 2) {
		w->array_refs[0] = 1;
		w->next_array = 1;
		array = (obs_data_array_t *)(void *)&w->arrays[0];
	}
	unsigned target = s->target < SS_ITEMS ? s->target : 0;

	switch (s->entry) {
	case 0:
		scene_entry(&w->scenes[0], settings);
		break;
	case 1:
		item_entry(array, &w->items[target], NULL);
		break;
	case 2:
		item_entry(array, &w->items[target], &w->items[SS_GROUP]);
		break;
	default:
		scene_entry(&w->scenes[1], settings);
		break;
	}

	for (unsigned i = 0; i < w->next_handle; i++)
		record(OP_REFS, &w->handles[i], (uint64_t)(int64_t)w->handle_refs[i], 0);
	for (unsigned i = 0; i < w->next_array; i++)
		record(OP_ARRAY_REFS, &w->arrays[i], (uint64_t)(int64_t)w->array_refs[i], 0);

	current_run = NULL;
	free(w);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct ss_log *x, const struct ss_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < SS_LOG_MAX ? x->count : SS_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct ss_entry *a = &x->entries[i];
		const struct ss_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->c != b->c)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(scene_fn scene_expected, item_fn item_expected, scene_fn scene_actual, item_fn item_actual,
			const struct ss_script *s)
{
	struct ss_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], scene_expected, item_expected, s);
	run(&logs[1], scene_actual, item_actual, s);
	unsigned result = 0;
	if (logs[0].count > SS_LOG_MAX || logs[1].count > SS_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

/* The original against the Rust exports. */
unsigned oracle_scene_save_probe(scene_fn scene_actual, item_fn item_actual, const struct ss_script *script)
{
	return compare(oracle_scene_save, oracle_scene_save_item, scene_actual, item_actual, script);
}

unsigned oracle_scene_save_mutants(void)
{
	return SS_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_scene_save_mutant_probe(unsigned index, const struct ss_script *script)
{
	if (index >= SS_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_scene_save, oracle_scene_save_item, mutant_scene, mutant_item, script);
	current_shape = NULL;
	return result;
}
