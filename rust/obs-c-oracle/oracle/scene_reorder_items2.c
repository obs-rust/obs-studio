/* Tier 3: the unchanged obs_scene_reorder_items2() of
 * libobs/obs-scene-reorder-items2.c.h (#6064) as
 * oracle_obs_scene_reorder_items2(), against the Rust export. Both run on
 * the same real-layout scenes, sources and items and through the same
 * recording stand-ins for full_lock(), full_unlock(), obs_scene_addref(),
 * obs_scene_get_ref(), obs_scene_release(), signal_reorder(),
 * move_would_recurse(), move_active_child(), remove_group_transform(),
 * apply_group_transform(), resize_group(), sceneitems_check2(),
 * get_sceneitem_parent_group(), obs_sceneitem_move_hotkeys(),
 * obs_scene_is_group(), obs_source_get_name() and blog(), the export through
 * the production adapter (libobs/obs-scene-reorder-items2-fields.c.h,
 * compiled here), so each call is logged with its arguments, the lock
 * depths of the three scenes and the parent and links an item has when a
 * call gets it; the warning with its level and a hash of its text. The
 * recursion answers, the order check's answer and whether the scene is
 * dying come from the script; get_sceneitem_parent_group() walks the scene
 * as the real one does. obs_scene_item_order_in_group_run() is the real
 * (Rust) one on both sides. After the call the log gets every item's parent
 * and links, each scene's first item and lock depth, and the result.
 * Planted mutants of the original run through the same probe.
 *
 * Intentional difference (#7954): the links an item has when its hotkeys move
 * into a group; see drop_hotkey_links(). */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define RI_TLS __declspec(thread)
#else
#define RI_TLS _Thread_local
#endif

enum ri_op {
	OP_LOCK = 1,
	OP_UNLOCK,
	OP_ADDREF,
	OP_GET_REF,
	OP_RELEASE,
	OP_SIGNAL,
	OP_WOULD_RECURSE,
	OP_MOVE_ACTIVE_CHILD,
	OP_REMOVE_TRANSFORM,
	OP_APPLY_TRANSFORM,
	OP_RESIZE,
	OP_CHECK,
	OP_PARENT_GROUP,
	OP_MOVE_HOTKEYS,
	OP_IS_GROUP,
	OP_NAME,
	OP_LOG,
	OP_ITEM,
	OP_FIRST,
	OP_RESULT,
};

#define RI_LOG_MAX 160
#define RI_SCENES 3
#define RI_ITEMS 6
#define RI_SOURCES (RI_SCENES + RI_ITEMS)
#define RI_ORDER_MAX 8

/* Items: 0 and 1 top-level, 2 and 3 the groups of scenes 1 and 2, 4 in
 * group 2's scene (scene 1), 5 in group 3's scene (scene 2). */
#define ITEM_GROUP0 2
#define ITEM_GROUP1 3

/* Each pointer as an index: 0 NULL, 1 to 3 the scenes, 10 to 15 the items,
 * 20 to 28 the sources, 40 the order array, 99 anything else. `d` is a
 * flag, an answer or an item's links; `depth` the lock depths of the three
 * scenes, one decimal digit each, when the call starts. */
struct ri_entry {
	unsigned op;
	unsigned a;
	unsigned b;
	unsigned c;
	int64_t d;
	int depth;
};

/* The call as the Rust test passes it. */
struct ri_script {
	bool null_scene;
	bool null_order;
	/* The size passed; the order holds `length` entries. */
	uint32_t size;
	uint32_t length;
	/* Entry i: group and item, each an item index 0 to 5, or 6 for NULL. */
	uint8_t group[RI_ORDER_MAX];
	uint8_t item[RI_ORDER_MAX];
	/* Bit i: moving item i into a group would recurse. */
	uint32_t recurse;
	/* What sceneitems_check2() answers: 0 same, 1 apply, 2 invalid. */
	int32_t check;
	/* obs_scene_get_ref() answers NULL. */
	bool dying;
};

struct ri_log {
	unsigned count;
	struct ri_entry entries[RI_LOG_MAX];
};

struct ri_run {
	struct ri_log *log;
	const struct ri_script *script;
	struct obs_scene *scenes;
	struct obs_source *sources;
	struct obs_scene_item *items;
	struct obs_sceneitem_order_info *order;
	int depth[RI_SCENES];
};

static RI_TLS struct ri_run *current_run;

static unsigned which(const void *ptr)
{
	struct ri_run *run = current_run;
	if (!ptr)
		return 0;
	for (unsigned i = 0; i < RI_SCENES; i++) {
		if (ptr == &run->scenes[i])
			return 1 + i;
	}
	for (unsigned i = 0; i < RI_SOURCES; i++) {
		if (ptr == &run->sources[i])
			return 20 + i;
	}
	for (unsigned i = 0; i < RI_ITEMS; i++) {
		if (ptr == &run->items[i])
			return 10 + i;
	}
	if (ptr == run->order)
		return 40;
	return 99;
}

static int *depth_of(const struct obs_scene *scene)
{
	struct ri_run *run = current_run;
	for (unsigned i = 0; i < RI_SCENES; i++) {
		if (scene == &run->scenes[i])
			return &run->depth[i];
	}
	return NULL;
}

static int item_index(const struct obs_scene_item *item)
{
	struct ri_run *run = current_run;
	for (int i = 0; i < RI_ITEMS; i++) {
		if (item == &run->items[i])
			return i;
	}
	return -1;
}

static struct ri_entry *record(unsigned op, const void *a, const void *b, const void *c, int64_t d)
{
	struct ri_run *run = current_run;
	struct ri_log *log = run->log;
	struct ri_entry *e = NULL;
	if (log->count < RI_LOG_MAX) {
		e = &log->entries[log->count];
		memset(e, 0, sizeof(*e));
		e->op = op;
		e->a = which(a);
		e->b = which(b);
		e->c = which(c);
		e->d = d;
		e->depth = run->depth[0] * 100 + run->depth[1] * 10 + run->depth[2];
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

static inline void rec_addref(obs_scene_t *scene)
{
	record(OP_ADDREF, scene, NULL, NULL, 0);
}

static obs_scene_t *rec_get_ref(obs_scene_t *scene)
{
	record(OP_GET_REF, scene, NULL, NULL, 0);
	return current_run->script->dying ? NULL : scene;
}

static void rec_release(obs_scene_t *scene)
{
	record(OP_RELEASE, scene, NULL, NULL, 0);
}

/* signal_reorder() reads the item's parent and signals there. */
static inline void rec_signal(struct obs_scene_item *item)
{
	record(OP_SIGNAL, item, item ? item->parent : NULL, NULL, links(item));
}

static bool rec_would_recurse(obs_scene_t *to, obs_sceneitem_t *item)
{
	int index = item_index(item);
	bool answer = index >= 0 && ((current_run->script->recurse >> index) & 1);
	record(OP_WOULD_RECURSE, to, item, NULL, answer);
	return answer;
}

static void rec_move_active_child(obs_scene_t *from, obs_scene_t *to, obs_sceneitem_t *item)
{
	record(OP_MOVE_ACTIVE_CHILD, from, to, item, links(item));
}

static void rec_remove_transform(obs_sceneitem_t *group, obs_sceneitem_t *item)
{
	record(OP_REMOVE_TRANSFORM, group, item, NULL, links(item));
}

static void rec_apply_transform(obs_sceneitem_t *item, obs_sceneitem_t *group)
{
	record(OP_APPLY_TRANSFORM, item, group, NULL, links(item));
}

static void rec_resize(obs_sceneitem_t *group, bool scene_resize)
{
	record(OP_RESIZE, group, NULL, NULL, scene_resize);
}

static int rec_check(obs_scene_t *scene, struct obs_sceneitem_order_info *items, size_t size)
{
	record(OP_CHECK, scene, items, NULL, (int64_t)size);
	return current_run->script->check;
}

/* get_sceneitem_parent_group(), walk for walk. */
static obs_sceneitem_t *rec_parent_group(obs_scene_t *scene, obs_sceneitem_t *group_subitem)
{
	record(OP_PARENT_GROUP, scene, group_subitem, NULL, links(group_subitem));
	if (group_subitem->is_group)
		return NULL;

	obs_sceneitem_t *item = scene->first_item;
	while (item) {
		if (item->is_group && item->source->context.data == group_subitem->parent)
			return item;
		item = item->next;
	}
	return NULL;
}

static void rec_move_hotkeys(obs_scene_t *parent, obs_sceneitem_t *item)
{
	record(OP_MOVE_HOTKEYS, parent, item, NULL, links(item));
}

static bool rec_scene_is_group(const obs_scene_t *scene)
{
	record(OP_IS_GROUP, scene, NULL, NULL, 0);
	return scene && scene->is_group;
}

static const char *const names[RI_SOURCES] = {"S", "G0", "G1", "T0", "T1", "g0", "g1", "A0", "B0"};

static const char *rec_get_name(const obs_source_t *source)
{
	record(OP_NAME, source, NULL, NULL, 0);
	unsigned index = which(source);
	return index >= 20 && index < 20 + RI_SOURCES ? names[index - 20] : NULL;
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
	/* FNV-1a of the text. */
	uint64_t hash = 1469598103934665603ULL;
	for (const char *p = text; *p; p++)
		hash = (hash ^ (uint8_t)*p) * 1099511628211ULL;
	record(OP_LOG, NULL, NULL, NULL, (int64_t)(hash >> 1) ^ level);
}

#define full_lock rec_lock
#define full_unlock rec_unlock
#define obs_scene_addref rec_addref
#define signal_reorder rec_signal
#define move_would_recurse rec_would_recurse
#define move_active_child rec_move_active_child
#define remove_group_transform rec_remove_transform
#define apply_group_transform rec_apply_transform
#define resize_group rec_resize
#define sceneitems_check2 rec_check
#define get_sceneitem_parent_group rec_parent_group
#define obs_sceneitem_move_hotkeys rec_move_hotkeys
#define obs_scene_get_ref rec_get_ref
#define obs_scene_release rec_release
#define obs_scene_is_group rec_scene_is_group
#define obs_source_get_name rec_get_name
#define blog rec_blog

/* The production adapter the Rust export calls; the helpers are static in
 * obs-scene.c.h, so it reaches the stand-ins here. */
#include "libobs/obs-scene-reorder-items2-fields.c.h"
#undef obs_sceneitem_move_hotkeys
#undef get_sceneitem_parent_group
#undef sceneitems_check2
#undef resize_group
#undef apply_group_transform
#undef remove_group_transform
#undef move_active_child
#undef move_would_recurse
#undef signal_reorder
#undef obs_scene_addref
#undef full_unlock
#undef full_lock

/* The original, which reaches them through the adapter and calls the public
 * stand-ins itself. */
#define obs_scene_reorder_items2 oracle_obs_scene_reorder_items2
bool oracle_obs_scene_reorder_items2(obs_scene_t *scene, struct obs_sceneitem_order_info *item_order,
				     size_t item_order_size);
#include "libobs/obs-scene-reorder-items2.c.h"
#undef obs_scene_reorder_items2

typedef bool (*reorder_fn)(obs_scene_t *scene, struct obs_sceneitem_order_info *item_order, size_t item_order_size);

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool skip_recursion_check;
	bool warn_swapped;
	bool recurse_check_in_group;
	bool lock_before_ref;
	bool keep_ref_on_refuse;
	bool apply_same;
	bool skip_remove_transform;
	bool remove_transform_of_groups;
	bool keep_sub_first;
	bool sub_lock_before_addref;
	bool skip_hotkeys_in;
	bool skip_hotkeys_out;
	bool parent_before_active_child;
	bool skip_apply;
	bool resize_scene;
	bool signal_locked;
	bool release_before_signal;
	bool skip_prev_next;
	bool sub_release_before_unlock;
	bool first_item_last;
};

static bool mutant_body(const struct mutant_shape *m, obs_scene_t *scene, struct obs_sceneitem_order_info *item_order,
			size_t item_order_size)
{
	if (!scene || !item_order_size || !item_order)
		return false;

	for (size_t i = 0; i < item_order_size && !m->skip_recursion_check; i++) {
		struct obs_sceneitem_order_info *info = &item_order[i];
		if (!info->group || !info->item || !info->group->is_group)
			continue;

		obs_scene_t *sub_scene = info->group->source->context.data;
		if ((info->item->parent != sub_scene || m->recurse_check_in_group) &&
		    rec_would_recurse(sub_scene, info->item)) {
			obs_sceneitem_t *first = m->warn_swapped ? info->group : info->item;
			obs_sceneitem_t *second = m->warn_swapped ? info->item : info->group;
			rec_blog(LOG_WARNING, "Not reordering: '%s' cannot go into group '%s', which it contains",
				 rec_get_name(first->source), rec_get_name(second->source));
			return false;
		}
	}

	if (m->lock_before_ref)
		rec_lock(scene);
	scene = rec_get_ref(scene);
	if (!scene)
		return false;

	if (!m->lock_before_ref)
		rec_lock(scene);

	int check = rec_check(scene, item_order, item_order_size);
	if (check != OBS_SCENE_ITEM_ORDER_APPLY && !(m->apply_same && check == OBS_SCENE_ITEM_ORDER_SAME)) {
		rec_unlock(scene);
		if (!m->keep_ref_on_refuse)
			rec_release(scene);
		return false;
	}

	for (size_t i = 0; i < item_order_size && !m->skip_remove_transform; i++) {
		struct obs_sceneitem_order_info *info = &item_order[i];
		if (!info->item->is_group || m->remove_transform_of_groups) {
			obs_sceneitem_t *group = rec_parent_group(scene, info->item);
			rec_remove_transform(group, info->item);
		}
	}

	scene->first_item = m->first_item_last ? item_order[item_order_size - 1].item : item_order[0].item;

	obs_sceneitem_t *prev = NULL;
	for (size_t i = 0; i < item_order_size; i++) {
		struct obs_sceneitem_order_info *info = &item_order[i];
		obs_sceneitem_t *item = info->item;

		if (info->item->is_group) {
			obs_sceneitem_t *sub_prev = NULL;
			obs_scene_t *sub_scene = info->item->source->context.data;
			size_t head = i;

			if (!m->keep_sub_first)
				sub_scene->first_item = NULL;

			if (m->sub_lock_before_addref) {
				rec_lock(sub_scene);
				rec_addref(sub_scene);
			} else {
				rec_addref(sub_scene);
				rec_lock(sub_scene);
			}

			for (i++; obs_scene_item_order_in_group_run(item_order, item_order_size, head, i); i++) {
				struct obs_sceneitem_order_info *sub_info = &item_order[i];
				obs_sceneitem_t *sub_item = sub_info->item;

				if (!sub_scene->first_item)
					sub_scene->first_item = sub_item;

				if (!m->skip_hotkeys_in)
					rec_move_hotkeys(sub_scene, sub_item);

				sub_item->prev = sub_prev;
				sub_item->next = NULL;
				if (m->parent_before_active_child) {
					sub_item->parent = sub_scene;
					rec_move_active_child(sub_item->parent, sub_scene, sub_item);
				} else {
					rec_move_active_child(sub_item->parent, sub_scene, sub_item);
					sub_item->parent = sub_scene;
				}

				if (sub_prev && !m->skip_prev_next)
					sub_prev->next = sub_item;

				if (!m->skip_apply)
					rec_apply_transform(sub_info->item, sub_info->group);

				sub_prev = sub_item;
			}
			i--;

			rec_resize(info->item, m->resize_scene);
			if (m->sub_release_before_unlock) {
				rec_release(sub_scene);
				rec_unlock(sub_scene);
			} else {
				rec_unlock(sub_scene);
				rec_release(sub_scene);
			}
		}

		if (item->parent && rec_scene_is_group(item->parent) && !m->skip_hotkeys_out)
			rec_move_hotkeys(scene, item);

		item->prev = prev;
		item->next = NULL;
		rec_move_active_child(item->parent, scene, item);
		item->parent = scene;

		if (prev && !m->skip_prev_next)
			prev->next = item;

		prev = item;
	}

	if (m->signal_locked)
		rec_signal(scene->first_item);
	rec_unlock(scene);

	if (m->release_before_signal)
		rec_release(scene);
	if (!m->signal_locked)
		rec_signal(scene->first_item);
	if (!m->release_before_signal)
		rec_release(scene);
	return true;
}

#define RI_MUTANTS 20

static const struct mutant_shape shapes[RI_MUTANTS] = {
	{.skip_recursion_check = true},
	{.warn_swapped = true},
	{.recurse_check_in_group = true},
	{.lock_before_ref = true},
	{.keep_ref_on_refuse = true},
	{.apply_same = true},
	{.skip_remove_transform = true},
	{.remove_transform_of_groups = true},
	{.keep_sub_first = true},
	{.sub_lock_before_addref = true},
	{.skip_hotkeys_in = true},
	{.skip_hotkeys_out = true},
	{.parent_before_active_child = true},
	{.skip_apply = true},
	{.resize_scene = true},
	{.signal_locked = true},
	{.release_before_signal = true},
	{.skip_prev_next = true},
	{.sub_release_before_unlock = true},
	{.first_item_last = true},
};

static RI_TLS const struct mutant_shape *current_shape;

static bool mutant(obs_scene_t *scene, struct obs_sceneitem_order_info *item_order, size_t item_order_size)
{
	return mutant_body(current_shape, scene, item_order, item_order_size);
}

#undef blog
#undef obs_source_get_name
#undef obs_scene_is_group
#undef obs_scene_release
#undef obs_scene_get_ref

unsigned oracle_scene_reorder_items2_probe(reorder_fn actual, const struct ri_script *script);
unsigned oracle_scene_reorder_items2_mutants(void);
unsigned oracle_scene_reorder_items2_mutant_probe(unsigned index, const struct ri_script *script);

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

/* `untracked` is set when an item left a scene whose list generation stayed the
 * same (#7448). */
static void run(struct ri_log *log, reorder_fn fn, const struct ri_script *s, bool *untracked)
{
	/* Large, so on the heap; each run has its own (tests run in parallel). */
	struct obs_scene *scenes = calloc(RI_SCENES, sizeof(*scenes));
	struct obs_source *sources = calloc(RI_SOURCES, sizeof(*sources));
	struct obs_scene_item *items = calloc(RI_ITEMS, sizeof(*items));
	struct obs_sceneitem_order_info *order = calloc(RI_ORDER_MAX, sizeof(*order));
	if (!scenes || !sources || !items || !order)
		abort();
	for (unsigned i = 0; i < RI_SCENES; i++) {
		scenes[i].source = &sources[i];
		scenes[i].is_group = i > 0;
		sources[i].context.data = &scenes[i];
	}
	for (unsigned i = 0; i < RI_ITEMS; i++)
		items[i].source = &sources[RI_SCENES + i];
	/* The groups show their scenes' sources. */
	items[ITEM_GROUP0].is_group = true;
	items[ITEM_GROUP0].source = &sources[1];
	items[ITEM_GROUP1].is_group = true;
	items[ITEM_GROUP1].source = &sources[2];
	link_last(&scenes[0], &items[0]);
	link_last(&scenes[0], &items[1]);
	link_last(&scenes[0], &items[ITEM_GROUP0]);
	link_last(&scenes[0], &items[ITEM_GROUP1]);
	link_last(&scenes[1], &items[4]);
	link_last(&scenes[2], &items[5]);
	struct obs_scene *parents[RI_ITEMS];
	for (unsigned i = 0; i < RI_ITEMS; i++)
		parents[i] = items[i].parent;

	uint32_t length = s->length < RI_ORDER_MAX ? s->length : RI_ORDER_MAX;
	for (uint32_t i = 0; i < length; i++) {
		order[i].group = s->group[i] < RI_ITEMS ? &items[s->group[i]] : NULL;
		order[i].item = s->item[i] < RI_ITEMS ? &items[s->item[i]] : NULL;
	}

	struct ri_run state =
		{.log = log, .script = s, .scenes = scenes, .sources = sources, .items = items, .order = order};
	current_run = &state;

	bool result = fn(s->null_scene ? NULL : &scenes[0], s->null_order ? NULL : order, s->size);

	for (unsigned i = 0; i < RI_ITEMS; i++)
		record(OP_ITEM, &items[i], NULL, NULL, links(&items[i]));
	for (unsigned i = 0; i < RI_SCENES; i++)
		record(OP_FIRST, &scenes[i], scenes[i].first_item, NULL, state.depth[i]);
	record(OP_RESULT, NULL, NULL, NULL, result);

	for (unsigned i = 0; i < RI_ITEMS; i++) {
		if (items[i].parent != parents[i] && parents[i]->list_generation == 0)
			*untracked = true;
	}

	current_run = NULL;
	free(order);
	free(items);
	free(sources);
	free(scenes);
}

/* Field by field: an entry has padding (#6035). */
/* The export has given an item its new links when its hotkeys move into a
 * group, so that no walk from a hotkey handler finds the group in itself
 * (#7954); the original gives them after. Drops the links that OP_MOVE_HOTKEYS saw. */
static void drop_hotkey_links(struct ri_log *log)
{
	unsigned count = log->count < RI_LOG_MAX ? log->count : RI_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		if (log->entries[i].op == OP_MOVE_HOTKEYS)
			log->entries[i].d /= 10000;
	}
}

static bool logs_equal(const struct ri_log *x, const struct ri_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < RI_LOG_MAX ? x->count : RI_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct ri_entry *a = &x->entries[i];
		const struct ri_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->c != b->c || a->d != b->d ||
		    a->depth != b->depth)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(reorder_fn expected, reorder_fn actual, const struct ri_script *s, bool *untracked, bool export)
{
	struct ri_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	bool ignored = false;
	run(&logs[0], expected, s, &ignored);
	run(&logs[1], actual, s, untracked);
	unsigned result = 0;
	if (logs[0].count > RI_LOG_MAX || logs[1].count > RI_LOG_MAX)
		result |= 2;
	if (export) {
		drop_hotkey_links(&logs[0]);
		drop_hotkey_links(&logs[1]);
	}
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

/* The original against `actual`, the Rust export; bit 2 when the export took an
 * item out of a scene without a new list generation. */
unsigned oracle_scene_reorder_items2_probe(reorder_fn actual, const struct ri_script *script)
{
	bool untracked = false;
	unsigned result = compare(oracle_obs_scene_reorder_items2, actual, script, &untracked, true);
	return result | (untracked ? 4 : 0);
}

unsigned oracle_scene_reorder_items2_mutants(void)
{
	return RI_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_scene_reorder_items2_mutant_probe(unsigned index, const struct ri_script *script)
{
	if (index >= RI_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	bool ignored = false;
	unsigned result = compare(oracle_obs_scene_reorder_items2, mutant, script, &ignored, false);
	current_shape = NULL;
	return result;
}
