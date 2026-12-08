/* Tier 3: the unchanged obs_scene_reorder_items() of
 * libobs/obs-scene-reorder-items.c.h (#5703) as
 * oracle_obs_scene_reorder_items(), against the Rust export. Both run on the
 * same real-layout scene and items and through the same recording stand-ins
 * for full_lock(), full_unlock(), obs_scene_get_ref(), obs_scene_release()
 * and signal_reorder(), the export through the production adapter
 * (libobs/obs-scene-reorder-items-fields.c.h, compiled here), so each call is
 * logged with its arguments, the scene's lock depth and, for the signal, the
 * item's links. Whether the scene is dying comes from the script.
 * obs_scene_item_order_match_item() is the real (Rust) one on both sides.
 * After the call the log gets every item's links, the scene's first item,
 * lock depth and reference balance, and the result. Planted mutants of the
 * original run through the same probe. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>

#if defined(_MSC_VER)
#define RO_TLS __declspec(thread)
#else
#define RO_TLS _Thread_local
#endif

enum ro_op {
	RO_LOCK = 1,
	RO_UNLOCK,
	RO_GET_REF,
	RO_RELEASE,
	RO_SIGNAL,
	RO_ITEM,
	RO_FIRST,
	RO_RESULT,
};

#define RO_LOG_MAX 32
/* The scene's items, then one item of another scene. */
#define RO_ITEMS 5
#define RO_FOREIGN RO_ITEMS
#define RO_ORDER_MAX 7

/* Each pointer as an index: 0 NULL, 1 the scene, 10 to 15 the items (15 the
 * foreign one), 99 anything else. `d` an item's links or an answer; `depth`
 * the scene's lock depth when the call starts. */
struct ro_entry {
	unsigned op;
	unsigned a;
	int64_t d;
	int depth;
};

/* The call as the Rust test passes it. */
struct ro_script {
	bool null_scene;
	bool null_order;
	bool dying;
	/* Items in the scene, linked 0 (bottom) to count - 1. */
	uint32_t count;
	/* The size passed; the order holds `length` entries. */
	uint32_t size;
	uint32_t length;
	/* Entry i: an item index 0 to 4, 5 the foreign item, 6 NULL. */
	uint8_t item[RO_ORDER_MAX];
};

struct ro_log {
	unsigned count;
	struct ro_entry entries[RO_LOG_MAX];
};

struct ro_run {
	struct ro_log *log;
	const struct ro_script *script;
	struct obs_scene *scene;
	struct obs_scene *other;
	struct obs_scene_item *items;
	int depth;
	int refs;
};

static RO_TLS struct ro_run *current_run;

static unsigned which(const void *ptr)
{
	struct ro_run *run = current_run;
	if (!ptr)
		return 0;
	if (ptr == run->scene)
		return 1;
	for (unsigned i = 0; i <= RO_ITEMS; i++) {
		if (ptr == &run->items[i])
			return 10 + i;
	}
	return 99;
}

static void record(unsigned op, const void *a, int64_t d)
{
	struct ro_run *run = current_run;
	struct ro_log *log = run->log;
	if (log->count < RO_LOG_MAX) {
		struct ro_entry *e = &log->entries[log->count];
		e->op = op;
		e->a = which(a);
		e->d = d;
		e->depth = run->depth;
	}
	log->count++;
}

static int64_t links(const struct obs_scene_item *item)
{
	return (int64_t)which(item->prev) * 10000 + (int64_t)which(item->next) * 100 + which(item->parent);
}

static inline void rec_lock(struct obs_scene *scene)
{
	record(RO_LOCK, scene, 0);
	current_run->depth++;
}

static inline void rec_unlock(struct obs_scene *scene)
{
	record(RO_UNLOCK, scene, 0);
	current_run->depth--;
}

static obs_scene_t *rec_get_ref(obs_scene_t *scene)
{
	bool dying = current_run->script->dying;
	record(RO_GET_REF, scene, dying);
	if (dying)
		return NULL;
	current_run->refs++;
	return scene;
}

static void rec_release(obs_scene_t *scene)
{
	record(RO_RELEASE, scene, 0);
	current_run->refs--;
}

static inline void rec_signal(struct obs_scene_item *item)
{
	record(RO_SIGNAL, item, item ? links(item) : -1);
}

#define full_lock rec_lock
#define full_unlock rec_unlock
#define signal_reorder rec_signal
#define obs_scene_get_ref rec_get_ref
#define obs_scene_release rec_release

/* The production adapter the Rust export calls; the helpers are static in
 * obs-scene.c.h, so it reaches the stand-ins here. */
#include "libobs/obs-scene-reorder-items-fields.c.h"

#define obs_scene_reorder_items oracle_obs_scene_reorder_items
bool oracle_obs_scene_reorder_items(obs_scene_t *scene, obs_sceneitem_t *const *item_order, size_t item_order_size);
#include "libobs/obs-scene-reorder-items.c.h"
#undef obs_scene_reorder_items

typedef bool (*reorder_fn)(obs_scene_t *scene, obs_sceneitem_t *const *item_order, size_t item_order_size);

/* The planted mutants: each one change to the original. */
enum ro_mutant {
	MUT_SIGNAL_LOCKED,
	MUT_NO_UNLOCK_ON_REFUSAL,
	MUT_NO_RELEASE,
	MUT_ACCEPT_SAME,
	MUT_RELEASE_FIRST,
	MUT_NO_LAST_NEXT,
	MUT_SIGNAL_ENTRY_LAST,
	MUT_COUNT,
};

static RO_TLS int current_mutant;

static bool mutant(obs_scene_t *scene, obs_sceneitem_t *const *item_order, size_t item_order_size)
{
	int m = current_mutant;
	if (!scene || !item_order_size)
		return false;

	scene = obs_scene_get_ref(scene);
	if (!scene)
		return false;

	full_lock(scene);

	bool order_matches = true;
	bool match = sceneitems_match(scene, item_order, item_order_size, &order_matches);
	if (!match || (order_matches && m != MUT_ACCEPT_SAME)) {
		if (m == MUT_RELEASE_FIRST)
			obs_scene_release(scene);
		if (m != MUT_NO_UNLOCK_ON_REFUSAL)
			full_unlock(scene);
		if (m != MUT_RELEASE_FIRST)
			obs_scene_release(scene);
		return false;
	}

	scene->first_item = item_order[0];

	obs_sceneitem_t *prev = NULL;
	for (size_t i = 0; i < item_order_size; i++) {
		item_order[i]->prev = prev;
		if (m != MUT_NO_LAST_NEXT || i + 1 < item_order_size)
			item_order[i]->next = NULL;

		if (prev)
			prev->next = item_order[i];

		prev = item_order[i];
	}

	if (m == MUT_SIGNAL_LOCKED)
		signal_reorder(scene->first_item);

	full_unlock(scene);

	if (m == MUT_SIGNAL_ENTRY_LAST)
		signal_reorder(item_order[item_order_size - 1]);
	else if (m != MUT_SIGNAL_LOCKED)
		signal_reorder(scene->first_item);
	if (m != MUT_NO_RELEASE)
		obs_scene_release(scene);
	return true;
}

unsigned oracle_scene_reorder_items_probe(reorder_fn actual, const struct ro_script *script);
unsigned oracle_scene_reorder_items_mutants(void);
unsigned oracle_scene_reorder_items_mutant_probe(unsigned index, const struct ro_script *script);

static void run(struct ro_log *log, reorder_fn fn, const struct ro_script *s)
{
	/* Large, so on the heap; each run has its own (tests run in parallel). */
	struct obs_scene *scenes = calloc(2, sizeof(*scenes));
	struct obs_scene_item *items = calloc(RO_ITEMS + 1, sizeof(*items));
	obs_sceneitem_t **order = calloc(RO_ORDER_MAX, sizeof(*order));
	if (!scenes || !items || !order)
		abort();

	uint32_t count = s->count < RO_ITEMS ? s->count : RO_ITEMS;
	for (uint32_t i = 0; i < count; i++) {
		items[i].parent = &scenes[0];
		items[i].prev = i ? &items[i - 1] : NULL;
		items[i].next = i + 1 < count ? &items[i + 1] : NULL;
	}
	scenes[0].first_item = count ? &items[0] : NULL;
	items[RO_FOREIGN].parent = &scenes[1];
	scenes[1].first_item = &items[RO_FOREIGN];

	uint32_t length = s->length < RO_ORDER_MAX ? s->length : RO_ORDER_MAX;
	for (uint32_t i = 0; i < length; i++)
		order[i] = s->item[i] <= RO_FOREIGN ? &items[s->item[i]] : NULL;

	struct ro_run state = {.log = log, .script = s, .scene = &scenes[0], .other = &scenes[1], .items = items};
	current_run = &state;

	bool result = fn(s->null_scene ? NULL : &scenes[0], s->null_order ? NULL : order, s->size);

	for (unsigned i = 0; i <= RO_ITEMS; i++)
		record(RO_ITEM, &items[i], links(&items[i]));
	record(RO_FIRST, scenes[0].first_item, (int64_t)state.refs * 100 + state.depth);
	record(RO_RESULT, NULL, result);

	current_run = NULL;
	free(order);
	free(items);
	free(scenes);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct ro_log *x, const struct ro_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < RO_LOG_MAX ? x->count : RO_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct ro_entry *a = &x->entries[i];
		const struct ro_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->d != b->d || a->depth != b->depth)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ. Bit 1: the log overflowed. */
static unsigned compare(reorder_fn expected, reorder_fn actual, const struct ro_script *s)
{
	struct ro_log *x = calloc(1, sizeof(*x));
	struct ro_log *y = calloc(1, sizeof(*y));
	if (!x || !y)
		abort();
	run(x, expected, s);
	run(y, actual, s);
	unsigned result = logs_equal(x, y) ? 0 : 1;
	if (x->count > RO_LOG_MAX || y->count > RO_LOG_MAX)
		result |= 2;
	free(y);
	free(x);
	return result;
}

unsigned oracle_scene_reorder_items_probe(reorder_fn actual, const struct ro_script *script)
{
	return compare(oracle_obs_scene_reorder_items, actual, script);
}

unsigned oracle_scene_reorder_items_mutants(void)
{
	return MUT_COUNT;
}

unsigned oracle_scene_reorder_items_mutant_probe(unsigned index, const struct ro_script *script)
{
	current_mutant = (int)index;
	return compare(oracle_obs_scene_reorder_items, mutant, script);
}
