/* Tier 3: the unchanged detach_sceneitem() and attach_sceneitem() of
 * libobs/obs-scenes-item-link.c.h (#7338) as oracle_scene_item_detach() and
 * oracle_scene_item_attach(), against the Rust exports
 * obs_scene_item_detach_run() and obs_scene_item_attach_run(). Both run on
 * the same real-layout scenes and items; the exports go through the
 * production adapter (libobs/obs-scenes-item-link-fields.c.h, compiled
 * here). A script sets every item's prev, next and parent and every scene's
 * first item (any shape, an item after itself included), then runs up to
 * three detaches and attaches; every field of the world is compared after
 * each step, as an index into the world. A step that would read the parent
 * of an item with no prev and no parent (a NULL dereference in the
 * original) ends the script on both sides. Planted mutants of the originals
 * run through the same probe. No intentional differences. */
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define SIL_TLS __declspec(thread)
#else
#define SIL_TLS _Thread_local
#endif

#define SIL_SCENES 2
#define SIL_ITEMS 4
#define SIL_STEPS 3
#define SIL_NONE 0xffu
#define SIL_STRAY 0xfeu

/* `struct Script` of scene_item_link_parity.rs. */
struct sil_script {
	uint8_t first[SIL_SCENES];
	uint8_t prev[SIL_ITEMS];
	uint8_t next[SIL_ITEMS];
	uint8_t parent[SIL_ITEMS];
	uint8_t steps;
	/* 0 detach `item`, 1 attach `item` to `scene` after `after`. */
	uint8_t op[SIL_STEPS];
	uint8_t item[SIL_STEPS];
	uint8_t scene[SIL_STEPS];
	uint8_t after[SIL_STEPS];
};

struct sil_state {
	uint8_t first[SIL_SCENES];
	uint8_t prev[SIL_ITEMS];
	uint8_t next[SIL_ITEMS];
	uint8_t parent[SIL_ITEMS];
};

struct sil_world {
	struct obs_scene scenes[SIL_SCENES];
	struct obs_scene_item items[SIL_ITEMS];
};

/* The adapter; its own static wrappers are renamed so the originals keep
 * their names. */
#define detach_sceneitem fields_detach_sceneitem
#define attach_sceneitem fields_attach_sceneitem
#include "libobs/obs-scenes-item-link-fields.c.h"
#undef detach_sceneitem
#undef attach_sceneitem

/* The originals. */
#include "libobs/obs-scenes-item-link.c.h"

void oracle_scene_item_detach(struct obs_scene_item *item);
void oracle_scene_item_detach(struct obs_scene_item *item)
{
	detach_sceneitem(item);
}

void oracle_scene_item_attach(struct obs_scene *parent, struct obs_scene_item *item, struct obs_scene_item *prev);
void oracle_scene_item_attach(struct obs_scene *parent, struct obs_scene_item *item, struct obs_scene_item *prev)
{
	attach_sceneitem(parent, item, prev);
}

/* Planted mutants of the originals, each one change. */
enum mutant {
	M_DETACH_KEEPS_PARENT,
	M_DETACH_NO_NEXT_FIX,
	M_DETACH_ALWAYS_FIRST,
	M_DETACH_NEXT_TAKES_NEXT,
	M_DETACH_NO_PREV_FIX,
	M_ATTACH_NO_PREV,
	M_ATTACH_NO_PARENT,
	M_ATTACH_LINK_BEFORE_READ,
	M_ATTACH_NO_BACKLINK,
	M_ATTACH_BOTTOM_NO_FIRST,
	M_ATTACH_BOTTOM_NO_BACKLINK,
	M_COUNT,
};

static SIL_TLS int current_mutant = -1;

#define MUT(m) (current_mutant == (m))

static void mutant_detach(struct obs_scene_item *item)
{
	if (item->prev && !MUT(M_DETACH_ALWAYS_FIRST)) {
		if (!MUT(M_DETACH_NO_PREV_FIX))
			item->prev->next = item->next;
	} else {
		item->parent->first_item = item->next;
	}

	if (item->next && !MUT(M_DETACH_NO_NEXT_FIX))
		item->next->prev = MUT(M_DETACH_NEXT_TAKES_NEXT) ? item->next : item->prev;

	if (!MUT(M_DETACH_KEEPS_PARENT))
		item->parent = NULL;
}

static void mutant_attach(struct obs_scene *parent, struct obs_scene_item *item, struct obs_scene_item *prev)
{
	if (!MUT(M_ATTACH_NO_PREV))
		item->prev = prev;
	if (!MUT(M_ATTACH_NO_PARENT))
		item->parent = parent;

	if (prev) {
		if (MUT(M_ATTACH_LINK_BEFORE_READ)) {
			struct obs_scene_item *old = prev->next;
			prev->next = item;
			item->next = prev->next;
			if (old)
				old->prev = item;
			return;
		}
		item->next = prev->next;
		if (prev->next && !MUT(M_ATTACH_NO_BACKLINK))
			prev->next->prev = item;
		prev->next = item;
	} else {
		item->next = parent->first_item;
		if (parent->first_item && !MUT(M_ATTACH_BOTTOM_NO_BACKLINK))
			parent->first_item->prev = item;
		if (!MUT(M_ATTACH_BOTTOM_NO_FIRST))
			parent->first_item = item;
	}
}

#undef MUT

typedef void (*detach_fn)(struct obs_scene_item *item);
typedef void (*attach_fn)(struct obs_scene *parent, struct obs_scene_item *item, struct obs_scene_item *prev);

unsigned oracle_scene_item_link_probe(detach_fn detach, attach_fn attach, const struct sil_script *script);
unsigned oracle_scene_item_link_mutants(void);
unsigned oracle_scene_item_link_mutant_probe(unsigned index, const struct sil_script *script);

static struct obs_scene_item *pick_item(struct sil_world *w, uint8_t index)
{
	return index < SIL_ITEMS ? &w->items[index] : NULL;
}

static struct obs_scene *pick_scene(struct sil_world *w, uint8_t index)
{
	return index < SIL_SCENES ? &w->scenes[index] : NULL;
}

static uint8_t item_index(const struct sil_world *w, const struct obs_scene_item *item)
{
	if (!item)
		return SIL_NONE;
	for (uint8_t k = 0; k < SIL_ITEMS; k++)
		if (item == &w->items[k])
			return k;
	return SIL_STRAY;
}

static uint8_t scene_index(const struct sil_world *w, const struct obs_scene *scene)
{
	if (!scene)
		return SIL_NONE;
	for (uint8_t k = 0; k < SIL_SCENES; k++)
		if (scene == &w->scenes[k])
			return k;
	return SIL_STRAY;
}

static void snapshot(const struct sil_world *w, struct sil_state *s)
{
	for (unsigned k = 0; k < SIL_SCENES; k++)
		s->first[k] = item_index(w, w->scenes[k].first_item);
	for (unsigned k = 0; k < SIL_ITEMS; k++) {
		s->prev[k] = item_index(w, w->items[k].prev);
		s->next[k] = item_index(w, w->items[k].next);
		s->parent[k] = scene_index(w, w->items[k].parent);
	}
}

static bool states_equal(const struct sil_state *x, const struct sil_state *y)
{
	for (unsigned k = 0; k < SIL_SCENES; k++)
		if (x->first[k] != y->first[k])
			return false;
	for (unsigned k = 0; k < SIL_ITEMS; k++)
		if (x->prev[k] != y->prev[k] || x->next[k] != y->next[k] || x->parent[k] != y->parent[k])
			return false;
	return true;
}

/* Runs the script, a snapshot after each step; returns the steps run.
 * `untracked` is set when an item left a scene whose list generation stayed
 * the same (#7448). */
static unsigned run(struct sil_state *states, detach_fn detach, attach_fn attach, const struct sil_script *script,
		    bool *untracked)
{
	struct sil_world *w = calloc(1, sizeof(*w));
	if (!w)
		abort();
	for (unsigned k = 0; k < SIL_SCENES; k++)
		w->scenes[k].first_item = pick_item(w, script->first[k]);
	for (unsigned k = 0; k < SIL_ITEMS; k++) {
		w->items[k].prev = pick_item(w, script->prev[k]);
		w->items[k].next = pick_item(w, script->next[k]);
		w->items[k].parent = pick_scene(w, script->parent[k]);
	}

	unsigned steps = script->steps < SIL_STEPS ? script->steps : SIL_STEPS;
	unsigned done = 0;
	for (; done < steps; done++) {
		struct obs_scene_item *item = pick_item(w, script->item[done] % SIL_ITEMS);
		struct obs_scene *left = item->parent;
		long generation = left ? left->list_generation : 0;
		if (script->op[done] == 0) {
			if (!item->prev && !item->parent)
				break;
			detach(item);
		} else {
			struct obs_scene *scene = pick_scene(w, script->scene[done] % SIL_SCENES);
			attach(scene, item, pick_item(w, script->after[done]));
		}
		if (left && left != item->parent && left->list_generation == generation)
			*untracked = true;
		snapshot(w, &states[done]);
	}
	free(w);
	return done;
}

/* 1 when the runs differ. */
static unsigned compare(detach_fn detach, attach_fn attach, const struct sil_script *script, bool *untracked)
{
	struct sil_state expected[SIL_STEPS];
	struct sil_state actual[SIL_STEPS];
	memset(expected, 0, sizeof(expected));
	memset(actual, 0, sizeof(actual));

	bool ignored = false;
	unsigned a = run(expected, oracle_scene_item_detach, oracle_scene_item_attach, script, &ignored);
	unsigned b = run(actual, detach, attach, script, untracked);
	if (a != b)
		return 1;
	for (unsigned k = 0; k < a; k++)
		if (!states_equal(&expected[k], &actual[k]))
			return 1;
	return 0;
}

/* The originals against the Rust exports; bit 1 when the exports took an item
 * out of a scene without a new list generation. */
unsigned oracle_scene_item_link_probe(detach_fn detach, attach_fn attach, const struct sil_script *script)
{
	bool untracked = false;
	unsigned result = compare(detach, attach, script, &untracked);
	return result | (untracked ? 2 : 0);
}

unsigned oracle_scene_item_link_mutants(void)
{
	return M_COUNT;
}

/* The originals against planted mutant `index`; 1 when it differs. */
unsigned oracle_scene_item_link_mutant_probe(unsigned index, const struct sil_script *script)
{
	if (index >= M_COUNT)
		return 0;
	current_mutant = (int)index;
	bool ignored = false;
	unsigned result = compare(mutant_detach, mutant_attach, script, &ignored);
	current_mutant = -1;
	return result;
}
