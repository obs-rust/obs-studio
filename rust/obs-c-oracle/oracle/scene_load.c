/* Tier 3: the unchanged scene_load() and scene_load_item() of
 * libobs/obs-scene-load.c.h (#7148) as oracle_scene_load() and
 * oracle_scene_load_item(), against the Rust exports obs_scene_load() and
 * obs_scene_load_item(). Both run on the same real-layout scene, sources and
 * items and through the same recording stand-ins for every obs_data_* call,
 * the source lookups and release, obs_source_get_name(), the "item_add"
 * signal, blog(), astrcmpi(), remove_all_items(), scene_store_size(),
 * obs_scene_add_internal(), the coordinate conversions, the visibility, lock
 * and crop setters, obs_sceneitem_transition_load() and
 * update_item_transform(); the export goes through the production adapter
 * (libobs/obs-scene-load-fields.c.h, compiled here), the original reaches
 * the static helpers through the same adapter, as in the C reference. The
 * names, the coordinate keys and the bounds type check are the Rust exports
 * for both. Each call is logged in order with its object, a hash of its key
 * and its value (strings hashed, floats as bits); after the call every
 * item's and the scene's fields and every data object's, array's and
 * source's reference count are logged. The obs_data_* calls stay stand-ins:
 * MSVC may pull this member into a harness that does not link Rust
 * obs-data. Planted mutants of the original run through the same probe. One
 * intentional difference (#7740): the exports get a reference with each new
 * item, whose release is counted, not logged. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <ctype.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define SL_TLS __declspec(thread)
#else
#define SL_TLS _Thread_local
#endif

enum sl_op {
	OP_GET_STRING = 1,
	OP_GET_BOOL,
	OP_GET_INT,
	OP_GET_DOUBLE,
	OP_GET_VEC2,
	OP_GET_OBJ,
	OP_GET_ARRAY,
	OP_HAS_USER,
	OP_SET_DEFAULT_INT,
	OP_CREATE,
	OP_RELEASE,
	OP_ARRAY_COUNT,
	OP_ARRAY_ITEM,
	OP_ARRAY_RELEASE,
	OP_COMPARE,
	OP_REMOVE_ALL,
	OP_STORE_SIZE,
	OP_SOURCE_NAME,
	OP_SIGNAL,
	OP_BY_UUID,
	OP_BY_NAME,
	OP_SOURCE_RELEASE,
	OP_LOG,
	OP_ADD,
	OP_POS_FROM_ABS,
	OP_SIZE_FROM_ABS,
	OP_VISIBILITY,
	OP_LOCKED,
	OP_CROP,
	OP_TRANSITION,
	OP_UPDATE,
	OP_SCENE_LOCK,
	OP_SCENE_UNLOCK,
	OP_ITEM_A,
	OP_ITEM_B,
	OP_ITEM_C,
	OP_SCENE,
	OP_REFS,
	OP_ARRAY_REFS,
	OP_SOURCE_REFS,
};

#define SL_LOG_MAX 1024
#define SL_ENTRIES 4
#define SL_SOURCES 4
#define SL_GROUP 2
#define SL_HANDLES 32
#define SL_KEYS 32
#define SL_ARRAYS 2
#define SL_NAMES 18

/* The keys an entry holds, one bit each. */
enum sl_key {
	K_NAME,
	K_UUID,
	K_BACKUP,
	K_VISIBLE,
	K_LOCKED,
	K_ROT,
	K_ALIGN,
	K_POS,
	K_SCALE,
	K_POS_REL,
	K_SCALE_REL,
	K_SCALE_REF,
	K_BOUNDS,
	K_BOUNDS_REL,
	K_BOUNDS_TYPE,
	K_BOUNDS_ALIGN,
	K_BOUNDS_CROP,
	K_CROP,
	K_ID,
	K_SCALE_FILTER,
	K_BLEND_METHOD,
	K_BLEND_TYPE,
	K_PRIVATE,
	K_SHOW,
	K_HIDE,
};

struct sl_entry_script {
	uint32_t present;
	/* The source "name" names; SL_SOURCES is a name nobody has. */
	uint32_t source;
	/* 0: the uuid of `uuid_source`; 1: too short; 2: the full length,
	 * nobody's. */
	uint32_t uuid;
	uint32_t uuid_source;
	bool backup;
	bool visible;
	bool locked;
	bool bounds_crop;
	int64_t align;
	int64_t bounds_type;
	int64_t bounds_align;
	int64_t crop[4];
	int64_t id;
	double rot;
	float pos[2];
	float scale[2];
	float bounds[2];
	float pos_rel[2];
	float scale_rel[2];
	float scale_ref[2];
	float bounds_rel[2];
	uint32_t scale_filter;
	uint32_t blend_method;
	uint32_t blend_type;
};

/* The call as the Rust test passes it. */
struct sl_script {
	/* 0: scene_load(); 1: scene_load_item() of the first entry. */
	uint32_t entry;
	uint32_t count;
	bool has_items;
	bool custom_size;
	bool has_id_counter;
	bool private_absolute;
	bool scene_absolute;
	int64_t cx;
	int64_t cy;
	int64_t id_counter;
	int64_t start_counter;
	/* Sources obs_scene_add_internal() refuses, one bit each. */
	uint32_t refuse;
	struct sl_entry_script entries[SL_ENTRIES];
};

struct sl_entry {
	unsigned op;
	unsigned a;
	uint64_t b;
	uint64_t c;
};

struct sl_log {
	unsigned count;
	struct sl_entry entries[SL_LOG_MAX];
	/* Items the add gave, and releases of them; only the exports release. */
	unsigned added;
	unsigned released;
};

enum sl_type { T_NONE, T_STRING, T_BOOL, T_INT, T_DOUBLE, T_VEC2, T_OBJ, T_ARRAY };

struct sl_value {
	const char *key;
	enum sl_type type;
	bool is_default;
	const char *s;
	int64_t i;
	double d;
	struct vec2 v;
	unsigned handle;
};

struct sl_handle {
	unsigned count;
	struct sl_value values[SL_KEYS];
};

struct sl_world {
	struct obs_core core;
	struct obs_scene scene;
	struct obs_source scene_source;
	struct obs_source sources[SL_SOURCES];
	struct obs_scene_item items[SL_ENTRIES];
	unsigned next_item;
	int source_refs[SL_SOURCES];
	struct sl_handle data[SL_HANDLES];
	int handle_refs[SL_HANDLES];
	char handles[SL_HANDLES];
	unsigned next_handle;
	unsigned array_items[SL_ARRAYS][SL_ENTRIES];
	unsigned array_count[SL_ARRAYS];
	int array_refs[SL_ARRAYS];
	char arrays[SL_ARRAYS];
	unsigned next_array;
	void *signal_scene;
	void *signal_item;
};

struct sl_run {
	struct sl_log *log;
	const struct sl_script *script;
	struct sl_world *world;
};

static SL_TLS struct sl_run *current_run;
static SL_TLS struct obs_core *sld_obs;

static const char *const source_names[SL_SOURCES + 1] = {"box-0", "box-1", "group-2", "box-3", "nobody"};
static const char *const source_uuids[SL_SOURCES] = {
	"0b5d6e1c-1f6a-4a7e-9c55-6d3c2a1b0f00",
	"0b5d6e1c-1f6a-4a7e-9c55-6d3c2a1b0f01",
	"0b5d6e1c-1f6a-4a7e-9c55-6d3c2a1b0f02",
	"0b5d6e1c-1f6a-4a7e-9c55-6d3c2a1b0f03",
};
static const char *const other_uuids[2] = {"0b5d6e1c", "00000000-0000-4000-8000-000000000000"};
static const char *const names[SL_NAMES] = {
	"",         "point",    "bilinear", "bicubic",  "lanczos", "area",   "POINT",  "srgb_off", "SRGB_Off",
	"additive", "subtract", "screen",   "multiply", "lighten", "darken", "Darken", "normal",   "bogus",
};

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

static uint64_t dbits(double d)
{
	uint64_t u;
	memcpy(&u, &d, sizeof(u));
	return u;
}

static unsigned which(const void *ptr)
{
	struct sl_world *w = current_run->world;
	if (!ptr)
		return 0;
	if (ptr == &w->scene)
		return 1;
	if (ptr == &w->scene_source)
		return 2;
	for (unsigned i = 0; i < SL_ENTRIES; i++) {
		if (ptr == &w->items[i])
			return 10 + i;
	}
	for (unsigned i = 0; i < SL_SOURCES; i++) {
		if (ptr == &w->sources[i])
			return 60 + i;
	}
	for (unsigned i = 0; i < SL_HANDLES; i++) {
		if (ptr == &w->handles[i])
			return 100 + i;
	}
	for (unsigned i = 0; i < SL_ARRAYS; i++) {
		if (ptr == &w->arrays[i])
			return 200 + i;
	}
	return 999;
}

static void record(unsigned op, const void *obj, uint64_t b, uint64_t c)
{
	struct sl_log *log = current_run->log;
	if (log->count < SL_LOG_MAX) {
		struct sl_entry *e = &log->entries[log->count];
		memset(e, 0, sizeof(*e));
		e->op = op;
		e->a = which(obj);
		e->b = b;
		e->c = c;
	}
	log->count++;
}

static unsigned handle_index(const void *data)
{
	struct sl_world *w = current_run->world;
	for (unsigned i = 0; i < SL_HANDLES; i++) {
		if (data == &w->handles[i])
			return i;
	}
	abort();
}

static unsigned array_index(const void *array)
{
	struct sl_world *w = current_run->world;
	for (unsigned i = 0; i < SL_ARRAYS; i++) {
		if (array == &w->arrays[i])
			return i;
	}
	abort();
}

static unsigned new_handle_index(void)
{
	struct sl_world *w = current_run->world;
	if (w->next_handle >= SL_HANDLES)
		abort();
	unsigned i = w->next_handle++;
	w->handle_refs[i] = 1;
	return i;
}

static obs_data_t *handle_ptr(unsigned i)
{
	return (obs_data_t *)(void *)&current_run->world->handles[i];
}

static struct sl_value *find(obs_data_t *data, const char *key, bool user_only)
{
	struct sl_handle *h = &current_run->world->data[handle_index(data)];
	struct sl_value *found = NULL;
	for (unsigned i = 0; i < h->count; i++) {
		struct sl_value *v = &h->values[i];
		if (strcmp(v->key, key) != 0)
			continue;
		if (!v->is_default)
			return v;
		if (!user_only)
			found = v;
	}
	return found;
}

static struct sl_value *put(unsigned handle, const char *key, enum sl_type type)
{
	struct sl_handle *h = &current_run->world->data[handle];
	if (h->count >= SL_KEYS)
		abort();
	struct sl_value *v = &h->values[h->count++];
	memset(v, 0, sizeof(*v));
	v->key = key;
	v->type = type;
	return v;
}

/* The obs_data_* stand-ins: a missing key reads as 0, "" or NULL, and a
 * missing vec2 leaves the destination alone, as obs_data does. */
static const char *rec_get_string(obs_data_t *data, const char *name)
{
	struct sl_value *v = find(data, name, false);
	const char *s = v && v->type == T_STRING ? v->s : "";
	record(OP_GET_STRING, data, hash(name), hash(s));
	return s;
}

static bool rec_get_bool(obs_data_t *data, const char *name)
{
	struct sl_value *v = find(data, name, false);
	bool b = v && v->type == T_BOOL && v->i;
	record(OP_GET_BOOL, data, hash(name), b);
	return b;
}

/* Keys the original reads as arguments of one call ("cx" and "cy") or one
 * initializer (the crop): C leaves their order unspecified (GCC reads "cy"
 * first, MSVC may differ), and the reads have no side effects, so they are
 * not logged; the values they give are, in OP_STORE_SIZE and OP_CROP. */
static bool unsequenced(const char *name)
{
	static const char *const keys[] = {"cx", "cy", "crop_left", "crop_top", "crop_right", "crop_bottom"};
	for (size_t i = 0; i < sizeof(keys) / sizeof(keys[0]); i++) {
		if (strcmp(name, keys[i]) == 0)
			return true;
	}
	return false;
}

static long long rec_get_int(obs_data_t *data, const char *name)
{
	struct sl_value *v = find(data, name, false);
	long long i = v && v->type == T_INT ? v->i : 0;
	if (!unsequenced(name))
		record(OP_GET_INT, data, hash(name), (uint64_t)i);
	return i;
}

static double rec_get_double(obs_data_t *data, const char *name)
{
	struct sl_value *v = find(data, name, false);
	double d = v && v->type == T_DOUBLE ? v->d : 0.0;
	record(OP_GET_DOUBLE, data, hash(name), dbits(d));
	return d;
}

static void rec_get_vec2(obs_data_t *data, const char *name, struct vec2 *val)
{
	struct sl_value *v = find(data, name, false);
	if (v && v->type == T_VEC2) {
		record(OP_GET_VEC2, data, hash(name), bits2(&v->v));
		*val = v->v;
	} else {
		record(OP_GET_VEC2, data, hash(name), 1);
	}
}

static obs_data_t *rec_get_obj(obs_data_t *data, const char *name)
{
	struct sl_value *v = find(data, name, false);
	obs_data_t *obj = NULL;
	if (v && v->type == T_OBJ) {
		obj = handle_ptr(v->handle);
		current_run->world->handle_refs[v->handle]++;
	}
	record(OP_GET_OBJ, data, hash(name), which(obj));
	return obj;
}

static obs_data_array_t *rec_get_array(obs_data_t *data, const char *name)
{
	struct sl_value *v = find(data, name, false);
	obs_data_array_t *array = NULL;
	if (v && v->type == T_ARRAY) {
		array = (obs_data_array_t *)(void *)&current_run->world->arrays[v->handle];
		current_run->world->array_refs[v->handle]++;
	}
	record(OP_GET_ARRAY, data, hash(name), which(array));
	return array;
}

static bool rec_has_user_value(obs_data_t *data, const char *name)
{
	bool has = find(data, name, true) != NULL;
	record(OP_HAS_USER, data, hash(name), has);
	return has;
}

static void rec_set_default_int(obs_data_t *data, const char *name, long long val)
{
	record(OP_SET_DEFAULT_INT, data, hash(name), (uint64_t)val);
	struct sl_value *v = put(handle_index(data), name, T_INT);
	v->is_default = true;
	v->i = val;
}

static obs_data_t *rec_data_create(void)
{
	obs_data_t *data = handle_ptr(new_handle_index());
	record(OP_CREATE, data, 0, 0);
	return data;
}

static void rec_data_release(obs_data_t *data)
{
	record(OP_RELEASE, data, 0, 0);
	if (data)
		current_run->world->handle_refs[handle_index(data)]--;
}

static size_t rec_array_count(obs_data_array_t *array)
{
	size_t count = current_run->world->array_count[array_index(array)];
	record(OP_ARRAY_COUNT, array, count, 0);
	return count;
}

static obs_data_t *rec_array_item(obs_data_array_t *array, size_t idx)
{
	struct sl_world *w = current_run->world;
	unsigned a = array_index(array);
	obs_data_t *data = NULL;
	if (idx < w->array_count[a]) {
		unsigned h = w->array_items[a][idx];
		w->handle_refs[h]++;
		data = handle_ptr(h);
	}
	record(OP_ARRAY_ITEM, array, idx, which(data));
	return data;
}

static void rec_array_release(obs_data_array_t *array)
{
	record(OP_ARRAY_RELEASE, array, 0, 0);
	if (array)
		current_run->world->array_refs[array_index(array)]--;
}

static int rec_astrcmpi(const char *a, const char *b)
{
	record(OP_COMPARE, NULL, hash(a), hash(b));
	for (;; a++, b++) {
		int ca = tolower((unsigned char)*a);
		int cb = tolower((unsigned char)*b);
		if (ca != cb || !ca)
			return ca - cb;
	}
}

static const char *rec_source_get_name(const obs_source_t *source)
{
	record(OP_SOURCE_NAME, source, 0, 0);
	return source == &current_run->world->scene_source ? "the scene" : NULL;
}

static void rec_cd_init(struct calldata *data, uint8_t *stack, size_t size)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(stack);
	UNUSED_PARAMETER(size);
	current_run->world->signal_scene = NULL;
	current_run->world->signal_item = NULL;
}

static void rec_cd_set_ptr(struct calldata *data, const char *name, void *ptr)
{
	UNUSED_PARAMETER(data);
	if (strcmp(name, "scene") == 0)
		current_run->world->signal_scene = ptr;
	else if (strcmp(name, "item") == 0)
		current_run->world->signal_item = ptr;
	else
		abort();
}

static void rec_signal(signal_handler_t *handler, const char *signal, calldata_t *params)
{
	UNUSED_PARAMETER(params);
	struct sl_world *w = current_run->world;
	record(OP_SIGNAL, handler, hash(signal), ((uint64_t)which(w->signal_scene) << 32) | which(w->signal_item));
}

static unsigned source_index(const obs_source_t *source)
{
	return which(source) - 60;
}

static obs_source_t *rec_by_uuid(const char *uuid)
{
	struct sl_world *w = current_run->world;
	obs_source_t *found = NULL;
	for (unsigned i = 0; i < SL_SOURCES && uuid; i++) {
		if (strcmp(source_uuids[i], uuid) == 0) {
			found = &w->sources[i];
			w->source_refs[i]++;
			break;
		}
	}
	record(OP_BY_UUID, NULL, hash(uuid), which(found));
	return found;
}

static obs_source_t *rec_by_name(const char *name)
{
	struct sl_world *w = current_run->world;
	obs_source_t *found = NULL;
	for (unsigned i = 0; i < SL_SOURCES && name; i++) {
		if (strcmp(source_names[i], name) == 0) {
			found = &w->sources[i];
			w->source_refs[i]++;
			break;
		}
	}
	record(OP_BY_NAME, NULL, hash(name), which(found));
	return found;
}

static void rec_source_release(obs_source_t *source)
{
	record(OP_SOURCE_RELEASE, source, 0, 0);
	if (source)
		current_run->world->source_refs[source_index(source)]--;
}

#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
static void rec_blog(int level, const char *format, ...)
{
	char text[256];
	va_list args;
	va_start(args, format);
	vsnprintf(text, sizeof(text), format, args);
	va_end(args);
	record(OP_LOG, NULL, (uint64_t)level, hash(text));
}

static void rec_remove_all_items(struct obs_scene *scene)
{
	record(OP_REMOVE_ALL, scene, 0, 0);
	scene->first_item = NULL;
}

static inline void rec_store_size(struct obs_scene *scene, uint32_t cx, uint32_t cy)
{
	record(OP_STORE_SIZE, scene, cx, cy);
	scene->cx = (long)cx;
	scene->cy = (long)cy;
}

static obs_sceneitem_t *rec_add_internal(obs_scene_t *scene, obs_source_t *source, obs_sceneitem_t *insert_after,
					 int64_t id)
{
	struct sl_world *w = current_run->world;
	obs_sceneitem_t *item = NULL;
	unsigned s = source_index(source);
	if (!((current_run->script->refuse >> s) & 1) && w->next_item < SL_ENTRIES) {
		item = &w->items[w->next_item++];
		memset(item, 0, sizeof(*item));
		item->source = source;
		item->parent = scene;
		item->id = id ? id : ++scene->id_counter;
		item->absolute_coordinates = scene->absolute_coordinates;
		item->scale.x = 1.0f;
		item->scale.y = 1.0f;
		item->scale_ref.x = (float)scene->cx;
		item->scale_ref.y = (float)scene->cy;
		item->align = OBS_ALIGN_TOP | OBS_ALIGN_LEFT;
		item->private_settings = handle_ptr(new_handle_index());
	}
	record(OP_ADD, scene, ((uint64_t)which(source) << 32) | which(insert_after), (uint64_t)id);
	if (item)
		current_run->log->added++;
	return item;
}

static void rec_item_release(obs_sceneitem_t *item)
{
	struct sl_world *w = current_run->world;
	/* The item added last: each is released before the next add. */
	if (!w->next_item || item != &w->items[w->next_item - 1])
		abort();
	current_run->log->released++;
}

static inline void rec_pos_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	record(OP_POS_FROM_ABS, item, bits2(v), (uint64_t)(dst == &item->pos));
	float cx = (float)item->parent->cx;
	float cy = (float)item->parent->cy;
	struct vec2 r = {.x = (2 * v->x - cx) / cy, .y = 2 * v->y / cy - 1.0f};
	*dst = r;
}

static inline void rec_size_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	record(OP_SIZE_FROM_ABS, item, bits2(v), (uint64_t)(dst == &item->bounds));
	float cy = (float)item->parent->cy;
	struct vec2 r = {.x = 2 * v->x / cy, .y = 2 * v->y / cy};
	*dst = r;
}

static void rec_set_visibility(struct obs_scene_item *item, bool vis)
{
	record(OP_VISIBILITY, item, vis, 0);
}

static void rec_set_locked(obs_sceneitem_t *item, bool lock)
{
	record(OP_LOCKED, item, lock, 0);
}

static void rec_set_crop(obs_sceneitem_t *item, const struct obs_sceneitem_crop *crop)
{
	record(OP_CROP, item, ((uint64_t)(uint32_t)crop->left << 32) | (uint32_t)crop->top,
	       ((uint64_t)(uint32_t)crop->right << 32) | (uint32_t)crop->bottom);
}

static void rec_transition_load(struct obs_scene_item *item, obs_data_t *data, bool show)
{
	record(OP_TRANSITION, item, which(data), show);
}

static void rec_update_transform(struct obs_scene_item *item, bool update_tex)
{
	record(OP_UPDATE, item, update_tex, 0);
}

/* The scene's full lock, with the id counter as it stands. */
static void rec_full_lock(obs_scene_t *scene)
{
	record(OP_SCENE_LOCK, scene, (uint64_t)scene->id_counter, 0);
}

static void rec_full_unlock(obs_scene_t *scene)
{
	record(OP_SCENE_UNLOCK, scene, (uint64_t)scene->id_counter, 0);
}

extern const struct obs_source_info sld_group_info;
const struct obs_source_info sld_group_info = {.id = "group"};
static const struct obs_source_info sld_box_info = {.id = "scene_load_box"};

/* For the adapter and the original alike. */
#define obs sld_obs
#define group_info sld_group_info
#define obs_data_get_string rec_get_string
#define obs_data_get_bool rec_get_bool
#define obs_data_get_int rec_get_int
#define obs_data_get_double rec_get_double
#define obs_data_get_vec2 rec_get_vec2
#define obs_data_get_obj rec_get_obj
#define obs_data_get_array rec_get_array
#define obs_data_has_user_value rec_has_user_value
#define obs_data_set_default_int rec_set_default_int
#define obs_data_create rec_data_create
#define obs_data_release rec_data_release
#define obs_data_array_count rec_array_count
#define obs_data_array_item rec_array_item
#define obs_data_array_release rec_array_release
#define astrcmpi rec_astrcmpi
#define obs_source_get_name rec_source_get_name
#define calldata_init_fixed rec_cd_init
#define calldata_set_ptr rec_cd_set_ptr
#define signal_handler_signal rec_signal
#define obs_get_source_by_uuid rec_by_uuid
#define obs_get_source_by_name rec_by_name
#define obs_source_release rec_source_release
#define blog rec_blog
#define obs_sceneitem_set_visibility rec_set_visibility
#define obs_sceneitem_set_locked rec_set_locked
#define obs_sceneitem_set_crop rec_set_crop
#define obs_sceneitem_transition_load rec_transition_load
#define update_item_transform rec_update_transform

/* The adapter, over the stand-ins for the statics it hands over; its own
 * static wrappers are renamed so the original's keep their names. */
#define full_lock rec_full_lock
#define full_unlock rec_full_unlock
#define remove_all_items rec_remove_all_items
#define scene_store_size rec_store_size
#define pos_from_absolute rec_pos_from_absolute
#define size_from_absolute rec_size_from_absolute
#define obs_scene_add_internal rec_add_internal
#define obs_sceneitem_release rec_item_release
#define scene_load fields_scene_load
#define scene_load_item fields_scene_load_item
#include "libobs/obs-scene-load-fields.c.h"
#undef scene_load_item
#undef scene_load
#undef obs_sceneitem_release
#undef obs_scene_add_internal
#undef size_from_absolute
#undef pos_from_absolute
#undef scene_store_size
#undef remove_all_items
#undef full_unlock
#undef full_lock

/* The original, which reaches the static helpers through the adapter, as in
 * the C reference (its bounds conversion through the bounds setters'
 * adapter, here the same stand-in). */
#define obs_sceneitem_bounds_size_from_absolute sld_bounds_size_from_absolute
void sld_bounds_size_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void sld_bounds_size_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	rec_size_from_absolute(dst, v, item);
}
#define obs_scene_atomic_full_lock rec_full_lock
#define obs_scene_atomic_full_unlock rec_full_unlock
#include "libobs/obs-scene-load.c.h"

void oracle_scene_load(void *data, obs_data_t *settings);
void oracle_scene_load_item(struct obs_scene *scene, obs_data_t *item_data);

void oracle_scene_load(void *data, obs_data_t *settings)
{
	scene_load(data, settings);
}

void oracle_scene_load_item(struct obs_scene *scene, obs_data_t *item_data)
{
	scene_load_item(scene, item_data);
}

typedef void (*scene_fn)(void *data, obs_data_t *settings);
typedef void (*item_fn)(struct obs_scene *scene, obs_data_t *item_data);

/* Planted mutants of the original, each one change. */
enum mutant {
	M_NO_BACKUP_SKIP,
	M_ANY_UUID_LENGTH,
	M_NO_NAME_FALLBACK,
	M_NO_RELEASE_ON_REFUSE,
	M_NO_SIGNAL,
	M_NO_ALIGN_DEFAULT,
	M_NO_SCALE_REF,
	M_NO_POS_FROM_ABS,
	M_NO_PRIVATE_RELEASE,
	M_UNCLAMPED_CROP,
	M_NO_SHOW_RELEASE,
	M_ID_COUNTER_ALWAYS,
	M_ID_COUNTER_UNLOCKED,
	M_NO_CUSTOM_SIZE,
	M_NO_BOUNDS_FROM_ABS,
	M_NO_IS_GROUP,
	M_NO_UPDATE,
	M_COUNT,
};

static SL_TLS int current_mutant = -1;

#define MUT(m) (current_mutant == (m))
#define remove_all_items obs_scene_load_remove_all_items
#define scene_store_size obs_scene_load_store_size
#define pos_from_absolute obs_scene_load_pos_from_absolute
#define size_from_absolute sld_bounds_size_from_absolute
#define obs_scene_add_internal obs_scene_load_add_internal
#define valid_bounds_type obs_scene_bounds_valid_type

static void mutant_item(struct obs_scene *scene, obs_data_t *item_data)
{
	const char *name = obs_data_get_string(item_data, "name");
	const char *src_uuid = obs_data_get_string(item_data, "source_uuid");
	obs_source_t *source = NULL;
	struct obs_scene_item *item;
	struct calldata params;
	uint8_t stack[128];
	bool visible;
	bool lock;

	if (obs_data_get_bool(item_data, "group_item_backup") && !MUT(M_NO_BACKUP_SKIP))
		return;

	if (src_uuid && (strlen(src_uuid) == UUID_STR_LENGTH || MUT(M_ANY_UUID_LENGTH)))
		source = obs_get_source_by_uuid(src_uuid);

	if (!source && !(MUT(M_NO_NAME_FALLBACK) && src_uuid && strlen(src_uuid) == UUID_STR_LENGTH))
		source = obs_get_source_by_name(name);

	if (!source) {
		blog(LOG_WARNING, "[scene_load_item] Source %s not found!", name);
		return;
	}

	item = obs_scene_add_internal(scene, source, NULL, obs_data_get_int(item_data, "id"));
	if (!item) {
		blog(LOG_WARNING, "[scene_load_item] Could not add source '%s' to scene '%s'!", name,
		     obs_source_get_name(scene->source));
		if (!MUT(M_NO_RELEASE_ON_REFUSE))
			obs_source_release(source);
		return;
	}

	calldata_init_fixed(&params, stack, sizeof(stack));
	calldata_set_ptr(&params, "scene", scene);
	calldata_set_ptr(&params, "item", item);
	if (!MUT(M_NO_SIGNAL))
		signal_handler_signal(scene->source->context.signals, "item_add", &params);

	if (!MUT(M_NO_IS_GROUP))
		item->is_group = strcmp(source->info.id, group_info.id) == 0;

	if (!MUT(M_NO_ALIGN_DEFAULT))
		obs_data_set_default_int(item_data, "align", OBS_ALIGN_TOP | OBS_ALIGN_LEFT);

	item->rot = (float)obs_data_get_double(item_data, "rot");
	item->align = (uint32_t)obs_data_get_int(item_data, "align");
	visible = obs_data_get_bool(item_data, "visible");
	lock = obs_data_get_bool(item_data, "locked");

	bool has_pos_rel = obs_data_has_user_value(item_data, "pos_rel");
	bool has_scale_rel = obs_data_has_user_value(item_data, "scale_rel");
	bool has_scale_ref = obs_data_has_user_value(item_data, "scale_ref");
	enum obs_scene_item_keys keys =
		obs_scene_item_transform_keys(item->absolute_coordinates, has_pos_rel, has_scale_rel, has_scale_ref);

	if (keys == OBS_SCENE_ITEM_KEYS_RELATIVE) {
		obs_data_get_vec2(item_data, "pos_rel", &item->pos);
		obs_data_get_vec2(item_data, "scale_rel", &item->scale);
		if (!MUT(M_NO_SCALE_REF))
			obs_data_get_vec2(item_data, "scale_ref", &item->scale_ref);
	} else {
		obs_data_get_vec2(item_data, "pos", &item->pos);
		if (keys == OBS_SCENE_ITEM_KEYS_FROM_ABSOLUTE && !MUT(M_NO_POS_FROM_ABS))
			pos_from_absolute(&item->pos, &item->pos, item);
		obs_data_get_vec2(item_data, "scale", &item->scale);
	}

	if (!MUT(M_NO_PRIVATE_RELEASE))
		obs_data_release(item->private_settings);
	item->private_settings = obs_data_get_obj(item_data, "private_settings");
	if (!item->private_settings)
		item->private_settings = obs_data_create();

	obs_sceneitem_set_visibility(item, visible);
	obs_sceneitem_set_locked(item, lock);

	item->bounds_type = valid_bounds_type(obs_data_get_int(item_data, "bounds_type"));
	item->bounds_align = (uint32_t)obs_data_get_int(item_data, "bounds_align");
	item->crop_to_bounds = obs_data_get_bool(item_data, "bounds_crop");
	obs_data_get_vec2(item_data, "bounds", &item->bounds);

	bool has_bounds_rel = obs_data_has_user_value(item_data, "bounds_rel");
	keys = obs_scene_item_bounds_keys(item->absolute_coordinates, has_bounds_rel);

	if (keys == OBS_SCENE_ITEM_KEYS_RELATIVE) {
		obs_data_get_vec2(item_data, "bounds_rel", &item->bounds);
	} else {
		obs_data_get_vec2(item_data, "bounds", &item->bounds);
		if (keys == OBS_SCENE_ITEM_KEYS_FROM_ABSOLUTE && !MUT(M_NO_BOUNDS_FROM_ABS))
			size_from_absolute(&item->bounds, &item->bounds, item);
	}

	int64_t c[4] = {
		obs_data_get_int(item_data, "crop_left"),
		obs_data_get_int(item_data, "crop_top"),
		obs_data_get_int(item_data, "crop_right"),
		obs_data_get_int(item_data, "crop_bottom"),
	};
	struct obs_sceneitem_crop crop;
	if (MUT(M_UNCLAMPED_CROP)) {
		crop.left = (int)c[0];
		crop.top = (int)c[1];
		crop.right = (int)c[2];
		crop.bottom = (int)c[3];
	} else {
		crop.left = obs_scene_crop_from_int64(c[0]);
		crop.top = obs_scene_crop_from_int64(c[1]);
		crop.right = obs_scene_crop_from_int64(c[2]);
		crop.bottom = obs_scene_crop_from_int64(c[3]);
	}
	obs_sceneitem_set_crop(item, &crop);

	const char *scale_filter_str = obs_data_get_string(item_data, "scale_filter");
	item->scale_filter = (enum obs_scale_type)obs_scene_item_scale_filter_from_name(scale_filter_str, astrcmpi);
	const char *blend_method_str = obs_data_get_string(item_data, "blend_method");
	item->blend_method =
		(enum obs_blending_method)obs_scene_item_blend_method_from_name(blend_method_str, astrcmpi);
	const char *blend_str = obs_data_get_string(item_data, "blend_type");
	item->blend_type = (enum obs_blending_type)obs_scene_item_blend_type_from_name(blend_str, astrcmpi);

	obs_data_t *show_data = obs_data_get_obj(item_data, "show_transition");
	if (show_data) {
		obs_sceneitem_transition_load(item, show_data, true);
		if (!MUT(M_NO_SHOW_RELEASE))
			obs_data_release(show_data);
	}

	obs_data_t *hide_data = obs_data_get_obj(item_data, "hide_transition");
	if (hide_data) {
		obs_sceneitem_transition_load(item, hide_data, false);
		obs_data_release(hide_data);
	}

	obs_source_release(source);

	if (!MUT(M_NO_UPDATE))
		update_item_transform(item, false);
}

static void mutant_scene(void *data, obs_data_t *settings)
{
	struct obs_scene *scene = data;
	obs_data_array_t *items = obs_data_get_array(settings, "items");

	remove_all_items(scene);

	if (obs_data_get_bool(settings, "custom_size")) {
		scene_store_size(scene, (uint32_t)obs_data_get_int(settings, "cx"),
				 (uint32_t)obs_data_get_int(settings, "cy"));
		if (!MUT(M_NO_CUSTOM_SIZE))
			os_atomic_store_bool(&scene->custom_size, true);
	}

	if (obs_data_has_user_value(settings, "id_counter") || MUT(M_ID_COUNTER_ALWAYS)) {
		int64_t id_counter = obs_data_get_int(settings, "id_counter");
		if (MUT(M_ID_COUNTER_UNLOCKED))
			scene->id_counter = id_counter;
		rec_full_lock(scene);
		scene->id_counter = id_counter;
		rec_full_unlock(scene);
	}

	scene->absolute_coordinates = obs_data_get_bool(obs->data.private_data, "AbsoluteCoordinates");

	if (!items)
		return;

	size_t count = obs_data_array_count(items);
	for (size_t i = 0; i < count; i++) {
		obs_data_t *item_data = obs_data_array_item(items, i);
		mutant_item(scene, item_data);
		obs_data_release(item_data);
	}

	obs_data_array_release(items);
}

#undef valid_bounds_type
#undef obs_scene_add_internal
#undef size_from_absolute
#undef pos_from_absolute
#undef scene_store_size
#undef remove_all_items
#undef MUT

unsigned oracle_scene_load_probe(scene_fn scene_actual, item_fn item_actual, const struct sl_script *script);
unsigned oracle_scene_load_mutants(void);
unsigned oracle_scene_load_mutant_probe(unsigned index, const struct sl_script *script);

static void put_vec2(unsigned h, const char *key, const float xy[2])
{
	struct sl_value *v = put(h, key, T_VEC2);
	v->v.x = xy[0];
	v->v.y = xy[1];
}

static void put_int(unsigned h, const char *key, int64_t i)
{
	put(h, key, T_INT)->i = i;
}

static void put_bool(unsigned h, const char *key, bool b)
{
	put(h, key, T_BOOL)->i = b;
}

static void put_string(unsigned h, const char *key, const char *s)
{
	put(h, key, T_STRING)->s = s;
}

static void put_obj(unsigned h, const char *key)
{
	unsigned child = new_handle_index();
	put(h, key, T_OBJ)->handle = child;
}

static unsigned build_entry(const struct sl_entry_script *e)
{
	unsigned h = new_handle_index();
	uint32_t p = e->present;
#define HAS(k) ((p >> (k)) & 1)
	if (HAS(K_NAME))
		put_string(h, "name", source_names[e->source % (SL_SOURCES + 1)]);
	if (HAS(K_UUID)) {
		const char *uuid = e->uuid % 3 == 0 ? source_uuids[e->uuid_source % SL_SOURCES]
						    : other_uuids[e->uuid % 3 - 1];
		put_string(h, "source_uuid", uuid);
	}
	if (HAS(K_BACKUP))
		put_bool(h, "group_item_backup", e->backup);
	if (HAS(K_VISIBLE))
		put_bool(h, "visible", e->visible);
	if (HAS(K_LOCKED))
		put_bool(h, "locked", e->locked);
	if (HAS(K_ROT))
		put(h, "rot", T_DOUBLE)->d = e->rot;
	if (HAS(K_ALIGN))
		put_int(h, "align", e->align);
	if (HAS(K_POS))
		put_vec2(h, "pos", e->pos);
	if (HAS(K_SCALE))
		put_vec2(h, "scale", e->scale);
	if (HAS(K_POS_REL))
		put_vec2(h, "pos_rel", e->pos_rel);
	if (HAS(K_SCALE_REL))
		put_vec2(h, "scale_rel", e->scale_rel);
	if (HAS(K_SCALE_REF))
		put_vec2(h, "scale_ref", e->scale_ref);
	if (HAS(K_BOUNDS))
		put_vec2(h, "bounds", e->bounds);
	if (HAS(K_BOUNDS_REL))
		put_vec2(h, "bounds_rel", e->bounds_rel);
	if (HAS(K_BOUNDS_TYPE))
		put_int(h, "bounds_type", e->bounds_type);
	if (HAS(K_BOUNDS_ALIGN))
		put_int(h, "bounds_align", e->bounds_align);
	if (HAS(K_BOUNDS_CROP))
		put_bool(h, "bounds_crop", e->bounds_crop);
	if (HAS(K_CROP)) {
		put_int(h, "crop_left", e->crop[0]);
		put_int(h, "crop_top", e->crop[1]);
		put_int(h, "crop_right", e->crop[2]);
		put_int(h, "crop_bottom", e->crop[3]);
	}
	if (HAS(K_ID))
		put_int(h, "id", e->id);
	if (HAS(K_SCALE_FILTER))
		put_string(h, "scale_filter", names[e->scale_filter % SL_NAMES]);
	if (HAS(K_BLEND_METHOD))
		put_string(h, "blend_method", names[e->blend_method % SL_NAMES]);
	if (HAS(K_BLEND_TYPE))
		put_string(h, "blend_type", names[e->blend_type % SL_NAMES]);
	if (HAS(K_PRIVATE))
		put_obj(h, "private_settings");
	if (HAS(K_SHOW))
		put_obj(h, "show_transition");
	if (HAS(K_HIDE))
		put_obj(h, "hide_transition");
#undef HAS
	return h;
}

static void build(struct sl_world *w, const struct sl_script *s)
{
	w->core.data.private_data = handle_ptr(new_handle_index());
	if (s->private_absolute)
		put_bool(0, "AbsoluteCoordinates", true);

	for (unsigned i = 0; i < SL_SOURCES; i++) {
		w->sources[i].info.id = i == SL_GROUP ? sld_group_info.id : sld_box_info.id;
		w->source_refs[i] = 1;
	}
	w->scene.source = &w->scene_source;
	w->scene.cx = 1920;
	w->scene.cy = 1080;
	w->scene.id_counter = s->start_counter;
	w->scene.absolute_coordinates = s->scene_absolute;

	unsigned settings = new_handle_index();
	if (s->custom_size)
		put_bool(settings, "custom_size", true);
	put_int(settings, "cx", s->cx);
	put_int(settings, "cy", s->cy);
	if (s->has_id_counter)
		put_int(settings, "id_counter", s->id_counter);
	else
		put(settings, "id_counter", T_INT)->is_default = true;

	unsigned count = s->count < SL_ENTRIES ? s->count : SL_ENTRIES;
	if (s->has_items) {
		w->next_array = 1;
		w->array_refs[0] = 1;
		w->array_count[0] = count;
		put(settings, "items", T_ARRAY)->handle = 0;
	}
	for (unsigned i = 0; i < count; i++) {
		unsigned h = build_entry(&s->entries[i]);
		if (s->has_items)
			w->array_items[0][i] = h;
	}
}

static void run(struct sl_log *log, scene_fn scene_entry, item_fn item_entry, const struct sl_script *s)
{
	/* Large, so on the heap; each run has its own (tests run in parallel). */
	struct sl_world *w = calloc(1, sizeof(*w));
	if (!w)
		abort();
	struct sl_run state = {.log = log, .script = s, .world = w};
	current_run = &state;
	sld_obs = &w->core;
	build(w, s);

	if (s->entry == 1) {
		/* The first entry alone: the scene's mode as the scene load
		 * left it. */
		item_entry(&w->scene, handle_ptr(2));
	} else {
		scene_entry(&w->scene, handle_ptr(1));
	}

	for (unsigned i = 0; i < w->next_item; i++) {
		struct obs_scene_item *it = &w->items[i];
		record(OP_ITEM_A, it, bits2(&it->pos), bits2(&it->scale));
		record(OP_ITEM_A, it, bits2(&it->scale_ref), bits2(&it->bounds));
		record(OP_ITEM_B, it, ((uint64_t)bits(it->rot) << 32) | it->align,
		       ((uint64_t)it->bounds_type << 32) | it->bounds_align);
		record(OP_ITEM_C, it,
		       ((uint64_t)it->is_group << 40) | ((uint64_t)it->crop_to_bounds << 32) |
			       ((uint64_t)which(it->private_settings)),
		       ((uint64_t)(uint32_t)it->scale_filter << 32) | ((uint64_t)(uint32_t)it->blend_method << 16) |
			       (uint32_t)it->blend_type);
		record(OP_ITEM_C, it, (uint64_t)it->id, which(it->source));
	}
	record(OP_SCENE, &w->scene, ((uint64_t)(uint32_t)w->scene.cx << 32) | (uint32_t)w->scene.cy,
	       ((uint64_t)w->scene.custom_size << 33) | ((uint64_t)w->scene.absolute_coordinates << 32));
	record(OP_SCENE, &w->scene, (uint64_t)w->scene.id_counter, which(w->scene.first_item));
	for (unsigned i = 0; i < w->next_handle; i++)
		record(OP_REFS, &w->handles[i], (uint64_t)(int64_t)w->handle_refs[i], 0);
	for (unsigned i = 0; i < w->next_array; i++)
		record(OP_ARRAY_REFS, &w->arrays[i], (uint64_t)(int64_t)w->array_refs[i], 0);
	for (unsigned i = 0; i < SL_SOURCES; i++)
		record(OP_SOURCE_REFS, &w->sources[i], (uint64_t)(int64_t)w->source_refs[i], 0);

	sld_obs = NULL;
	current_run = NULL;
	free(w);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct sl_log *x, const struct sl_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < SL_LOG_MAX ? x->count : SL_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct sl_entry *a = &x->entries[i];
		const struct sl_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->c != b->c)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed; bit 2: an export kept or
 * over-released a new item's reference. */
static unsigned compare(scene_fn scene_expected, item_fn item_expected, scene_fn scene_actual, item_fn item_actual,
			const struct sl_script *s, bool exports)
{
	struct sl_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], scene_expected, item_expected, s);
	run(&logs[1], scene_actual, item_actual, s);
	unsigned result = 0;
	if (logs[0].count > SL_LOG_MAX || logs[1].count > SL_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	/* The caller's reference to an added item (#7740), which the C does not
	 * give or release. */
	if (exports && logs[1].added != logs[1].released)
		result |= 4;
	free(logs);
	return result;
}

/* The original against the Rust exports. */
unsigned oracle_scene_load_probe(scene_fn scene_actual, item_fn item_actual, const struct sl_script *script)
{
	return compare(oracle_scene_load, oracle_scene_load_item, scene_actual, item_actual, script, true);
}

unsigned oracle_scene_load_mutants(void)
{
	return M_COUNT;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_scene_load_mutant_probe(unsigned index, const struct sl_script *script)
{
	if (index >= M_COUNT)
		return 0;
	current_mutant = (int)index;
	unsigned result = compare(oracle_scene_load, oracle_scene_load_item, mutant_scene, mutant_item, script, false);
	current_mutant = -1;
	return result;
}
