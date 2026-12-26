/* Tier 3: the unchanged obs_scene_insert_group() of
 * libobs/obs-scene-insert-group.c.h (#6058) as oracle_obs_scene_insert_group(),
 * against the Rust export. Both run on the same real-layout scenes, sources
 * and items and through the same recording stand-ins for full_lock(),
 * full_unlock(), detach_sceneitem(), create_id(), obs_scene_add_internal(),
 * move_active_child(), remove_group_transform(), apply_group_transform(),
 * resize_group(), obs_weak_canvas_get_canvas(), obs_canvas_release(),
 * obs_scene_release() and signal_handler_signal(), the export through the
 * production adapter (libobs/obs-scene-insert-group-fields.c.h, compiled
 * here), so each call is logged with its arguments, the lock depths of the
 * scene and the group's scene, and the parent and links an item has when a
 * call gets it; the signal with its handler, name and calldata. The add and
 * the detach stand-ins link and unlink as the real ones do; the add answers
 * the group item or NULL, as the script says. After the call the log gets
 * every item's parent and links, each scene's first item and the result.
 * Planted mutants of the original run through the same probe.
 *
 * Intentional difference (#7925): the export updates the items' transforms
 * before the first detach and moves every active child before the first group
 * transform, with the group's list complete. So the export's calls for the
 * items are compared by kind, each kind in its order and without the links;
 * all other calls, and the final lists, are compared as they are. The export
 * also looks at the group under the scene's lock after the signal; those two
 * lock calls are dropped. An array with an item twice, which the export
 * refuses, can crash the original and is not run here. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define GI_TLS __declspec(thread)
#else
#define GI_TLS _Thread_local
#endif

enum gi_op {
	OP_LOCK = 1,
	OP_UNLOCK,
	OP_DETACH,
	OP_CREATE,
	OP_ADD,
	OP_MOVE_ACTIVE_CHILD,
	OP_REMOVE_TRANSFORM,
	OP_APPLY_TRANSFORM,
	OP_RESIZE,
	OP_CANVAS,
	OP_CANVAS_RELEASE,
	OP_SCENE_RELEASE,
	OP_SIGNAL,
	OP_ITEM,
	OP_FIRST,
	OP_RESULT,
};

#define GI_LOG_MAX 48
#define GI_SCENES 3
#define GI_ARRAY 3
#define GI_FILLERS 3
#define GI_ITEMS (GI_ARRAY + GI_FILLERS + 1)

/* Each pointer as an index: 0 NULL, 1 the scene, 2 the other scene, 3 the
 * group's scene, 10 to 12 the array's items, 13 to 15 the fillers, 16 the
 * group item, 20 to 22 the scenes' sources, 30 the weak canvas, 31 the
 * canvas, 40 the name, 41 group_info.id, 50 to 52 the scenes' signal
 * handlers, 99 anything else. `d` is a flag, an id or a fourth index;
 * `depth` the lock depths of the scene and the group's scene, one decimal
 * digit each, when the call starts. OP_SIGNAL also logs whether the name is
 * "item_add", the calldata's "scene" and "item", fixed flag, capacity and
 * size. */
struct gi_entry {
	unsigned op;
	unsigned a;
	unsigned b;
	unsigned c;
	int64_t d;
	int depth;
	unsigned name;
	unsigned cd_scene;
	unsigned cd_item;
	unsigned fixed;
	uint64_t capacity;
	uint64_t size;
};

/* The call as the Rust test passes it. */
struct gi_script {
	bool null_scene;
	bool null_items;
	/* The array's length, 0 to 3. */
	uint32_t count;
	/* The array: a permutation of the three items, index 0 to 5. */
	uint32_t order;
	/* Bit i: item i is in the other scene. */
	uint32_t foreign;
	/* Bit i: item i is a group. */
	uint32_t groups;
	/* obs_scene_add_internal() answers NULL. */
	bool add_null;
};

struct gi_log {
	unsigned count;
	struct gi_entry entries[GI_LOG_MAX];
	/* Group items the add gave, and releases of them; only the export
	 * releases. */
	unsigned added;
	unsigned released;
	/* References to the array's items that the call kept, or released twice. */
	long held;
};

/* Stand-ins nothing dereferences. */
static char stand_in_weak_canvas;
static char stand_in_canvas;
static char handlers[GI_SCENES];
static const char group_name[] = "group name";

const struct obs_source_info oracle_insert_group_info = {.id = "group"};

struct gi_run {
	struct gi_log *log;
	const struct gi_script *script;
	struct obs_scene *scenes;
	struct obs_source *sources;
	struct obs_scene_item *items;
	int depth[GI_SCENES];
};

static GI_TLS struct gi_run *current_run;

static unsigned which(const void *ptr)
{
	struct gi_run *run = current_run;
	if (!ptr)
		return 0;
	for (unsigned i = 0; i < GI_SCENES; i++) {
		if (ptr == &run->scenes[i])
			return 1 + i;
		if (ptr == &run->sources[i])
			return 20 + i;
		if (ptr == &handlers[i])
			return 50 + i;
	}
	for (unsigned i = 0; i < GI_ITEMS; i++) {
		if (ptr == &run->items[i])
			return 10 + i;
	}
	if (ptr == &stand_in_weak_canvas)
		return 30;
	if (ptr == &stand_in_canvas)
		return 31;
	if (ptr == group_name)
		return 40;
	if (ptr == oracle_insert_group_info.id)
		return 41;
	return 99;
}

static int *depth_of(const struct obs_scene *scene)
{
	struct gi_run *run = current_run;
	for (unsigned i = 0; i < GI_SCENES; i++) {
		if (scene == &run->scenes[i])
			return &run->depth[i];
	}
	return NULL;
}

static struct gi_entry *record(unsigned op, const void *a, const void *b, const void *c, int64_t d)
{
	struct gi_run *run = current_run;
	struct gi_log *log = run->log;
	struct gi_entry *e = NULL;
	if (log->count < GI_LOG_MAX) {
		e = &log->entries[log->count];
		memset(e, 0, sizeof(*e));
		e->op = op;
		e->a = which(a);
		e->b = which(b);
		e->c = which(c);
		e->d = d;
		e->depth = run->depth[0] * 10 + run->depth[2];
	}
	log->count++;
	return e;
}

/* An item's parent and links, as one number. */
static int64_t links(const struct obs_scene_item *item)
{
	if (!item)
		return -1;
	return (int64_t)which(item->parent) * 10000 + (int64_t)which(item->prev) * 100 + which(item->next);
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

static void link_after(struct obs_scene *scene, struct obs_scene_item *item, struct obs_scene_item *prev)
{
	item->parent = scene;
	item->prev = prev;
	if (prev) {
		item->next = prev->next;
		if (prev->next)
			prev->next->prev = item;
		prev->next = item;
	} else {
		item->next = scene->first_item;
		if (scene->first_item)
			scene->first_item->prev = item;
		scene->first_item = item;
	}
}

static struct obs_scene_item *last_of(struct obs_scene *scene)
{
	struct obs_scene_item *item = scene->first_item;
	while (item && item->next)
		item = item->next;
	return item;
}

/* detach_sceneitem(), link for link. */
static inline void rec_detach(struct obs_scene_item *item)
{
	record(OP_DETACH, item, NULL, NULL, links(item));
	if (item->prev)
		item->prev->next = item->next;
	else
		item->parent->first_item = item->next;
	if (item->next)
		item->next->prev = item->prev;
	item->parent = NULL;
}

static inline obs_scene_t *rec_create_id(obs_canvas_t *c, const char *id, const char *name)
{
	record(OP_CREATE, c, id, name, id && strcmp(id, "group") == 0);
	return &current_run->scenes[2];
}

static obs_sceneitem_t *rec_add_internal(obs_scene_t *scene, obs_source_t *source, obs_sceneitem_t *insert_after,
					 int64_t id)
{
	struct gi_run *run = current_run;
	record(OP_ADD, scene, source, insert_after, id);
	if (run->script->add_null)
		return NULL;
	struct obs_scene_item *group = &run->items[GI_ITEMS - 1];
	group->is_group = true;
	group->source = source;
	link_after(scene, group, insert_after ? insert_after : last_of(scene));
	run->log->added++;
	return group;
}

static void rec_item_release(obs_sceneitem_t *item)
{
	struct gi_run *run = current_run;
	if (item == &run->items[GI_ITEMS - 1])
		run->log->released++;
	else
		os_atomic_dec_long(&item->ref);
}

/* Only for a group that is taken out again, when an item left the scene
 * during the call: not in these calls. */
static void rec_set_visibility(obs_sceneitem_t *item, bool vis)
{
	UNUSED_PARAMETER(item);
	UNUSED_PARAMETER(vis);
	abort();
}

static void rec_move_active_child(obs_scene_t *from, obs_scene_t *to, obs_sceneitem_t *item)
{
	record(OP_MOVE_ACTIVE_CHILD, from, to, item, links(item));
}

static void rec_remove_transform(obs_sceneitem_t *group, obs_sceneitem_t *item)
{
	record(OP_REMOVE_TRANSFORM, group, item, NULL, links(item));
}

/* update_item_transform(item, false): where the original has
 * remove_group_transform() with the new group, whose transform is none. */
static void rec_update_transform(obs_sceneitem_t *item, bool update_tex)
{
	if (update_tex)
		abort();
	record(OP_REMOVE_TRANSFORM, &current_run->items[GI_ITEMS - 1], item, NULL, links(item));
}

static void rec_apply_transform(obs_sceneitem_t *item, obs_sceneitem_t *group)
{
	record(OP_APPLY_TRANSFORM, item, group, NULL, links(item));
}

static void rec_resize(obs_sceneitem_t *group, bool scene_resize)
{
	record(OP_RESIZE, group, NULL, NULL, scene_resize);
}

static obs_canvas_t *rec_get_canvas(obs_weak_canvas_t *weak)
{
	record(OP_CANVAS, weak, NULL, NULL, 0);
	return (obs_canvas_t *)&stand_in_canvas;
}

static void rec_canvas_release(obs_canvas_t *c)
{
	record(OP_CANVAS_RELEASE, c, NULL, NULL, 0);
}

static void rec_scene_release(obs_scene_t *scene)
{
	record(OP_SCENE_RELEASE, scene, NULL, NULL, 0);
}

static void rec_signal(signal_handler_t *handler, const char *signal, calldata_t *params)
{
	struct gi_entry *e = record(OP_SIGNAL, handler, NULL, NULL, 0);
	if (!e)
		return;
	e->name = signal && strcmp(signal, "item_add") == 0;
	e->cd_scene = which(calldata_ptr(params, "scene"));
	e->cd_item = which(calldata_ptr(params, "item"));
	e->fixed = params->fixed;
	e->capacity = params->capacity;
	e->size = params->size;
}

#define group_info oracle_insert_group_info
#define full_lock rec_lock
#define full_unlock rec_unlock
#define detach_sceneitem rec_detach
#define create_id rec_create_id
#define obs_scene_add_internal rec_add_internal
#define move_active_child rec_move_active_child
#define remove_group_transform rec_remove_transform
#define apply_group_transform rec_apply_transform
#define update_item_transform rec_update_transform
#define resize_group rec_resize
#define obs_weak_canvas_get_canvas rec_get_canvas
#define obs_source_get_canvas(source) rec_get_canvas((source)->canvas)
#define obs_canvas_release rec_canvas_release
#define obs_scene_release rec_scene_release
#define signal_handler_signal rec_signal
#define obs_sceneitem_release rec_item_release
#define obs_sceneitem_set_visibility rec_set_visibility

/* The production adapter the Rust export calls; the helpers are static in
 * obs-scene.c.h, so it reaches the stand-ins here. */
#include "libobs/obs-scene-insert-group-fields.c.h"
#undef obs_sceneitem_set_visibility
#undef obs_sceneitem_release
#undef resize_group
#undef update_item_transform
#undef apply_group_transform
#undef remove_group_transform
#undef move_active_child
#undef obs_scene_add_internal
#undef create_id
#undef detach_sceneitem
#undef full_unlock
#undef full_lock

/* The original, which reaches them through the adapter and calls the public
 * stand-ins itself. */
#define obs_scene_insert_group oracle_obs_scene_insert_group
obs_sceneitem_t *oracle_obs_scene_insert_group(obs_scene_t *scene, const char *name, obs_sceneitem_t **items,
					       size_t count);
#include "libobs/obs-scene-insert-group.c.h"
#undef obs_scene_insert_group

typedef obs_sceneitem_t *(*insert_fn)(obs_scene_t *scene, const char *name, obs_sceneitem_t **items, size_t count);

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool skip_parent_check;
	bool skip_group_check;
	bool insert_at_end;
	bool keep_empty_group_scene;
	bool keep_canvas;
	bool lock_group_scene_first;
	bool unlock_scene_first;
	bool skip_remove_transform;
	bool detach_first_to_last;
	bool reversed_links;
	bool keep_first_prev;
	bool parent_after_move;
	bool active_child_reversed;
	bool skip_apply;
	bool resize_scene;
	bool signal_locked;
	bool signal_group_scene;
	bool release_before_signal;
	bool small_stack;
	bool return_null_when_empty;
};

static obs_sceneitem_t *mutant_body(const struct mutant_shape *m, obs_scene_t *scene, const char *name,
				    obs_sceneitem_t **items, size_t count)
{
	if (!scene)
		return NULL;

	for (size_t i = count; i > 0; i--) {
		obs_sceneitem_t *item = items[i - 1];
		if ((item->parent != scene && !m->skip_parent_check) || (item->is_group && !m->skip_group_check))
			return NULL;
	}

	obs_canvas_t *c = obs_weak_canvas_get_canvas(scene->source->canvas);
	obs_scene_t *sub_scene = obs_scene_insert_group_create_id(c, oracle_insert_group_info.id, name);
	if (!m->keep_canvas)
		obs_canvas_release(c);

	obs_sceneitem_t *last_item = items && count && !m->insert_at_end ? items[count - 1] : NULL;
	obs_sceneitem_t *item = obs_scene_insert_group_add_internal(scene, sub_scene->source, last_item, 0);

	if (!items || !count) {
		if (!m->keep_empty_group_scene)
			obs_scene_release(sub_scene);
		return m->return_null_when_empty ? NULL : item;
	}

	if (m->lock_group_scene_first) {
		obs_scene_insert_group_lock(sub_scene);
		obs_scene_insert_group_lock(scene);
	} else {
		obs_scene_insert_group_lock(scene);
		obs_scene_insert_group_lock(sub_scene);
	}
	sub_scene->first_item = m->reversed_links ? items[count - 1] : items[0];

	if (m->detach_first_to_last) {
		for (size_t i = 0; i < count; i++) {
			if (!m->skip_remove_transform)
				obs_scene_insert_group_remove_transform(item, items[i]);
			obs_scene_insert_group_detach(items[i]);
		}
	} else {
		for (size_t i = count; i > 0; i--) {
			if (!m->skip_remove_transform)
				obs_scene_insert_group_remove_transform(item, items[i - 1]);
			obs_scene_insert_group_detach(items[i - 1]);
		}
	}
	for (size_t i = 0; i < count; i++) {
		if (m->reversed_links) {
			items[i]->prev = i + 1 < count ? items[i + 1] : NULL;
			items[i]->next = i > 0 ? items[i - 1] : NULL;
		} else if (i != count - 1) {
			items[i]->next = items[i + 1];
			items[i + 1]->prev = items[i];
		} else {
			items[i]->next = NULL;
		}
		if (!m->parent_after_move)
			items[i]->parent = sub_scene;
		if (m->active_child_reversed)
			obs_scene_insert_group_move_active_child(sub_scene, scene, items[i]);
		else
			obs_scene_insert_group_move_active_child(scene, sub_scene, items[i]);
		if (m->parent_after_move)
			items[i]->parent = sub_scene;
		if (!m->skip_apply)
			obs_scene_insert_group_apply_transform(items[i], item);
	}
	if (!m->keep_first_prev && !m->reversed_links)
		items[0]->prev = NULL;
	obs_scene_insert_group_resize(item, m->resize_scene);

	struct calldata params;
	uint8_t stack[128];
	obs_scene_t *target = m->signal_group_scene ? sub_scene : scene;
	if (m->signal_locked) {
		calldata_init_fixed(&params, stack, sizeof(stack));
		calldata_set_ptr(&params, "scene", scene);
		calldata_set_ptr(&params, "item", item);
		signal_handler_signal(target->source->context.signals, "item_add", &params);
	}
	if (m->unlock_scene_first) {
		obs_scene_insert_group_unlock(scene);
		obs_scene_insert_group_unlock(sub_scene);
	} else {
		obs_scene_insert_group_unlock(sub_scene);
		obs_scene_insert_group_unlock(scene);
	}

	if (m->release_before_signal)
		obs_scene_release(sub_scene);
	if (!m->signal_locked) {
		calldata_init_fixed(&params, stack, m->small_stack ? 96 : sizeof(stack));
		calldata_set_ptr(&params, "scene", scene);
		calldata_set_ptr(&params, "item", item);
		signal_handler_signal(target->source->context.signals, "item_add", &params);
	}
	if (!m->release_before_signal)
		obs_scene_release(sub_scene);
	return item;
}

#define GI_MUTANTS 20

static const struct mutant_shape shapes[GI_MUTANTS] = {
	{.skip_parent_check = true},     {.skip_group_check = true},
	{.insert_at_end = true},         {.keep_empty_group_scene = true},
	{.keep_canvas = true},           {.lock_group_scene_first = true},
	{.unlock_scene_first = true},    {.skip_remove_transform = true},
	{.detach_first_to_last = true},  {.reversed_links = true},
	{.keep_first_prev = true},       {.parent_after_move = true},
	{.active_child_reversed = true}, {.skip_apply = true},
	{.resize_scene = true},          {.signal_locked = true},
	{.signal_group_scene = true},    {.release_before_signal = true},
	{.small_stack = true},           {.return_null_when_empty = true},
};

static GI_TLS const struct mutant_shape *current_shape;

static obs_sceneitem_t *mutant(obs_scene_t *scene, const char *name, obs_sceneitem_t **items, size_t count)
{
	return mutant_body(current_shape, scene, name, items, count);
}

#undef signal_handler_signal
#undef obs_scene_release
#undef obs_canvas_release
#undef obs_source_get_canvas
#undef obs_weak_canvas_get_canvas
#undef group_info

unsigned oracle_scene_insert_group_probe(insert_fn actual, const struct gi_script *script);
unsigned oracle_scene_insert_group_mutants(void);
unsigned oracle_scene_insert_group_mutant_probe(unsigned index, const struct gi_script *script);

/* The three items in the array's order: permutation `order` of 0, 1, 2. */
static const unsigned char permutations[6][GI_ARRAY] = {
	{0, 1, 2}, {0, 2, 1}, {1, 0, 2}, {1, 2, 0}, {2, 0, 1}, {2, 1, 0},
};

static void run(struct gi_log *log, insert_fn fn, const struct gi_script *s)
{
	/* Large, so on the heap; each run has its own (tests run in parallel). */
	struct obs_scene *scenes = calloc(GI_SCENES, sizeof(*scenes));
	struct obs_source *sources = calloc(GI_SCENES, sizeof(*sources));
	struct obs_scene_item *items = calloc(GI_ITEMS, sizeof(*items));
	if (!scenes || !sources || !items)
		abort();
	for (unsigned i = 0; i < GI_SCENES; i++) {
		scenes[i].source = &sources[i];
		sources[i].context.data = &scenes[i];
		sources[i].context.signals = (signal_handler_t *)&handlers[i];
		sources[i].canvas = (obs_weak_canvas_t *)&stand_in_weak_canvas;
	}

	struct gi_run state = {.log = log, .script = s, .scenes = scenes, .sources = sources, .items = items};
	current_run = &state;

	/* The scene: a filler before each array item, each array item in the
	 * scene or the other scene. */
	for (unsigned i = 0; i < GI_ARRAY; i++) {
		struct obs_scene_item *filler = &items[GI_ARRAY + i];
		link_after(&scenes[0], filler, last_of(&scenes[0]));
		struct obs_scene *home = (s->foreign >> i) & 1 ? &scenes[1] : &scenes[0];
		items[i].is_group = (s->groups >> i) & 1;
		link_after(home, &items[i], last_of(home));
	}

	obs_sceneitem_t *array[GI_ARRAY];
	for (unsigned i = 0; i < GI_ARRAY; i++)
		array[i] = &items[permutations[s->order % 6][i]];

	obs_sceneitem_t *result =
		fn(s->null_scene ? NULL : &scenes[0], group_name, s->null_items ? NULL : array, s->count);

	for (unsigned i = 0; i < GI_ITEMS; i++)
		record(OP_ITEM, &items[i], NULL, NULL, links(&items[i]));
	for (unsigned i = 0; i < GI_SCENES; i++)
		record(OP_FIRST, &scenes[i], scenes[i].first_item, NULL, state.depth[i]);
	record(OP_RESULT, result, NULL, NULL, 0);
	for (unsigned i = 0; i < GI_ITEMS; i++)
		log->held |= os_atomic_load_long(&items[i].ref);

	current_run = NULL;
	free(items);
	free(sources);
	free(scenes);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct gi_log *x, const struct gi_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < GI_LOG_MAX ? x->count : GI_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct gi_entry *a = &x->entries[i];
		const struct gi_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->c != b->c || a->d != b->d ||
		    a->depth != b->depth || a->name != b->name || a->cd_scene != b->cd_scene ||
		    a->cd_item != b->cd_item || a->fixed != b->fixed || a->capacity != b->capacity ||
		    a->size != b->size)
			return false;
	}
	return true;
}

static bool is_item_call(unsigned op)
{
	return op == OP_REMOVE_TRANSFORM || op == OP_DETACH || op == OP_MOVE_ACTIVE_CHILD || op == OP_APPLY_TRANSFORM;
}

/* Sorts the calls for the items, which come in one run, by kind, and drops
 * the links they saw. */
static void sort_item_calls(struct gi_log *log)
{
	static const unsigned kinds[] = {OP_REMOVE_TRANSFORM, OP_DETACH, OP_MOVE_ACTIVE_CHILD, OP_APPLY_TRANSFORM};
	struct gi_entry sorted[GI_LOG_MAX];
	unsigned count = log->count < GI_LOG_MAX ? log->count : GI_LOG_MAX;
	unsigned start = 0;
	while (start < count && !is_item_call(log->entries[start].op))
		start++;
	unsigned end = start;
	while (end < count && is_item_call(log->entries[end].op))
		end++;
	unsigned next = 0;
	for (unsigned kind = 0; kind < 4; kind++) {
		for (unsigned i = start; i < end; i++) {
			if (log->entries[i].op != kinds[kind])
				continue;
			sorted[next] = log->entries[i];
			sorted[next++].d = 0;
		}
	}
	for (unsigned i = 0; i < next; i++)
		log->entries[start + i] = sorted[i];
}

/* Drops the lock and unlock of the scene right after the signal. */
static void drop_recheck(struct gi_log *log)
{
	for (unsigned i = 0; i + 2 < log->count && i + 2 < GI_LOG_MAX; i++) {
		struct gi_entry *e = &log->entries[i];
		if (e[0].op != OP_SIGNAL || e[1].op != OP_LOCK || e[1].a != 1 || e[2].op != OP_UNLOCK || e[2].a != 1)
			continue;
		unsigned count = log->count < GI_LOG_MAX ? log->count : GI_LOG_MAX;
		memmove(&e[1], &e[3], (count - i - 3) * sizeof(*e));
		log->count -= 2;
		return;
	}
}

/* Bit 0: the logs differ; bit 1: a log overflowed; bit 2: the export kept or
 * over-released a reference to the group item or to an item of the array. */
static unsigned compare(insert_fn expected, insert_fn actual, const struct gi_script *s, bool export)
{
	struct gi_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > GI_LOG_MAX || logs[1].count > GI_LOG_MAX)
		result |= 2;
	if (export) {
		sort_item_calls(&logs[0]);
		sort_item_calls(&logs[1]);
		drop_recheck(&logs[1]);
	}
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	/* The caller's reference to an added item (#7740), which the C does not
	 * give or release. */
	if (export && (logs[1].added != logs[1].released || logs[1].held))
		result |= 4;
	free(logs);
	return result;
}

/* The original against `actual`, the Rust export. */
unsigned oracle_scene_insert_group_probe(insert_fn actual, const struct gi_script *script)
{
	return compare(oracle_obs_scene_insert_group, actual, script, true);
}

unsigned oracle_scene_insert_group_mutants(void)
{
	return GI_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_scene_insert_group_mutant_probe(unsigned index, const struct gi_script *script)
{
	if (index >= GI_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_scene_insert_group, mutant, script, false);
	current_shape = NULL;
	return result;
}
