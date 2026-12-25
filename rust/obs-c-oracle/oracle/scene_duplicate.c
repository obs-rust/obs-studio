/* Tier 3: the unchanged obs_scene_duplicate() of
 * libobs/obs-scene-duplicate.c.h (#6069) as oracle_obs_scene_duplicate(),
 * against the Rust export. Both run on the same real-layout scenes, sources
 * and items and through the same recording stand-ins for full_lock(),
 * full_unlock(), obs_sceneitem_addref(), obs_sceneitem_release(),
 * obs_weak_canvas_get_canvas(), obs_canvas_release(), create_id(),
 * create_private_id(), obs_source_copy_filters(), obs_data_apply(),
 * obs_source_get_ref(), obs_source_duplicate(), obs_scene_add(),
 * duplicate_item_data(), obs_source_release(), resize_scene() and the NULL
 * scene's log, the export through the production adapter
 * (libobs/obs-scene-duplicate-fields.c.h, compiled here), so each call is
 * logged with its arguments, the lock depths of the three fixture scenes
 * and a hash of every item's and source's references when it starts. The
 * lookups (obs_group_from_source(), obs_scene_get_source(),
 * obs_source_get_name()) answer from the fixture and are not logged: the C
 * evaluates the group's lookup and name in either order. The add refuses,
 * the copy and the reference answer NULL, and a handler removes the new
 * scene's first item, where the script says. The duplicate decisions are the
 * real (Rust) ones on both sides. After the call the log gets every scene's
 * fields and first item, every item's parent, links, source and references,
 * every source's references, and the result. Planted mutants of the original
 * run through the same probe. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define SD_TLS __declspec(thread)
#else
#define SD_TLS _Thread_local
#endif

enum sd_op {
	OP_NULL = 1,
	OP_LOCK,
	OP_UNLOCK,
	OP_ITEM_ADDREF,
	OP_ITEM_RELEASE,
	OP_CANVAS,
	OP_CANVAS_RELEASE,
	OP_CREATE,
	OP_COPY_FILTERS,
	OP_DATA_APPLY,
	OP_GET_REF,
	OP_DUPLICATE,
	OP_ADD,
	OP_ITEM_DATA,
	OP_RELEASE,
	OP_RESIZE,
	OP_SCENE,
	OP_ITEM,
	OP_SOURCE,
	OP_RESULT,
};

#define SD_LOG_MAX 400
#define SD_SCENES 16
#define SD_SOURCES 48
#define SD_ITEMS 48
#define SD_OLD_MAX 5
#define SD_INPUTS 4

/* Fixture sources: 0 to 3 inputs, 4 the old scene's, 5 and 6 the groups',
 * 7 a source an item calls a group but is none; 8 on are created. Fixture
 * scenes: 0 the old scene, 1 and 2 the groups' scenes; 3 on are created. */
#define SRC_SCENE 4
#define SRC_GROUP_A 5
#define SRC_GROUP_B 6
#define SRC_NOT_GROUP 7
#define SRC_FIXED 8
#define SCENES_FIXED 3

/* An item of the script: 0 to 3 that input, 4 group A, 5 group B, 6 a group
 * item without a group scene. */
#define ITEM_GROUP_A 4
#define ITEM_GROUP_B 5
#define ITEM_NOT_GROUP 6
/* No inner item in a group. */
#define INNER_NONE 7

/* Each pointer as an index: 0 NULL, 1 to 16 the scenes, 100 on the items,
 * 200 on the sources (and their private settings), 300 on the fixture
 * names, 299 the given name, 400 the canvas, 401 the weak canvas, 402 and
 * 403 the "scene" and "group" ids, 999 anything else. */
struct sd_entry {
	unsigned op;
	unsigned a;
	unsigned b;
	unsigned c;
	int64_t d;
	int depth;
	uint64_t refs;
};

/* The call as the Rust test passes it. */
struct sd_script {
	bool null_scene;
	bool old_is_group;
	int32_t type;
	uint32_t count;
	uint8_t item[SD_OLD_MAX];
	uint8_t inner_a;
	uint8_t inner_b;
	/* Bit per fixture source: obs_scene_add() refuses it. */
	uint32_t refuse;
	/* Bit per fixture source: obs_source_duplicate() gives NULL. */
	uint32_t no_copy;
	/* Bit per fixture source: obs_source_get_ref() gives NULL. */
	uint32_t dying;
	/* At this add (1 = the first, 0 = never), a handler removes the first
	 * item of the scene added to. */
	uint32_t remove_at;
};

struct sd_log {
	unsigned count;
	struct sd_entry entries[SD_LOG_MAX];
	/* References of new items that the export left, and its copies to an
	 * item in no scene (#7853). */
	long held;
	unsigned lost_copies;
};

struct sd_run {
	struct sd_log *log;
	const struct sd_script *script;
	struct obs_scene *scenes;
	struct obs_source *sources;
	struct obs_scene_item *items;
	const char *names[SD_SOURCES];
	long refs[SD_SOURCES];
	bool is_group_source[SD_SOURCES];
	int depth[SD_SCENES];
	unsigned scenes_used;
	unsigned sources_used;
	unsigned items_used;
	unsigned adds;
	/* References that came with new items, for the export only. */
	long held[SD_ITEMS];
};

static SD_TLS struct sd_run *current_run;

static const char given_name[] = "copy";
static const char fixture_names[SRC_FIXED][4] = {"A", "B", "C", "D", "S", "GA", "GB", "N"};
static const char scene_id[] = "scene";
static const char group_id[] = "group";
static char canvas_marker;
static char weak_canvas_marker;

static unsigned which(const void *ptr)
{
	struct sd_run *run = current_run;
	if (!ptr)
		return 0;
	for (unsigned i = 0; i < SD_SCENES; i++) {
		if (ptr == &run->scenes[i])
			return 1 + i;
	}
	for (unsigned i = 0; i < SD_ITEMS; i++) {
		if (ptr == &run->items[i])
			return 100 + i;
	}
	for (unsigned i = 0; i < SD_SOURCES; i++) {
		if (ptr == &run->sources[i])
			return 200 + i;
	}
	for (unsigned i = 0; i < SRC_FIXED; i++) {
		if (ptr == fixture_names[i])
			return 300 + i;
	}
	if (ptr == given_name)
		return 299;
	if (ptr == &canvas_marker)
		return 400;
	if (ptr == &weak_canvas_marker)
		return 401;
	if (ptr == scene_id)
		return 402;
	if (ptr == group_id)
		return 403;
	return 999;
}

static int source_index(const struct obs_source *source)
{
	struct sd_run *run = current_run;
	for (int i = 0; i < SD_SOURCES; i++) {
		if (source == &run->sources[i])
			return i;
	}
	return -1;
}

static bool script_bit(uint32_t bits, const struct obs_source *source)
{
	int index = source_index(source);
	return index >= 0 && index < SRC_FIXED && ((bits >> index) & 1);
}

/* FNV-1a over every item's and source's references. */
static uint64_t refs_hash(void)
{
	struct sd_run *run = current_run;
	uint64_t hash = 1469598103934665603ULL;
	for (unsigned i = 0; i < SD_ITEMS; i++)
		hash = (hash ^ (uint64_t)run->items[i].ref) * 1099511628211ULL;
	for (unsigned i = 0; i < SD_SOURCES; i++)
		hash = (hash ^ (uint64_t)run->refs[i]) * 1099511628211ULL;
	return hash;
}

static void record(unsigned op, const void *a, const void *b, const void *c, int64_t d)
{
	struct sd_run *run = current_run;
	struct sd_log *log = run->log;
	if (log->count < SD_LOG_MAX) {
		struct sd_entry *e = &log->entries[log->count];
		memset(e, 0, sizeof(*e));
		e->op = op;
		e->a = which(a);
		e->b = which(b);
		e->c = which(c);
		e->d = d;
		e->depth = run->depth[0] * 100 + run->depth[1] * 10 + run->depth[2];
		e->refs = refs_hash();
	}
	log->count++;
}

static uint64_t text_hash(const char *text)
{
	uint64_t hash = 1469598103934665603ULL;
	for (const char *p = text; p && *p; p++)
		hash = (hash ^ (uint8_t)*p) * 1099511628211ULL;
	return hash;
}

/* obs_object_valid(): the log of a NULL object, nothing otherwise. */
static bool rec_valid(const void *obj, const char *f, const char *t)
{
	if (!obj) {
		record(OP_NULL, NULL, NULL, NULL, (int64_t)((text_hash(f) ^ text_hash(t)) >> 1));
		return false;
	}
	return true;
}

static int *depth_of(const struct obs_scene *scene)
{
	struct sd_run *run = current_run;
	for (unsigned i = 0; i < SD_SCENES; i++) {
		if (scene == &run->scenes[i])
			return &run->depth[i];
	}
	return NULL;
}

static inline void rec_lock(struct obs_scene *scene)
{
	record(OP_LOCK, scene, NULL, NULL, 0);
	int *depth = depth_of(scene);
	if (depth)
		++*depth;
}

static inline void rec_unlock(struct obs_scene *scene)
{
	record(OP_UNLOCK, scene, NULL, NULL, 0);
	int *depth = depth_of(scene);
	if (depth)
		--*depth;
}

static void rec_item_addref(obs_sceneitem_t *item)
{
	record(OP_ITEM_ADDREF, item, NULL, NULL, 0);
	if (item)
		item->ref++;
}

static void rec_item_release(obs_sceneitem_t *item)
{
	struct sd_run *run = current_run;
	if (item && run->held[item - run->items] > 0) {
		run->held[item - run->items]--;
		return;
	}
	record(OP_ITEM_RELEASE, item, NULL, NULL, 0);
	if (item)
		item->ref--;
}

static obs_canvas_t *rec_get_canvas(obs_weak_canvas_t *weak)
{
	record(OP_CANVAS, weak, NULL, NULL, 0);
	return weak ? (obs_canvas_t *)(void *)&canvas_marker : NULL;
}

static void rec_canvas_release(obs_canvas_t *canvas)
{
	record(OP_CANVAS_RELEASE, canvas, NULL, NULL, 0);
}

static struct obs_source *new_source(const char *id, const char *name)
{
	struct sd_run *run = current_run;
	if (run->sources_used >= SD_SOURCES)
		abort();
	unsigned index = run->sources_used++;
	struct obs_source *source = &run->sources[index];
	source->info.id = id;
	source->private_settings = (obs_data_t *)(void *)source;
	run->names[index] = name;
	run->refs[index] = 1;
	return source;
}

static obs_scene_t *new_scene(obs_canvas_t *canvas, const char *id, const char *name, bool private)
{
	struct sd_run *run = current_run;
	record(OP_CREATE, canvas, id, name, private);
	if (run->scenes_used >= SD_SCENES)
		abort();
	struct obs_scene *scene = &run->scenes[run->scenes_used++];
	struct obs_source *source = new_source(id, name);
	source->context.data = scene;
	source->context.private = private;
	source->canvas = (obs_weak_canvas_t *)(void *)&weak_canvas_marker;
	scene->source = source;
	return scene;
}

static inline obs_scene_t *rec_create_id(obs_canvas_t *canvas, const char *id, const char *name)
{
	return new_scene(canvas, id, name, false);
}

static inline obs_scene_t *rec_create_private_id(obs_canvas_t *canvas, const char *id, const char *name)
{
	return new_scene(canvas, id, name, true);
}

static inline uint32_t sd_load_cx(const struct obs_scene *scene)
{
	return (uint32_t)os_atomic_load_long(&scene->cx);
}

static inline uint32_t sd_load_cy(const struct obs_scene *scene)
{
	return (uint32_t)os_atomic_load_long(&scene->cy);
}

static inline void sd_store_size(struct obs_scene *scene, uint32_t cx, uint32_t cy)
{
	os_atomic_store_long(&scene->cx, (long)cx);
	os_atomic_store_long(&scene->cy, (long)cy);
}

static void rec_copy_filters(obs_source_t *dst, obs_source_t *src)
{
	record(OP_COPY_FILTERS, dst, src, NULL, 0);
}

static void rec_data_apply(obs_data_t *target, obs_data_t *apply_data)
{
	record(OP_DATA_APPLY, target, apply_data, NULL, 0);
}

static obs_scene_t *rec_group_from_source(const obs_source_t *source)
{
	int index = source_index(source);
	if (index < 0 || !current_run->is_group_source[index])
		return NULL;
	return source->context.data;
}

static obs_source_t *rec_scene_get_source(const obs_scene_t *scene)
{
	return scene ? scene->source : NULL;
}

static const char *rec_get_name(const obs_source_t *source)
{
	int index = source_index(source);
	return index >= 0 ? current_run->names[index] : NULL;
}

static obs_source_t *rec_get_ref(obs_source_t *source)
{
	record(OP_GET_REF, source, NULL, NULL, 0);
	int index = source_index(source);
	if (index < 0 || script_bit(current_run->script->dying, source) || current_run->refs[index] <= 0)
		return NULL;
	current_run->refs[index]++;
	return source;
}

static obs_source_t *rec_duplicate(obs_source_t *source, const char *name, bool create_private)
{
	record(OP_DUPLICATE, source, name, NULL, create_private);
	if (!source || script_bit(current_run->script->no_copy, source))
		return NULL;
	struct obs_source *copy = new_source(source->info.id, name);
	copy->context.private = create_private;
	return copy;
}

static void link_last(struct obs_scene *scene, struct obs_scene_item *item)
{
	struct obs_scene_item *last = scene->first_item;
	while (last && last->next)
		last = last->next;
	item->parent = scene;
	item->prev = last;
	item->next = NULL;
	if (last)
		last->next = item;
	else
		scene->first_item = item;
}

static struct obs_scene_item *put(struct obs_scene *scene, struct obs_source *source, bool is_group)
{
	struct sd_run *run = current_run;
	if (run->items_used >= SD_ITEMS)
		abort();
	struct obs_scene_item *item = &run->items[run->items_used++];
	item->ref = 1;
	item->is_group = is_group;
	item->source = source;
	int index = source_index(source);
	if (index >= 0)
		run->refs[index]++;
	link_last(scene, item);
	return item;
}

/* A handler's obs_sceneitem_remove() of the scene's first item. */
static void remove_first(struct obs_scene *scene)
{
	struct obs_scene_item *item = scene->first_item;
	if (!item)
		return;
	scene->first_item = item->next;
	if (item->next)
		item->next->prev = NULL;
	item->parent = NULL;
	item->prev = NULL;
	item->next = NULL;
	item->ref--;
	int index = source_index(item->source);
	if (index >= 0)
		current_run->refs[index]--;
}

static obs_sceneitem_t *rec_add(obs_scene_t *scene, obs_source_t *source)
{
	struct sd_run *run = current_run;
	record(OP_ADD, scene, source, NULL, 0);
	if (!scene || !source || script_bit(run->script->refuse, source))
		return NULL;
	struct obs_scene_item *item = put(scene, source, false);
	if (++run->adds == run->script->remove_at)
		remove_first(scene);
	return item;
}

/* The adapter's add, for the export: the item has a reference for the caller,
 * which is counted, not logged. The signal is part of the original's
 * obs_scene_add(). */
static obs_sceneitem_t *rec_add_attach(obs_scene_t *scene, obs_source_t *source, obs_sceneitem_t *insert_after,
				       int64_t id)
{
	if (insert_after || id)
		abort();
	obs_sceneitem_t *item = rec_add(scene, source);
	if (item)
		current_run->held[item - current_run->items]++;
	return item;
}

static void rec_add_signal(obs_scene_t *scene, obs_sceneitem_t *item)
{
	(void)scene;
	(void)item;
}

/* A copy to an item that a handler took out of its scene is the intentional
 * difference: counted, not logged. */
static inline void rec_item_data(struct obs_scene_item *dst, struct obs_scene_item *src, bool defer_texture_update,
				 bool duplicate_hotkeys)
{
	if (!dst->parent) {
		current_run->log->lost_copies++;
		return;
	}
	record(OP_ITEM_DATA, dst, src, NULL, (int64_t)defer_texture_update * 2 + (int64_t)duplicate_hotkeys);
}

static void rec_release(obs_source_t *source)
{
	record(OP_RELEASE, source, NULL, NULL, 0);
	int index = source_index(source);
	if (index >= 0)
		current_run->refs[index]--;
}

static void rec_resize(obs_scene_t *scene)
{
	record(OP_RESIZE, scene, NULL, NULL, 0);
}

#define obs_object_valid rec_valid
#define full_lock rec_lock
#define full_unlock rec_unlock
#define obs_sceneitem_addref rec_item_addref
#define obs_sceneitem_release rec_item_release
#define obs_weak_canvas_get_canvas rec_get_canvas
#define obs_source_get_canvas(source) rec_get_canvas((source)->canvas)
#define obs_canvas_release rec_canvas_release
#define create_id rec_create_id
#define create_private_id rec_create_private_id
#define scene_load_cx sd_load_cx
#define scene_load_cy sd_load_cy
#define scene_store_size sd_store_size
#define obs_source_copy_filters rec_copy_filters
#define obs_data_apply rec_data_apply
#define obs_group_from_source rec_group_from_source
#define obs_scene_get_source rec_scene_get_source
#define obs_source_get_name rec_get_name
#define obs_source_get_ref rec_get_ref
#define obs_source_duplicate rec_duplicate
#define obs_scene_add rec_add
#define obs_scene_add_attach rec_add_attach
#define obs_scene_add_signal rec_add_signal
#define duplicate_item_data rec_item_data
#define obs_source_release rec_release
#define resize_scene rec_resize

/* The production adapter the Rust export calls; the helpers are static in
 * obs-scene.c.h, so it reaches the stand-ins here. */
#include "libobs/obs-scene-duplicate-fields.c.h"
#undef resize_scene
#undef duplicate_item_data
#undef scene_store_size
#undef scene_load_cy
#undef scene_load_cx
#undef create_private_id
#undef create_id
#undef full_unlock
#undef full_lock

/* The original, which reaches them through the adapter and calls the public
 * stand-ins itself; its group copies recurse into it. */
#define obs_scene_duplicate oracle_obs_scene_duplicate
obs_scene_t *oracle_obs_scene_duplicate(obs_scene_t *scene, const char *name, enum obs_scene_duplicate_type type);
#include "libobs/obs-scene-duplicate.c.h"
#undef obs_scene_duplicate

typedef obs_scene_t *(*duplicate_fn)(obs_scene_t *scene, const char *name, enum obs_scene_duplicate_type type);

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool skip_addref;
	bool release_under_lock;
	bool create_under_lock;
	bool private_swapped;
	bool skip_filters;
	bool settings_before_filters;
	bool ignore_keeps_unique;
	bool never_reuse;
	bool keep_refused;
	bool release_copy_early;
	bool always_resize;
	bool skip_null_release;
	bool hotkeys;
	bool private_keeps_name;
	bool group_as_refs;
	bool group_name_given;
	bool resize_after_release;
	bool skip_fields;
};

static SD_TLS const struct mutant_shape *current_shape;

static obs_scene_t *mutant(obs_scene_t *scene, const char *name, enum obs_scene_duplicate_type type);

static obs_source_t *m_dup_child(obs_scene_duplicate_items_t *old_items, obs_source_t *const *copies, size_t idx,
				 bool private)
{
	const struct mutant_shape *m = current_shape;
	obs_source_t *source = old_items->array[idx]->source;

	for (size_t i = 0; i < idx && !m->never_reuse; i++) {
		struct obs_scene_item *item = old_items->array[i];
		int reuse = obs_scene_duplicate_reuse(item->source, source, copies[i] != NULL);
		if (reuse == OBS_SCENE_DUPLICATE_REUSE_COPY)
			return obs_source_get_ref(copies[i]);
	}

	bool keep = m->private_keeps_name ? private : true;
	return obs_source_duplicate(source, keep ? obs_source_get_name(source) : NULL, private);
}

static obs_scene_t *mutant(obs_scene_t *scene, const char *name, enum obs_scene_duplicate_type type)
{
	const struct mutant_shape *m = current_shape;
	bool make_unique = obs_scene_duplicate_unique((int)type);
	bool make_private = obs_scene_duplicate_private((int)type);
	obs_scene_duplicate_items_t items;
	DARRAY(obs_source_t *) copies;
	struct obs_scene *new_scene;
	struct obs_scene_item *item;
	struct obs_source *source;

	da_init(items);
	da_init(copies);

	if (!obs_ptr_valid(scene, "obs_scene_duplicate"))
		return NULL;

	obs_scene_duplicate_lock(scene);
	item = scene->first_item;
	while (item) {
		da_push_back(items, &item);
		if (!m->skip_addref)
			obs_sceneitem_addref(item);
		item = item->next;
	}
	if (m->release_under_lock) {
		for (size_t i = 0; i < items.num; i++)
			obs_sceneitem_release(items.array[i]);
	}
	if (!m->create_under_lock)
		obs_scene_duplicate_unlock(scene);

	obs_canvas_t *canvas = obs_weak_canvas_get_canvas(scene->source->canvas);
	bool private = make_private != m->private_swapped;
	new_scene = private ? obs_scene_duplicate_create_private_id(canvas, scene->source->info.id, name)
			    : obs_scene_duplicate_create_id(canvas, scene->source->info.id, name);
	obs_canvas_release(canvas);
	if (m->create_under_lock)
		obs_scene_duplicate_unlock(scene);

	if (!m->skip_fields) {
		new_scene->is_group = scene->is_group;
		obs_scene_duplicate_store_size(new_scene, obs_scene_duplicate_load_cx(scene),
					       obs_scene_duplicate_load_cy(scene));
		os_atomic_store_bool(&new_scene->custom_size, os_atomic_load_bool(&scene->custom_size));
		new_scene->absolute_coordinates = scene->absolute_coordinates;
		new_scene->last_width = scene->last_width;
		new_scene->last_height = scene->last_height;
	}

	if (m->settings_before_filters)
		obs_data_apply(new_scene->source->private_settings, scene->source->private_settings);
	if (!m->skip_filters)
		obs_source_copy_filters(new_scene->source, scene->source);
	if (!m->settings_before_filters)
		obs_data_apply(new_scene->source->private_settings, scene->source->private_settings);

	if (!m->ignore_keeps_unique)
		make_unique = obs_scene_duplicate_keeps_unique(make_unique, scene->is_group, (int)type);

	for (size_t i = 0; i < items.num; i++) {
		obs_source_t *copy = NULL;

		item = items.array[i];
		int route = obs_scene_duplicate_item_route(item->is_group, make_unique);
		if (route == OBS_SCENE_DUPLICATE_ITEM_GROUP) {
			obs_source_t *group = item->source;
			enum obs_scene_duplicate_type group_type = m->group_as_refs ? OBS_SCENE_DUP_REFS : type;
			const char *group_name = m->group_name_given ? name : obs_source_get_name(group);
			obs_scene_t *new_group = mutant(obs_group_from_source(group), group_name, group_type);
			source = obs_scene_get_source(new_group);
		} else if (route == OBS_SCENE_DUPLICATE_ITEM_CHILD) {
			source = m_dup_child(&items, copies.array, i, private);
		} else {
			source = obs_source_get_ref(item->source);
		}

		if (source) {
			struct obs_scene_item *new_item = obs_scene_add(new_scene, source);

			if (!new_item) {
				if (!m->keep_refused)
					obs_source_release(source);
				da_push_back(copies, &copy);
				continue;
			}

			obs_scene_duplicate_item_data(new_item, item, false, m->hotkeys);

			copy = obs_source_get_ref(source);
			obs_source_release(source);
			if (m->release_copy_early) {
				obs_source_release(copy);
				copy = NULL;
			}
		}

		da_push_back(copies, &copy);
	}

	if (!m->release_under_lock && !m->resize_after_release) {
		for (size_t i = 0; i < items.num; i++)
			obs_sceneitem_release(items.array[i]);
	}

	if (m->always_resize || obs_scene_duplicate_resizes(new_scene->is_group))
		obs_scene_duplicate_resize(new_scene);

	if (m->resize_after_release) {
		for (size_t i = 0; i < items.num; i++)
			obs_sceneitem_release(items.array[i]);
	}

	for (size_t i = 0; i < copies.num; i++) {
		if (!m->skip_null_release || copies.array[i])
			obs_source_release(copies.array[i]);
	}

	da_free(copies);
	da_free(items);
	return new_scene;
}

#define SD_MUTANTS 18

static const struct mutant_shape shapes[SD_MUTANTS] = {
	{.skip_addref = true},
	{.release_under_lock = true},
	{.create_under_lock = true},
	{.private_swapped = true},
	{.skip_filters = true},
	{.settings_before_filters = true},
	{.ignore_keeps_unique = true},
	{.never_reuse = true},
	{.keep_refused = true},
	{.release_copy_early = true},
	{.always_resize = true},
	{.skip_null_release = true},
	{.hotkeys = true},
	{.private_keeps_name = true},
	{.group_as_refs = true},
	{.group_name_given = true},
	{.resize_after_release = true},
	{.skip_fields = true},
};

#undef obs_object_valid
#undef obs_sceneitem_addref
#undef obs_sceneitem_release
#undef obs_source_get_canvas
#undef obs_weak_canvas_get_canvas
#undef obs_canvas_release
#undef obs_source_copy_filters
#undef obs_data_apply
#undef obs_group_from_source
#undef obs_scene_get_source
#undef obs_source_get_name
#undef obs_source_get_ref
#undef obs_source_duplicate
#undef obs_scene_add
#undef obs_scene_add_attach
#undef obs_scene_add_signal
#undef obs_source_release

unsigned oracle_scene_duplicate_probe(duplicate_fn actual, const struct sd_script *script);
unsigned oracle_scene_duplicate_mutants(void);
unsigned oracle_scene_duplicate_mutant_probe(unsigned index, const struct sd_script *script);

static void setup_scene(struct sd_run *state, unsigned index, unsigned source, const char *id, bool is_group, long size)
{
	struct obs_scene *scene = &state->scenes[index];
	struct obs_source *src = &state->sources[source];
	scene->source = src;
	scene->is_group = is_group;
	scene->cx = size;
	scene->cy = size / 2;
	scene->custom_size = true;
	scene->absolute_coordinates = !is_group;
	scene->last_width = (uint32_t)size + 1;
	scene->last_height = (uint32_t)size + 2;
	src->context.data = scene;
	src->info.id = id;
	src->canvas = (obs_weak_canvas_t *)(void *)&weak_canvas_marker;
}

static void run(struct sd_log *log, duplicate_fn fn, const struct sd_script *s)
{
	/* Large, so on the heap; each run has its own (tests run in parallel). */
	struct sd_run *state = calloc(1, sizeof(*state));
	struct obs_scene *scenes = calloc(SD_SCENES, sizeof(*scenes));
	struct obs_source *sources = calloc(SD_SOURCES, sizeof(*sources));
	struct obs_scene_item *items = calloc(SD_ITEMS, sizeof(*items));
	if (!state || !scenes || !sources || !items)
		abort();
	state->log = log;
	state->script = s;
	state->scenes = scenes;
	state->sources = sources;
	state->items = items;
	current_run = state;

	for (unsigned i = 0; i < SRC_FIXED; i++) {
		sources[i].info.id = "input";
		sources[i].private_settings = (obs_data_t *)(void *)&sources[i];
		state->names[i] = fixture_names[i];
		state->refs[i] = 1;
	}
	state->sources_used = SRC_FIXED;
	state->scenes_used = SCENES_FIXED;
	setup_scene(state, 0, SRC_SCENE, s->old_is_group ? group_id : scene_id, s->old_is_group, 640);
	setup_scene(state, 1, SRC_GROUP_A, group_id, true, 100);
	setup_scene(state, 2, SRC_GROUP_B, group_id, true, 200);
	state->is_group_source[SRC_GROUP_A] = true;
	state->is_group_source[SRC_GROUP_B] = true;

	if (s->inner_a < SD_INPUTS)
		put(&scenes[1], &sources[s->inner_a], false);
	if (s->inner_b < SD_INPUTS)
		put(&scenes[2], &sources[s->inner_b], false);
	uint32_t count = s->count < SD_OLD_MAX ? s->count : SD_OLD_MAX;
	for (uint32_t i = 0; i < count; i++) {
		uint8_t kind = s->item[i];
		if (kind < SD_INPUTS)
			put(&scenes[0], &sources[kind], false);
		else if (kind == ITEM_GROUP_A)
			put(&scenes[0], &sources[SRC_GROUP_A], true);
		else if (kind == ITEM_GROUP_B)
			put(&scenes[0], &sources[SRC_GROUP_B], true);
		else
			put(&scenes[0], &sources[SRC_NOT_GROUP], true);
	}

	obs_scene_t *result = fn(s->null_scene ? NULL : &scenes[0], given_name, (enum obs_scene_duplicate_type)s->type);

	for (unsigned i = 0; i < state->scenes_used; i++) {
		struct obs_scene *scene = &scenes[i];
		int64_t fields = (int64_t)scene->cx * 1000003 + (int64_t)scene->cy * 1009 +
				 (int64_t)scene->last_width * 31 + (int64_t)scene->last_height * 7 +
				 (scene->is_group ? 1 : 0) + (scene->custom_size ? 2 : 0) +
				 (scene->absolute_coordinates ? 4 : 0);
		record(OP_SCENE, scene, scene->first_item, scene->source, fields * 10 + state->depth[i]);
	}
	for (unsigned i = 0; i < state->items_used; i++) {
		struct obs_scene_item *item = &items[i];
		record(OP_ITEM, item, item->parent, item->source,
		       (int64_t)which(item->prev) * 100000 + (int64_t)which(item->next) * 10 + item->ref);
	}
	for (unsigned i = 0; i < state->sources_used; i++)
		record(OP_SOURCE, &sources[i], state->names[i], sources[i].info.id,
		       (int64_t)state->refs[i] * 10 + (sources[i].context.private ? 1 : 0));
	record(OP_RESULT, result, NULL, NULL, 0);

	for (unsigned i = 0; i < SD_ITEMS; i++)
		log->held += state->held[i];
	current_run = NULL;
	free(items);
	free(sources);
	free(scenes);
	free(state);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct sd_log *x, const struct sd_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < SD_LOG_MAX ? x->count : SD_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct sd_entry *a = &x->entries[i];
		const struct sd_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->c != b->c || a->d != b->d ||
		    a->depth != b->depth || a->refs != b->refs)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed; bit 2: the export kept a
 * new item's reference or copied to an item in no scene. */
static unsigned compare(duplicate_fn expected, duplicate_fn actual, const struct sd_script *s, bool exported)
{
	struct sd_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > SD_LOG_MAX || logs[1].count > SD_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	if (exported && (logs[1].held || logs[1].lost_copies))
		result |= 4;
	free(logs);
	return result;
}

/* The original against `actual`, the Rust export. */
unsigned oracle_scene_duplicate_probe(duplicate_fn actual, const struct sd_script *script)
{
	return compare(oracle_obs_scene_duplicate, actual, script, true);
}

unsigned oracle_scene_duplicate_mutants(void)
{
	return SD_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_scene_duplicate_mutant_probe(unsigned index, const struct sd_script *script)
{
	if (index >= SD_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_scene_duplicate, mutant, script, false);
	current_shape = NULL;
	return result;
}
