/* Tier 3: the unchanged obs_sceneitem_group_ungroup() and
 * obs_sceneitem_group_ungroup2() of libobs/obs-sceneitem-group-ungroup.c.h
 * (#6053) as oracle_obs_sceneitem_group_ungroup() and
 * oracle_obs_sceneitem_group_ungroup2(), against the Rust exports. Both run
 * on the same real-layout group item, items and scenes and through the same
 * recording stand-ins for full_lock(), full_unlock(), signal_item_remove(),
 * remove_group_transform(), obs_scene_add_internal(), duplicate_item_data(),
 * apply_group_transform(), detach_sceneitem(), signal_refresh() and
 * obs_sceneitem_release(), the exports through the production adapter
 * (libobs/obs-sceneitem-group-ungroup-fields.c.h, compiled here), so each
 * call is logged with its arguments and both scenes' lock depths, in order.
 * The add stand-in hands out new items (or NULL, as the script says), and the
 * detach stand-in clears the parent, as detach_sceneitem() does. The item
 * check of ungroup2 is the Rust obs_scene_item_order_item_attached() for both
 * (the C one reads through a NULL or detached item, the intentional
 * difference of obs-scene-item-order.c.h). Planted mutants of the original
 * run through the same probe. The intentional differences (the header of
 * item_ungroup_parity.rs): a new item comes with a reference, whose releases
 * are counted here, not logged; an add that gives NULL and a group in no
 * scene are left out by the test. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define UG_TLS __declspec(thread)
#else
#define UG_TLS _Thread_local
#endif

enum ug_op {
	OP_SIGNAL_REMOVE = 1,
	OP_LOCK,
	OP_UNLOCK,
	OP_REMOVE_TRANSFORM,
	OP_ADD,
	OP_COPY,
	OP_APPLY_TRANSFORM,
	OP_DETACH,
	OP_RELEASE,
	OP_REFRESH,
};

#define UG_INNER_MAX 3
#define UG_LOG_MAX 48

/* Each pointer argument as an index: 0 NULL, 1 the group item, 2.. the
 * group's items, 10.. the added items, 20 the scene, 21 the group's scene,
 * 30.. the items' sources, 99 anything else; `c`/`d` also carry the add's id
 * and the copy's two flags. `depth`: the scene's lock depth * 10 + the
 * group scene's when the call starts. */
struct ug_entry {
	unsigned op;
	unsigned a;
	unsigned b;
	unsigned c;
	long long d;
	int depth;
};

/* The call as the Rust test passes it. */
struct ug_script {
	/* 0 obs_sceneitem_group_ungroup(), 1 obs_sceneitem_group_ungroup2(). */
	uint32_t entry;
	bool signal;
	bool null_item;
	bool is_group;
	bool has_parent;
	/* The group's items. */
	uint32_t count;
	/* Bit i: the i-th add gives NULL. */
	uint32_t add_null;
};

struct ug_log {
	unsigned count;
	struct ug_entry entries[UG_LOG_MAX];
	/* Items the add gave, and releases of them; only the exports release. */
	unsigned added;
	unsigned released;
	/* References of the group and its items that are left. */
	long held;
};

struct ug_run {
	struct ug_log *log;
	const struct ug_script *script;
	struct obs_scene_item *group;
	struct obs_scene_item *inner;
	struct obs_scene_item *added;
	unsigned adds;
	struct obs_scene *scenes[2];
	char *sources;
	int depth[2];
};

static UG_TLS struct ug_run *current_run;

static unsigned which(const void *ptr)
{
	struct ug_run *run = current_run;
	if (!ptr)
		return 0;
	if (ptr == run->group)
		return 1;
	for (unsigned i = 0; i < UG_INNER_MAX; i++) {
		if (ptr == &run->inner[i])
			return 2 + i;
		if (ptr == &run->added[i])
			return 10 + i;
		if (ptr == &run->sources[i])
			return 30 + i;
	}
	if (ptr == run->scenes[0])
		return 20;
	if (ptr == run->scenes[1])
		return 21;
	return 99;
}

static int *depth_of(const void *scene)
{
	struct ug_run *run = current_run;
	if (scene == run->scenes[0])
		return &run->depth[0];
	if (scene == run->scenes[1])
		return &run->depth[1];
	return NULL;
}

static void record(unsigned op, const void *a, const void *b, unsigned c, long long d)
{
	struct ug_run *run = current_run;
	if (!run)
		return;
	struct ug_log *log = run->log;
	if (log->count < UG_LOG_MAX) {
		struct ug_entry *e = &log->entries[log->count];
		e->op = op;
		e->a = which(a);
		e->b = which(b);
		e->c = c;
		e->d = d;
		e->depth = run->depth[0] * 10 + run->depth[1];
	}
	log->count++;
}

static void rec_signal_remove(obs_scene_t *scene, obs_sceneitem_t *item)
{
	record(OP_SIGNAL_REMOVE, scene, item, 0, 0);
}

static void rec_lock(obs_scene_t *scene)
{
	record(OP_LOCK, scene, NULL, 0, 0);
	int *depth = current_run ? depth_of(scene) : NULL;
	if (depth)
		++*depth;
}

static void rec_unlock(obs_scene_t *scene)
{
	record(OP_UNLOCK, scene, NULL, 0, 0);
	int *depth = current_run ? depth_of(scene) : NULL;
	if (depth)
		--*depth;
}

static void rec_remove_transform(obs_sceneitem_t *group, obs_sceneitem_t *item)
{
	record(OP_REMOVE_TRANSFORM, group, item, 0, 0);
}

static obs_sceneitem_t *rec_add(obs_scene_t *scene, obs_source_t *source, obs_sceneitem_t *insert_after, int64_t id)
{
	struct ug_run *run = current_run;
	record(OP_ADD, scene, source, which(insert_after), (long long)id);
	if (!run || run->adds >= UG_INNER_MAX)
		return NULL;
	unsigned index = run->adds++;
	if (run->script->add_null & (1u << index))
		return NULL;
	run->log->added++;
	/* In the scene, as after a real add: the export looks (#7814). */
	run->added[index].parent = scene;
	return &run->added[index];
}

static void rec_copy(obs_sceneitem_t *dst, obs_sceneitem_t *src, bool defer_texture_update, bool duplicate_hotkeys)
{
	record(OP_COPY, dst, src, defer_texture_update, duplicate_hotkeys);
}

static void rec_apply_transform(obs_sceneitem_t *item, obs_sceneitem_t *group)
{
	record(OP_APPLY_TRANSFORM, item, group, 0, 0);
}

static void rec_detach(obs_sceneitem_t *item)
{
	record(OP_DETACH, item, NULL, 0, 0);
	item->parent = NULL;
}

static void rec_release(obs_sceneitem_t *item)
{
	struct ug_run *run = current_run;
	for (unsigned i = 0; run && i < UG_INNER_MAX; i++) {
		if (item == &run->added[i]) {
			run->log->released++;
			return;
		}
	}
	/* A reference the export took itself (#7852): the items start with a
	 * count of 0, and the original takes none. */
	if (item->ref > 0) {
		item->ref--;
		return;
	}
	record(OP_RELEASE, item, NULL, 0, 0);
}

static void rec_refresh(obs_scene_t *scene)
{
	record(OP_REFRESH, scene, NULL, 0, 0);
}

#define signal_item_remove rec_signal_remove
#define full_lock rec_lock
#define full_unlock rec_unlock
#define remove_group_transform rec_remove_transform
#define obs_scene_add_internal rec_add
#define duplicate_item_data rec_copy
#define apply_group_transform rec_apply_transform
#define detach_sceneitem rec_detach
#define signal_refresh rec_refresh
#define obs_sceneitem_release rec_release

/* The production adapter the Rust exports call; the helpers are static in
 * obs-scene.c.h, so it reaches the stand-ins here. */
#include "libobs/obs-sceneitem-group-ungroup-fields.c.h"
#undef signal_refresh
#undef detach_sceneitem
#undef apply_group_transform
#undef duplicate_item_data
#undef obs_scene_add_internal
#undef remove_group_transform
#undef full_unlock
#undef full_lock
#undef signal_item_remove

/* The originals, which reach them through the adapter. */
#define obs_sceneitem_group_ungroup oracle_obs_sceneitem_group_ungroup
#define obs_sceneitem_group_ungroup2 oracle_obs_sceneitem_group_ungroup2
void oracle_obs_sceneitem_group_ungroup(obs_sceneitem_t *item);
void oracle_obs_sceneitem_group_ungroup2(obs_sceneitem_t *item, bool signal);
#include "libobs/obs-sceneitem-group-ungroup.c.h"
#undef obs_sceneitem_group_ungroup2
#undef obs_sceneitem_group_ungroup

typedef void (*ungroup_fn)(obs_sceneitem_t *item);
typedef void (*ungroup2_fn)(obs_sceneitem_t *item, bool signal);

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool skip_group_check;
	bool signal_locked;
	bool skip_subscene_lock;
	bool unlock_scene_first;
	bool keep_insert_after;
	bool apply_before_copy;
	bool skip_remove_transform;
	bool copy_without_defer;
	bool release_locked;
	bool detach_unlocked;
	bool refresh_always;
	bool refresh_first;
	bool refresh_group_scene;
	bool stop_after_first;
};

static void mutant_ungroup_body(const struct mutant_shape *m, obs_sceneitem_t *item)
{
	if (!item || (!item->is_group && !m->skip_group_check))
		return;

	obs_scene_t *scene = item->parent;
	obs_scene_t *subscene = item->source->context.data;
	obs_sceneitem_t *insert_after = item;

	if (!m->signal_locked)
		obs_sceneitem_group_ungroup_signal_remove(scene, item);
	obs_sceneitem_group_ungroup_lock(scene);
	if (m->signal_locked)
		obs_sceneitem_group_ungroup_signal_remove(scene, item);

	if (!m->skip_subscene_lock)
		obs_sceneitem_group_ungroup_lock(subscene);
	obs_sceneitem_t *last = subscene->first_item;
	while (last) {
		if (!m->skip_remove_transform)
			obs_sceneitem_group_ungroup_remove_transform(item, last);
		obs_sceneitem_t *dst = obs_sceneitem_group_ungroup_add(scene, last->source, insert_after, 0);
		if (m->apply_before_copy)
			obs_sceneitem_group_ungroup_apply_transform(last, item);
		obs_sceneitem_group_ungroup_copy(dst, last, !m->copy_without_defer, true);
		if (!m->apply_before_copy)
			obs_sceneitem_group_ungroup_apply_transform(last, item);
		if (!last->next || m->stop_after_first)
			break;
		if (!m->keep_insert_after)
			insert_after = dst;
		last = last->next;
	}
	if (m->unlock_scene_first) {
		obs_sceneitem_group_ungroup_unlock(scene);
		if (!m->skip_subscene_lock)
			obs_sceneitem_group_ungroup_unlock(subscene);
	} else if (!m->skip_subscene_lock) {
		obs_sceneitem_group_ungroup_unlock(subscene);
	}

	if (m->detach_unlocked && !m->unlock_scene_first)
		obs_sceneitem_group_ungroup_unlock(scene);
	obs_sceneitem_group_ungroup_detach(item);
	if (m->release_locked)
		obs_sceneitem_release(item);
	if (!m->detach_unlocked && !m->unlock_scene_first)
		obs_sceneitem_group_ungroup_unlock(scene);

	if (!m->release_locked)
		obs_sceneitem_release(item);
}

static void mutant_ungroup2_body(const struct mutant_shape *m, obs_sceneitem_t *item, bool signal)
{
	if (!obs_scene_item_order_item_attached(item != NULL, item && item->parent))
		return;

	obs_scene_t *scene = item->parent;
	obs_scene_t *refreshed = m->refresh_group_scene ? item->source->context.data : scene;
	if (m->refresh_first && signal)
		obs_sceneitem_group_ungroup_refresh(refreshed);
	mutant_ungroup_body(m, item);
	if ((signal || m->refresh_always) && !m->refresh_first)
		obs_sceneitem_group_ungroup_refresh(refreshed);
}

#define UG_MUTANTS 14

static const struct mutant_shape shapes[UG_MUTANTS] = {
	{.skip_group_check = true},      {.signal_locked = true},      {.skip_subscene_lock = true},
	{.unlock_scene_first = true},    {.keep_insert_after = true},  {.apply_before_copy = true},
	{.skip_remove_transform = true}, {.copy_without_defer = true}, {.release_locked = true},
	{.detach_unlocked = true},       {.refresh_always = true},     {.refresh_first = true},
	{.refresh_group_scene = true},   {.stop_after_first = true},
};

static UG_TLS const struct mutant_shape *current_shape;

static void mutant_ungroup(obs_sceneitem_t *item)
{
	mutant_ungroup_body(current_shape, item);
}

static void mutant_ungroup2(obs_sceneitem_t *item, bool signal)
{
	mutant_ungroup2_body(current_shape, item, signal);
}

#undef obs_sceneitem_release

unsigned oracle_sceneitem_group_ungroup_probe(ungroup_fn actual, ungroup2_fn actual2, const struct ug_script *script);
unsigned oracle_sceneitem_group_ungroup_mutants(void);
unsigned oracle_sceneitem_group_ungroup_mutant_probe(unsigned index, const struct ug_script *script);

static void run(struct ug_log *log, ungroup_fn fn, ungroup2_fn fn2, const struct ug_script *s)
{
	struct obs_scene_item group;
	struct obs_scene_item inner[UG_INNER_MAX];
	struct obs_scene_item added[UG_INNER_MAX];
	struct obs_scene scenes[2];
	char sources[UG_INNER_MAX];
	/* Large, so on the heap; each run has its own (tests run in parallel). */
	struct obs_source *group_source = calloc(1, sizeof(*group_source));
	if (!group_source)
		abort();
	memset(&group, 0, sizeof(group));
	memset(inner, 0, sizeof(inner));
	memset(added, 0, sizeof(added));
	memset(scenes, 0, sizeof(scenes));

	group_source->context.data = &scenes[1];
	group.source = group_source;
	group.is_group = s->is_group;
	group.parent = s->has_parent ? &scenes[0] : NULL;
	scenes[0].first_item = &group;
	unsigned count = s->count < UG_INNER_MAX ? s->count : UG_INNER_MAX;
	for (unsigned i = 0; i < count; i++) {
		inner[i].parent = &scenes[1];
		inner[i].source = (obs_source_t *)(void *)&sources[i];
		inner[i].prev = i ? &inner[i - 1] : NULL;
		inner[i].next = i + 1 < count ? &inner[i + 1] : NULL;
	}
	scenes[1].first_item = count ? &inner[0] : NULL;

	struct ug_run state = {
		.log = log,
		.script = s,
		.group = &group,
		.inner = inner,
		.added = added,
		.scenes = {&scenes[0], &scenes[1]},
		.sources = sources,
	};
	current_run = &state;
	obs_sceneitem_t *item = s->null_item ? NULL : &group;
	if (s->entry)
		fn2(item, s->signal);
	else
		fn(item);
	current_run = NULL;
	log->held = group.ref;
	for (unsigned i = 0; i < UG_INNER_MAX; i++)
		log->held += inner[i].ref;
	free(group_source);
}

/* Field by field: an entry may have padding (#6035). */
static bool logs_equal(const struct ug_log *a, const struct ug_log *b)
{
	if (a->count != b->count)
		return false;
	unsigned count = a->count < UG_LOG_MAX ? a->count : UG_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct ug_entry *x = &a->entries[i], *y = &b->entries[i];
		if (x->op != y->op || x->a != y->a || x->b != y->b || x->c != y->c || x->d != y->d ||
		    x->depth != y->depth)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed; bit 2: an export kept or
 * over-released a reference. */
static unsigned compare(ungroup_fn expected, ungroup2_fn expected2, ungroup_fn actual, ungroup2_fn actual2,
			const struct ug_script *s, bool exports)
{
	struct ug_log logs[2];
	memset(logs, 0, sizeof(logs));
	run(&logs[0], expected, expected2, s);
	run(&logs[1], actual, actual2, s);
	unsigned result = 0;
	if (logs[0].count > UG_LOG_MAX || logs[1].count > UG_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	/* The caller's reference to an added item (#7740), which the C does not
	 * give or release. */
	if (exports && (logs[1].added != logs[1].released || logs[1].held != 0))
		result |= 4;
	return result;
}

/* The originals against `actual` and `actual2`, the Rust exports. */
unsigned oracle_sceneitem_group_ungroup_probe(ungroup_fn actual, ungroup2_fn actual2, const struct ug_script *script)
{
	return compare(oracle_obs_sceneitem_group_ungroup, oracle_obs_sceneitem_group_ungroup2, actual, actual2, script,
		       true);
}

unsigned oracle_sceneitem_group_ungroup_mutants(void)
{
	return UG_MUTANTS;
}

/* The originals against planted mutant `index`; 1 when it differs. */
unsigned oracle_sceneitem_group_ungroup_mutant_probe(unsigned index, const struct ug_script *script)
{
	if (index >= UG_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_sceneitem_group_ungroup, oracle_obs_sceneitem_group_ungroup2,
				  mutant_ungroup, mutant_ungroup2, script, false);
	current_shape = NULL;
	return result;
}
