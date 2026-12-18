/* Tier 3: the unchanged sceneitems_check2() and build_current_order_info()
 * of libobs/obs-scenes-reorder-check.c.h (#7224) as
 * oracle_scene_reorder_check(), against the Rust export
 * obs_scene_reorder_check_run(). Both run on the same real-layout scenes,
 * items and sources (a top scene and up to two group scenes) and through
 * the same recording stand-ins for full_lock() and full_unlock() (which
 * scene, and every scene's lock depth after the call); the export goes
 * through the production adapter
 * (libobs/obs-scenes-reorder-check-fields.c.h, compiled here). The original
 * calls obs_scene_item_order_reorder_check() through a stand-in that keeps
 * the current pairs it was given (as item indices) and forwards to the Rust
 * check, which the export calls directly.
 *
 * A probe first runs the original to get the scene's current pairs, builds
 * the asked-for order from them (unchanged, two entries swapped, one
 * dropped, one entry's group cleared, or one group's entries moved to the
 * end), then runs both and compares the lock logs and the answer field by
 * field. Planted mutants of the original run through the same probe. No
 * intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>

#if defined(_MSC_VER)
#define SRC_TLS __declspec(thread)
#else
#define SRC_TLS _Thread_local
#endif

#define SRC_ITEMS 6
#define SRC_SCENES 3
#define SRC_PAIRS 16
#define SRC_LOG_MAX 64
#define SRC_NONE 0xffu

enum src_op {
	OP_LOCK = 1,
	OP_UNLOCK,
	OP_CHECK,
};

/* How the probe builds the order from the current pairs. */
enum src_edit {
	EDIT_SAME = 0,
	EDIT_SWAP,
	EDIT_DROP,
	EDIT_CLEAR_GROUP,
	EDIT_GROUP_TO_END,
};

/* `struct Script` of scene_reorder_check_parity.rs. */
struct src_script {
	/* Each scene's list: item indices, SRC_NONE after the last. */
	uint8_t chains[SRC_SCENES][SRC_ITEMS];
	/* The scene a group item owns, SRC_NONE for an item that is not a
	 * group. */
	uint8_t group_of[SRC_ITEMS];
	uint8_t edit;
	uint8_t a;
	uint8_t b;
};

struct src_entry {
	int op;
	long long a;
	long long b;
};

struct src_log {
	unsigned count;
	struct src_entry entries[SRC_LOG_MAX];
};

struct src_world {
	struct obs_scene scenes[SRC_SCENES];
	struct obs_scene_item items[SRC_ITEMS];
	struct obs_source sources[SRC_ITEMS];
	unsigned depth[SRC_SCENES];
	struct src_log *log;
	/* The current pairs the original handed the check. */
	size_t captured;
	struct obs_sceneitem_order_info current[SRC_PAIRS];
};

static SRC_TLS struct src_world *current;

static void record(int op, long long a, long long b)
{
	struct src_log *log = current->log;
	if (log->count < SRC_LOG_MAX) {
		log->entries[log->count].op = op;
		log->entries[log->count].a = a;
		log->entries[log->count].b = b;
	}
	log->count++;
}

static long long scene_index(const struct obs_scene *scene)
{
	for (long long k = 0; k < SRC_SCENES; k++)
		if (scene == &current->scenes[k])
			return k;
	return scene ? -2 : -1;
}

static long long depths(void)
{
	long long d = 0;
	for (unsigned k = 0; k < SRC_SCENES; k++)
		d = d * 16 + current->depth[k];
	return d;
}

static void rec_full_lock(struct obs_scene *scene)
{
	const long long k = scene_index(scene);
	if (k >= 0)
		current->depth[k]++;
	record(OP_LOCK, k, depths());
}

static void rec_full_unlock(struct obs_scene *scene)
{
	const long long k = scene_index(scene);
	if (k >= 0 && current->depth[k])
		current->depth[k]--;
	record(OP_UNLOCK, k, depths());
}

/* The Rust check (libobs/obs-scene-item-order.h), which the export calls
 * directly. */
int obs_scene_item_order_reorder_check(const struct obs_sceneitem_order_info *current_pairs, size_t current_size,
				       const struct obs_sceneitem_order_info *order, size_t size);

static int rec_reorder_check(const struct obs_sceneitem_order_info *current_pairs, size_t current_size,
			     const struct obs_sceneitem_order_info *order, size_t size)
{
	current->captured = current_size;
	for (size_t i = 0; i < current_size && i < SRC_PAIRS; i++)
		current->current[i] = current_pairs[i];
	return obs_scene_item_order_reorder_check(current_pairs, current_size, order, size);
}

#define full_lock rec_full_lock
#define full_unlock rec_full_unlock

/* The adapter; its own static wrapper is renamed so the original's keeps
 * its name. */
#define sceneitems_check2 fields_sceneitems_check2
#include "libobs/obs-scenes-reorder-check-fields.c.h"
#undef sceneitems_check2

/* The original. */
#define obs_scene_item_order_reorder_check rec_reorder_check
#include "libobs/obs-scenes-reorder-check.c.h"

int oracle_scene_reorder_check(obs_scene_t *scene, struct obs_sceneitem_order_info *items, size_t size);
int oracle_scene_reorder_check(obs_scene_t *scene, struct obs_sceneitem_order_info *items, size_t size)
{
	return sceneitems_check2(scene, items, size);
}

/* Planted mutants of the original, each one change. */
enum mutant {
	M_NO_SUB_ITEMS,
	M_SUB_ITEMS_AT_END,
	M_NO_GROUP_FIELD,
	M_NO_LOCK,
	M_NO_UNLOCK,
	M_LOCK_TOP_SCENE,
	M_NESTED_GROUPS,
	M_GROUP_SKIPS_ITSELF,
	M_SUB_ITEMS_REVERSED,
	M_COUNT,
};

static SRC_TLS int current_mutant = -1;

#define MUT(m) (current_mutant == (m))

static void mutant_walk(obs_scene_t *scene, obs_sceneitem_t *group, struct obs_sceneitem_order_info *out, size_t *n,
			int level)
{
	obs_sceneitem_t *item = scene->first_item;
	while (item) {
		struct obs_sceneitem_order_info info = {0};
		info.group = MUT(M_NO_GROUP_FIELD) ? NULL : group;
		info.item = item;
		if (!(MUT(M_GROUP_SKIPS_ITSELF) && item->is_group) && *n < SRC_PAIRS)
			out[(*n)++] = info;

		if (item->is_group && !MUT(M_NO_SUB_ITEMS) && !MUT(M_SUB_ITEMS_AT_END) &&
		    (level == 0 || MUT(M_NESTED_GROUPS))) {
			obs_scene_t *sub_scene = item->source->context.data;
			if (!MUT(M_NO_LOCK))
				full_lock(MUT(M_LOCK_TOP_SCENE) ? scene : sub_scene);
			if (MUT(M_SUB_ITEMS_REVERSED)) {
				size_t start = *n;
				mutant_walk(sub_scene, item, out, n, level + 1);
				for (size_t i = start, j = *n; i + 1 < j; i++, j--) {
					struct obs_sceneitem_order_info t = out[i];
					out[i] = out[j - 1];
					out[j - 1] = t;
				}
			} else {
				mutant_walk(sub_scene, item, out, n, level + 1);
			}
			if (!MUT(M_NO_UNLOCK))
				full_unlock(MUT(M_LOCK_TOP_SCENE) ? scene : sub_scene);
		}

		item = item->next;
	}

	if (MUT(M_SUB_ITEMS_AT_END) && level == 0) {
		for (item = scene->first_item; item; item = item->next) {
			if (!item->is_group)
				continue;
			obs_scene_t *sub_scene = item->source->context.data;
			full_lock(sub_scene);
			for (obs_sceneitem_t *sub = sub_scene->first_item; sub; sub = sub->next) {
				struct obs_sceneitem_order_info info = {item, sub};
				if (*n < SRC_PAIRS)
					out[(*n)++] = info;
			}
			full_unlock(sub_scene);
		}
	}
}

static int mutant_entry(obs_scene_t *scene, struct obs_sceneitem_order_info *items, size_t size)
{
	struct obs_sceneitem_order_info cur[SRC_PAIRS];
	size_t n = 0;
	mutant_walk(scene, NULL, cur, &n, 0);
	return obs_scene_item_order_reorder_check(cur, n, items, size);
}

#undef MUT
#undef obs_scene_item_order_reorder_check
#undef full_unlock
#undef full_lock

typedef int (*check_fn)(obs_scene_t *scene, struct obs_sceneitem_order_info *items, size_t size);

unsigned oracle_scene_reorder_check_probe(check_fn actual, const struct src_script *script);
unsigned oracle_scene_reorder_check_mutants(void);
unsigned oracle_scene_reorder_check_mutant_probe(unsigned index, const struct src_script *script);

static void link_chain(struct src_world *w, const struct src_script *script, unsigned k)
{
	const uint8_t *chain = script->chains[k];
	struct obs_scene_item **next = &w->scenes[k].first_item;
	for (unsigned i = 0; i < SRC_ITEMS && chain[i] < SRC_ITEMS; i++) {
		struct obs_scene_item *item = &w->items[chain[i]];
		item->parent = &w->scenes[k];
		*next = item;
		next = &item->next;
	}
	*next = NULL;
}

static struct src_world *new_world(const struct src_script *script, struct src_log *log)
{
	struct src_world *w = calloc(1, sizeof(*w));
	if (!w)
		abort();
	w->log = log;
	for (unsigned k = 0; k < SRC_SCENES; k++)
		link_chain(w, script, k);
	for (unsigned i = 0; i < SRC_ITEMS; i++) {
		struct obs_scene_item *item = &w->items[i];
		item->source = &w->sources[i];
		if (script->group_of[i] < SRC_SCENES) {
			item->is_group = true;
			w->sources[i].context.data = &w->scenes[script->group_of[i]];
		}
	}
	/* As obs_scene_reorder_items2() calls it: the top scene locked. */
	w->depth[0] = 1;
	return w;
}

/* The pairs of world `from` as the same items of world `to`. */
static struct obs_sceneitem_order_info translate(const struct src_world *from, struct src_world *to,
						 struct obs_sceneitem_order_info pair)
{
	struct obs_sceneitem_order_info out = {0};
	for (unsigned i = 0; i < SRC_ITEMS; i++) {
		if (pair.group == &from->items[i])
			out.group = &to->items[i];
		if (pair.item == &from->items[i])
			out.item = &to->items[i];
	}
	return out;
}

/* The order the script asks for, from the original's current pairs, as
 * items of world `to`. */
static size_t build_order(const struct src_world *from, struct src_world *to, const struct src_script *script,
			  struct obs_sceneitem_order_info *order)
{
	size_t n = from->captured < SRC_PAIRS ? from->captured : SRC_PAIRS;
	for (size_t i = 0; i < n; i++)
		order[i] = translate(from, to, from->current[i]);
	const size_t a = script->a, b = script->b;
	switch (script->edit) {
	case EDIT_SWAP:
		if (a < n && b < n) {
			struct obs_sceneitem_order_info t = order[a];
			order[a] = order[b];
			order[b] = t;
		}
		break;
	case EDIT_DROP:
		if (a < n) {
			for (size_t i = a; i + 1 < n; i++)
				order[i] = order[i + 1];
			n--;
		}
		break;
	case EDIT_CLEAR_GROUP:
		if (a < n)
			order[a].group = NULL;
		break;
	case EDIT_GROUP_TO_END:
		if (a < n) {
			/* Entries whose group is entry a's item go last, in order. */
			struct obs_sceneitem_order_info moved[SRC_PAIRS];
			size_t kept = 0, m = 0;
			const obs_sceneitem_t *g = order[a].item;
			for (size_t i = 0; i < n; i++) {
				if (order[i].group == g)
					moved[m++] = order[i];
				else
					order[kept++] = order[i];
			}
			for (size_t i = 0; i < m; i++)
				order[kept + i] = moved[i];
		}
		break;
	default:
		break;
	}
	return n;
}

static int run(struct src_log *log, check_fn check, const struct src_script *script, const struct src_world *base)
{
	struct src_world *w = new_world(script, log);
	current = w;
	struct obs_sceneitem_order_info order[SRC_PAIRS];
	size_t n = build_order(base, w, script, order);
	int result = check(&w->scenes[0], order, n);
	record(OP_CHECK, result, (long long)n);
	record(OP_LOCK, depths(), 0);
	current = NULL;
	free(w);
	return result;
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct src_log *x, const struct src_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < SRC_LOG_MAX ? x->count : SRC_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct src_entry *a = &x->entries[i];
		const struct src_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(check_fn expected, check_fn actual, const struct src_script *script)
{
	struct src_log *logs = calloc(3, sizeof(*logs));
	if (!logs)
		abort();

	/* The original's current pairs, with an empty order. */
	struct src_world *base = new_world(script, &logs[2]);
	current = base;
	oracle_scene_reorder_check(&base->scenes[0], NULL, 0);
	current = NULL;

	run(&logs[0], expected, script, base);
	run(&logs[1], actual, script, base);
	free(base);

	unsigned result = 0;
	if (logs[0].count > SRC_LOG_MAX || logs[1].count > SRC_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

/* The original against the Rust export. */
unsigned oracle_scene_reorder_check_probe(check_fn actual, const struct src_script *script)
{
	return compare(oracle_scene_reorder_check, actual, script);
}

unsigned oracle_scene_reorder_check_mutants(void)
{
	return M_COUNT;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_scene_reorder_check_mutant_probe(unsigned index, const struct src_script *script)
{
	if (index >= M_COUNT)
		return 0;
	current_mutant = (int)index;
	unsigned result = compare(oracle_scene_reorder_check, mutant_entry, script);
	current_mutant = -1;
	return result;
}
