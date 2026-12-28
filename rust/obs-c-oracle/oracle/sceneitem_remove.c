/* Tier 3: the unchanged obs_sceneitem_remove() of
 * libobs/obs-sceneitem-remove.c.h (#6039) as oracle_obs_sceneitem_remove(),
 * against the Rust export. Both run on the same real-layout item and scenes
 * and through the same recording stand-ins for full_lock(), full_unlock(),
 * obs_sceneitem_remove_internal() and obs_sceneitem_release(), the export
 * through the production adapter (libobs/obs-sceneitem-remove-fields.c.h,
 * compiled here), so each call is logged with its argument and the scene's
 * lock depth, in order. The internal-removal stand-in marks the item removed
 * and clears its parent, as detach_sceneitem() does. Planted mutants of the
 * original run through the same probe. The intentional difference is in the
 * header of item_remove_parity.rs. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <string.h>

#if defined(_MSC_VER)
#define RM_TLS __declspec(thread)
#else
#define RM_TLS _Thread_local
#endif

enum rm_op {
	OP_LOCK = 1,
	OP_INTERNAL,
	OP_UNLOCK,
	OP_RELEASE,
};

#define RM_LOG_MAX 16

/* `a`: the scene or item, as an index (1: the item, 2: the parent, 3: the
 * other scene, 0: NULL, 9: anything else); `depth`: the parent's lock depth
 * when the call starts. */
struct rm_entry {
	unsigned op;
	unsigned a;
	int depth;
};

/* The item as the Rust test passes it. */
struct rm_script {
	bool removed;
	bool null_item;
	/* The item's parent: 0 the scene, 1 the other scene (a group's). */
	uint32_t parent;
};

struct rm_log {
	unsigned count;
	struct rm_entry entries[RM_LOG_MAX];
};

struct rm_run {
	struct rm_log *log;
	struct obs_scene_item *item;
	struct obs_scene *scenes[2];
	int depth[2];
};

static RM_TLS struct rm_run *current_run;

static unsigned which(const void *ptr)
{
	struct rm_run *run = current_run;
	if (!ptr)
		return 0;
	if (ptr == run->item)
		return 1;
	if (ptr == run->scenes[0])
		return 2;
	if (ptr == run->scenes[1])
		return 3;
	return 9;
}

static int *depth_of(const void *scene)
{
	struct rm_run *run = current_run;
	if (scene == run->scenes[0])
		return &run->depth[0];
	if (scene == run->scenes[1])
		return &run->depth[1];
	return NULL;
}

static void record(unsigned op, const void *ptr)
{
	struct rm_run *run = current_run;
	if (!run)
		return;
	struct rm_log *log = run->log;
	if (log->count < RM_LOG_MAX) {
		struct rm_entry *e = &log->entries[log->count];
		e->op = op;
		e->a = which(ptr);
		e->depth = run->depth[0] * 10 + run->depth[1];
	}
	log->count++;
}

static void rec_lock(obs_scene_t *scene)
{
	record(OP_LOCK, scene);
	int *depth = current_run ? depth_of(scene) : NULL;
	if (depth)
		++*depth;
}

static void rec_unlock(obs_scene_t *scene)
{
	record(OP_UNLOCK, scene);
	int *depth = current_run ? depth_of(scene) : NULL;
	if (depth)
		--*depth;
}

static void rec_internal(obs_sceneitem_t *item)
{
	record(OP_INTERNAL, item);
	item->removed = true;
	item->parent = NULL;
}

static void rec_release(obs_sceneitem_t *item)
{
	record(OP_RELEASE, item);
}

#define full_lock rec_lock
#define full_unlock rec_unlock
#define obs_sceneitem_remove_internal rec_internal
#define obs_sceneitem_release rec_release

/* The production adapter the Rust export calls; full_lock(), full_unlock()
 * and obs_sceneitem_remove_internal() are static in obs-scene.c.h, so it
 * reaches the stand-ins here. */
#include "libobs/obs-sceneitem-remove-fields.c.h"
#undef obs_sceneitem_remove_internal
#undef full_unlock
#undef full_lock

/* The original, which reaches them through the adapter. */
#define obs_sceneitem_remove oracle_obs_sceneitem_remove
void oracle_obs_sceneitem_remove(obs_sceneitem_t *item);
#include "libobs/obs-sceneitem-remove.c.h"
#undef obs_sceneitem_remove

typedef void (*remove_fn)(obs_sceneitem_t *item);

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool skip_removed_check;
	bool skip_lock;
	bool skip_unlock;
	bool release_locked;
	bool reread_parent;
	bool release_when_removed;
	bool double_release;
	bool lock_after;
};

static void mutant_body(const struct mutant_shape *m, obs_sceneitem_t *item)
{
	if (!item)
		return;
	if (item->removed && !m->skip_removed_check) {
		if (m->release_when_removed)
			obs_sceneitem_release(item);
		return;
	}

	obs_scene_t *scene = item->parent;

	if (!m->skip_lock && !m->lock_after)
		obs_sceneitem_remove_lock(scene);
	obs_sceneitem_remove_detach(item);
	if (m->lock_after)
		obs_sceneitem_remove_lock(scene);
	if (m->release_locked)
		obs_sceneitem_release(item);
	if (!m->skip_unlock)
		obs_sceneitem_remove_unlock(m->reread_parent ? item->parent : scene);

	if (!m->release_locked)
		obs_sceneitem_release(item);
	if (m->double_release)
		obs_sceneitem_release(item);
}

#define RM_MUTANTS 8

static const struct mutant_shape shapes[RM_MUTANTS] = {
	{.skip_removed_check = true}, {.skip_lock = true},     {.skip_unlock = true},
	{.release_locked = true},     {.reread_parent = true}, {.release_when_removed = true},
	{.double_release = true},     {.lock_after = true},
};

static RM_TLS const struct mutant_shape *current_shape;

static void mutant(obs_sceneitem_t *item)
{
	mutant_body(current_shape, item);
}

#undef obs_sceneitem_release

unsigned oracle_sceneitem_remove_probe(remove_fn actual, const struct rm_script *script);
unsigned oracle_sceneitem_remove_mutants(void);
unsigned oracle_sceneitem_remove_mutant_probe(unsigned index, const struct rm_script *script);

/* Stand-in source address for the scenes' asserts: nothing dereferences it. */
static char scene_source;

static void run(struct rm_log *log, remove_fn fn, const struct rm_script *s)
{
	struct obs_scene_item item;
	struct obs_scene scenes[2];
	memset(&item, 0, sizeof(item));
	memset(scenes, 0, sizeof(scenes));
	scenes[0].source = (obs_source_t *)&scene_source;
	scenes[1].source = (obs_source_t *)&scene_source;
	item.removed = s->removed;
	item.parent = &scenes[s->parent ? 1 : 0];

	struct rm_run state = {.log = log, .item = &item, .scenes = {&scenes[0], &scenes[1]}};
	current_run = &state;
	fn(s->null_item ? NULL : &item);
	current_run = NULL;
}

/* Field by field: an entry may have padding (#6035). */
static bool logs_equal(const struct rm_log *a, const struct rm_log *b)
{
	if (a->count != b->count)
		return false;
	unsigned count = a->count < RM_LOG_MAX ? a->count : RM_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct rm_entry *x = &a->entries[i], *y = &b->entries[i];
		if (x->op != y->op || x->a != y->a || x->depth != y->depth)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(remove_fn expected, remove_fn actual, const struct rm_script *s)
{
	struct rm_log logs[2];
	memset(logs, 0, sizeof(logs));
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > RM_LOG_MAX || logs[1].count > RM_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	return result;
}

/* The original against `actual`, the Rust export. */
unsigned oracle_sceneitem_remove_probe(remove_fn actual, const struct rm_script *script)
{
	return compare(oracle_obs_sceneitem_remove, actual, script);
}

unsigned oracle_sceneitem_remove_mutants(void)
{
	return RM_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_sceneitem_remove_mutant_probe(unsigned index, const struct rm_script *script)
{
	if (index >= RM_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_sceneitem_remove, mutant, script);
	current_shape = NULL;
	return result;
}
