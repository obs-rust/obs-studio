/* Tier 3: the unchanged get_sceneitem_parent_group() of
 * libobs/obs-sceneitem-parent-group.c.h (#7222) as
 * oracle_sceneitem_parent_group_original(), against the Rust export
 * obs_sceneitem_parent_group_run(), which reads the same real-layout scene,
 * items and sources through the production adapter
 * (libobs/obs-sceneitem-parent-group-fields.c.h, compiled here). Both run on
 * the same fixture, so results compare as pointers; every scene, item and
 * source byte is compared before and after. Non-group items have no source,
 * so a walk that reads one crashes the probe. Planted mutants of the
 * original run through the same probe. No intentional differences. */
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define PG_TLS __declspec(thread)
#else
#define PG_TLS _Thread_local
#endif

/* The adapter; its own static wrapper is renamed so the original keeps its
 * body under the oracle's name. */
#define get_sceneitem_parent_group fields_parent_group
#include "libobs/obs-sceneitem-parent-group-fields.c.h"
#undef get_sceneitem_parent_group

/* The original. */
#define get_sceneitem_parent_group oracle_sceneitem_parent_group_original
#include "libobs/obs-sceneitem-parent-group.c.h"
#undef get_sceneitem_parent_group

#define PG_ITEMS 6
#define PG_SCENES 3
#define PG_OUTSIDE 255

/* `struct Script` of item_parent_group_parity.rs. A scene choice is 0..2 for
 * scenes[0..2] and 3 for NULL. */
struct pg_script {
	uint8_t count;
	/* The walked item: items[child_at] when below count, else `child`. */
	uint8_t child_at;
	uint8_t child_is_group;
	uint8_t child_parent;
	uint8_t is_group[PG_ITEMS];
	uint8_t sub[PG_ITEMS];
	uint8_t removed;
	uint8_t pad[3];
};

struct pg_world {
	struct obs_scene scenes[PG_SCENES];
	struct obs_scene_item items[PG_ITEMS];
	struct obs_scene_item child;
	struct obs_source sources[PG_ITEMS];
};

typedef obs_sceneitem_t *(*pg_fn)(obs_scene_t *scene, obs_sceneitem_t *group_subitem);

static obs_scene_t *pg_scene(struct pg_world *w, uint8_t choice)
{
	return choice < PG_SCENES ? &w->scenes[choice] : NULL;
}

static obs_sceneitem_t *pg_build(struct pg_world *w, const struct pg_script *s)
{
	memset(w, 0, sizeof(*w));
	unsigned count = s->count < PG_ITEMS ? s->count : PG_ITEMS;
	w->scenes[0].first_item = count ? &w->items[0] : NULL;
	for (unsigned i = 0; i < count; i++) {
		struct obs_scene_item *item = &w->items[i];
		item->ref = 17 + (long)i;
		item->parent = &w->scenes[0];
		item->next = i + 1 < count ? &w->items[i + 1] : NULL;
		item->prev = i ? &w->items[i - 1] : NULL;
		item->removed = s->removed != 0;
		item->is_group = s->is_group[i] != 0;
		if (item->is_group) {
			item->source = &w->sources[i];
			w->sources[i].context.data = pg_scene(w, s->sub[i]);
		}
	}
	obs_sceneitem_t *target = s->child_at < count ? &w->items[s->child_at] : &w->child;
	if (target == &w->child) {
		w->child.ref = 11;
		w->child.is_group = s->child_is_group != 0;
		if (w->child.is_group)
			w->child.source = &w->sources[PG_ITEMS - 1];
	}
	target->parent = pg_scene(w, s->child_parent);
	return target;
}

/* The result's index: 0..PG_ITEMS-1 for an item, PG_ITEMS for `child`, -1
 * for NULL, -2 for anything else; `changed` when a byte of the world did. */
static int pg_run(struct pg_world *w, const struct pg_script *s, pg_fn fn, bool *changed)
{
	obs_sceneitem_t *target = pg_build(w, s);
	struct pg_world *before = malloc(sizeof(*before));
	if (!before)
		abort();
	memcpy(before, w, sizeof(*before));
	obs_sceneitem_t *result = fn(&w->scenes[0], target);
	*changed = memcmp(before, w, sizeof(*before)) != 0;
	free(before);
	if (!result)
		return -1;
	if (result == &w->child)
		return PG_ITEMS;
	for (int i = 0; i < PG_ITEMS; i++)
		if (result == &w->items[i])
			return i;
	return -2;
}

static unsigned pg_compare(pg_fn expected, pg_fn actual, const struct pg_script *s, int *index)
{
	/* One world for both runs, so results compare as pointers. */
	struct pg_world *world = malloc(sizeof(*world));
	if (!world)
		abort();
	bool changed_expected, changed_actual;
	int want = pg_run(world, s, expected, &changed_expected);
	int got = pg_run(world, s, actual, &changed_actual);
	free(world);
	if (index)
		*index = want;
	unsigned result = 0;
	if (want != got)
		result |= 1;
	if (changed_expected || changed_actual)
		result |= 2;
	return result;
}

/* Planted mutants of the original, each one change. */
enum pg_mutant {
	M_NO_GROUP_CHECK,
	M_ANY_ITEM,
	M_LAST_MATCH,
	M_SKIP_FIRST,
	M_ITEM_PARENT,
	M_SKIP_REMOVED,
	M_COUNT,
};

static PG_TLS int pg_current_mutant = -1;

static obs_sceneitem_t *pg_mutant_entry(obs_scene_t *scene, obs_sceneitem_t *group_subitem)
{
	int m = pg_current_mutant;
	if (m != M_NO_GROUP_CHECK && group_subitem->is_group)
		return NULL;

	obs_sceneitem_t *found = NULL;
	obs_sceneitem_t *item = scene->first_item;
	if (m == M_SKIP_FIRST && item)
		item = item->next;
	while (item) {
		/* M_ANY_ITEM drops the group flag; a fixture non-group has no source,
		 * so it reads as a NULL context instead of crashing. */
		bool group = m == M_ANY_ITEM || item->is_group;
		void *data = item->source ? item->source->context.data : NULL;
		void *want = m == M_ITEM_PARENT ? (void *)item->parent : (void *)group_subitem->parent;
		if (group && !(m == M_SKIP_REMOVED && item->removed) && data == want) {
			if (m != M_LAST_MATCH)
				return item;
			found = item;
		}
		item = item->next;
	}

	return found;
}

unsigned oracle_sceneitem_parent_group_probe(pg_fn actual, const struct pg_script *script, int *index);
unsigned oracle_sceneitem_parent_group_mutants(void);
unsigned oracle_sceneitem_parent_group_mutant_probe(unsigned mutant, const struct pg_script *script);
size_t oracle_sceneitem_parent_group_script_size(void);

/* The original against `actual`. Bit 0: the results differ; bit 1: a byte
 * of the scene, an item or a source changed. `index` gets the original's
 * result (see pg_run()). */
unsigned oracle_sceneitem_parent_group_probe(pg_fn actual, const struct pg_script *script, int *index)
{
	return pg_compare(oracle_sceneitem_parent_group_original, actual, script, index);
}

unsigned oracle_sceneitem_parent_group_mutants(void)
{
	return M_COUNT;
}

/* The original against planted mutant `mutant`; bit 0 when it differs. */
unsigned oracle_sceneitem_parent_group_mutant_probe(unsigned mutant, const struct pg_script *script)
{
	if (mutant >= M_COUNT)
		return 0;
	pg_current_mutant = (int)mutant;
	unsigned result = pg_compare(oracle_sceneitem_parent_group_original, pg_mutant_entry, script, NULL);
	pg_current_mutant = -1;
	return result;
}

size_t oracle_sceneitem_parent_group_script_size(void)
{
	return sizeof(struct pg_script);
}
