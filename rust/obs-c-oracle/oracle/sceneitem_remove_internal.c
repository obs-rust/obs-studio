/* Tier 3: the unchanged obs_sceneitem_remove_internal() of
 * libobs/obs-sceneitem-remove-internal.c.h (#7203) as
 * oracle_sceneitem_remove_internal(), against the Rust export
 * obs_sceneitem_remove_internal_run(). Both run on the same real-layout
 * scenes and items and through the same recording stand-ins for
 * obs_sceneitem_select() (which clears the item's selected flag and logs
 * the "item_deselect" it would send when the item was selected and has a
 * parent), obs_sceneitem_set_visibility() (which sets visible and
 * user_visible), detach_sceneitem() (the real unlink of obs-scene.c.h),
 * signal_item_remove() (which parent, which item) and
 * obs_sceneitem_set_transition() (which side, the new value); the export
 * goes through the production adapter
 * (libobs/obs-sceneitem-remove-internal-fields.c.h, compiled here). Each
 * call is logged in order with the item's whole state at it (removed,
 * selected, visible, user_visible, both transitions, parent, links, whether
 * it is listed); after the call every item's state and both scenes' lists
 * are logged. Planted mutants of the original run through the same probe.
 * No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>

#if defined(_MSC_VER)
#define SRMI_TLS __declspec(thread)
#else
#define SRMI_TLS _Thread_local
#endif

#define SRMI_ITEMS 4
#define SRMI_SCENES 2
#define SRMI_LOG_MAX 32

enum srmi_op {
	OP_SELECT = 1,
	OP_DESELECTED,
	OP_VISIBILITY,
	OP_DETACH,
	OP_SIGNAL,
	OP_TRANSITION,
	OP_ITEM,
	OP_LIST,
};

/* `struct Script` of item_remove_internal_parity.rs. */
struct srmi_script {
	/* Items in the list (1..=SRMI_ITEMS) and the one unlinked. */
	uint8_t count;
	uint8_t at;
	/* The list is a group's scene (scene 1) rather than a scene (0). */
	uint8_t group;
	/* The unlinked item's state before the call. */
	uint8_t removed;
	uint8_t selected;
	uint8_t visible;
	uint8_t show;
	uint8_t hide;
};

struct srmi_entry {
	int op;
	long long a;
	long long b;
	long long state;
};

struct srmi_log {
	unsigned count;
	struct srmi_entry entries[SRMI_LOG_MAX];
};

struct srmi_world {
	struct obs_scene scenes[SRMI_SCENES];
	struct obs_scene_item items[SRMI_ITEMS];
	/* Stand-ins for the transition sources: never dereferenced. */
	char transitions[2];
	struct srmi_log *log;
};

static SRMI_TLS struct srmi_world *current;

static long long item_index(const struct obs_scene_item *item)
{
	for (long long i = 0; i < SRMI_ITEMS; i++)
		if (item == &current->items[i])
			return i + 1;
	return item ? 9 : 0;
}

static long long scene_index(const struct obs_scene *scene)
{
	for (long long i = 0; i < SRMI_SCENES; i++)
		if (scene == &current->scenes[i])
			return i + 1;
	return scene ? 9 : 0;
}

static long long transition_index(const obs_source_t *transition)
{
	if (transition == (const obs_source_t *)(const void *)&current->transitions[0])
		return 1;
	if (transition == (const obs_source_t *)(const void *)&current->transitions[1])
		return 2;
	return transition ? 9 : 0;
}

static bool listed(const struct obs_scene_item *item)
{
	for (int s = 0; s < SRMI_SCENES; s++)
		for (const struct obs_scene_item *i = current->scenes[s].first_item; i; i = i->next)
			if (i == item)
				return true;
	return false;
}

/* Every field the unlink can touch, packed. */
static long long state(const struct obs_scene_item *item)
{
	long long s = 0;
	s |= item->removed ? 1 : 0;
	s |= item->selected ? 2 : 0;
	s |= item->visible ? 4 : 0;
	s |= item->user_visible ? 8 : 0;
	s |= listed(item) ? 16 : 0;
	s |= transition_index(item->show_transition) << 8;
	s |= transition_index(item->hide_transition) << 12;
	s |= scene_index(item->parent) << 16;
	s |= item_index(item->prev) << 20;
	s |= item_index(item->next) << 24;
	return s;
}

static void record(int op, long long a, long long b, long long st)
{
	struct srmi_log *log = current->log;
	if (log->count < SRMI_LOG_MAX) {
		log->entries[log->count].op = op;
		log->entries[log->count].a = a;
		log->entries[log->count].b = b;
		log->entries[log->count].state = st;
	}
	log->count++;
}

static void rec_select(obs_sceneitem_t *item, bool select)
{
	record(OP_SELECT, item_index(item), select, state(item));
	if (item->selected != select && item->parent) {
		item->selected = select;
		record(select ? OP_SELECT : OP_DESELECTED, scene_index(item->parent), item_index(item), state(item));
	}
}

static void rec_set_visibility(struct obs_scene_item *item, bool vis)
{
	record(OP_VISIBILITY, item_index(item), vis, state(item));
	item->visible = vis;
	item->user_visible = vis;
}

/* detach_sceneitem() as obs-scene.c.h defines it. */
static void rec_detach(struct obs_scene_item *item)
{
	record(OP_DETACH, item_index(item), 0, state(item));
	if (item->prev)
		item->prev->next = item->next;
	else
		item->parent->first_item = item->next;

	if (item->next)
		item->next->prev = item->prev;

	item->parent = NULL;
}

static void rec_signal(struct obs_scene *parent, struct obs_scene_item *item)
{
	record(OP_SIGNAL, scene_index(parent), item_index(item), state(item));
}

static void rec_set_transition(obs_sceneitem_t *item, bool show, obs_source_t *transition)
{
	record(OP_TRANSITION, item_index(item), (show ? 1 : 0) | (transition_index(transition) << 4), state(item));
	if (show)
		item->show_transition = transition;
	else
		item->hide_transition = transition;
}

#define obs_sceneitem_select rec_select
#define obs_sceneitem_set_visibility rec_set_visibility
#define detach_sceneitem rec_detach
#define signal_item_remove rec_signal
#define obs_sceneitem_set_transition rec_set_transition

/* The adapter; its own static wrapper is renamed so the original's keeps
 * its name. */
#define obs_sceneitem_remove_internal fields_remove_internal
#include "libobs/obs-sceneitem-remove-internal-fields.c.h"
#undef obs_sceneitem_remove_internal

/* The original. */
#include "libobs/obs-sceneitem-remove-internal.c.h"

void oracle_sceneitem_remove_internal(obs_sceneitem_t *item);
void oracle_sceneitem_remove_internal(obs_sceneitem_t *item)
{
	obs_sceneitem_remove_internal(item);
}

/* Planted mutants of the original, each one change. */
enum mutant {
	M_NO_REMOVED,
	M_REMOVED_AFTER_SELECT,
	M_PARENT_AFTER_DETACH,
	M_SELECT_TRUE,
	M_NO_SELECT,
	M_SELECT_AFTER_VISIBILITY,
	M_VISIBILITY_TRUE,
	M_NO_VISIBILITY,
	M_VISIBILITY_AFTER_DETACH,
	M_NO_DETACH,
	M_SIGNAL_BEFORE_DETACH,
	M_NO_SIGNAL,
	M_TRANSITIONS_BEFORE_SIGNAL,
	M_NO_HIDE_CLEAR,
	M_SHOW_CLEARED_TWICE,
	M_TRANSITION_ORDER,
	M_COUNT,
};

static SRMI_TLS int current_mutant = -1;

#define MUT(m) (current_mutant == (m))

static void mutant_entry(obs_sceneitem_t *item)
{
	obs_scene_t *parent = MUT(M_PARENT_AFTER_DETACH) ? NULL : item->parent;
	if (!MUT(M_NO_REMOVED) && !MUT(M_REMOVED_AFTER_SELECT))
		item->removed = true;

	if (!MUT(M_NO_SELECT) && !MUT(M_SELECT_AFTER_VISIBILITY))
		obs_sceneitem_select(item, MUT(M_SELECT_TRUE));
	if (MUT(M_REMOVED_AFTER_SELECT))
		item->removed = true;
	if (!MUT(M_NO_VISIBILITY) && !MUT(M_VISIBILITY_AFTER_DETACH))
		obs_sceneitem_set_visibility(item, MUT(M_VISIBILITY_TRUE));
	if (MUT(M_SELECT_AFTER_VISIBILITY))
		obs_sceneitem_select(item, false);

	if (MUT(M_SIGNAL_BEFORE_DETACH))
		signal_item_remove(parent, item);
	if (MUT(M_TRANSITIONS_BEFORE_SIGNAL)) {
		obs_sceneitem_set_transition(item, true, NULL);
		obs_sceneitem_set_transition(item, false, NULL);
	}
	if (!MUT(M_NO_DETACH))
		detach_sceneitem(item);
	if (MUT(M_PARENT_AFTER_DETACH))
		parent = item->parent;
	if (MUT(M_VISIBILITY_AFTER_DETACH))
		obs_sceneitem_set_visibility(item, false);
	if (!MUT(M_SIGNAL_BEFORE_DETACH) && !MUT(M_NO_SIGNAL))
		signal_item_remove(parent, item);

	if (MUT(M_TRANSITIONS_BEFORE_SIGNAL))
		return;
	if (MUT(M_TRANSITION_ORDER)) {
		obs_sceneitem_set_transition(item, false, NULL);
		obs_sceneitem_set_transition(item, true, NULL);
		return;
	}
	obs_sceneitem_set_transition(item, true, NULL);
	if (!MUT(M_NO_HIDE_CLEAR))
		obs_sceneitem_set_transition(item, MUT(M_SHOW_CLEARED_TWICE), NULL);
}

#undef MUT
#undef obs_sceneitem_set_transition
#undef signal_item_remove
#undef detach_sceneitem
#undef obs_sceneitem_set_visibility
#undef obs_sceneitem_select

typedef void (*unlink_fn)(obs_sceneitem_t *item);

unsigned oracle_sceneitem_remove_internal_probe(unlink_fn actual, const struct srmi_script *script);
unsigned oracle_sceneitem_remove_internal_mutants(void);
unsigned oracle_sceneitem_remove_internal_mutant_probe(unsigned index, const struct srmi_script *script);

static void run(struct srmi_log *log, unlink_fn unlink, const struct srmi_script *script)
{
	struct srmi_world *w = calloc(1, sizeof(*w));
	if (!w)
		abort();
	current = w;
	w->log = log;

	w->scenes[1].is_group = true;
	struct obs_scene *scene = &w->scenes[script->group ? 1 : 0];
	unsigned count = script->count;
	if (count < 1)
		count = 1;
	if (count > SRMI_ITEMS)
		count = SRMI_ITEMS;
	unsigned at = script->at % count;

	/* The other items: selected, visible, with transitions, so a call on
	 * the wrong item shows. */
	struct obs_scene_item *prev = NULL;
	for (unsigned i = 0; i < count; i++) {
		struct obs_scene_item *item = &w->items[i];
		item->parent = scene;
		item->prev = prev;
		if (prev)
			prev->next = item;
		else
			scene->first_item = item;
		item->selected = true;
		item->visible = true;
		item->user_visible = true;
		item->show_transition = (obs_source_t *)(void *)&w->transitions[0];
		item->hide_transition = (obs_source_t *)(void *)&w->transitions[1];
		prev = item;
	}

	struct obs_scene_item *target = &w->items[at];
	target->removed = script->removed != 0;
	target->selected = script->selected != 0;
	target->visible = script->visible != 0;
	target->user_visible = script->visible != 0;
	target->show_transition = script->show ? (obs_source_t *)(void *)&w->transitions[0] : NULL;
	target->hide_transition = script->hide ? (obs_source_t *)(void *)&w->transitions[1] : NULL;

	unlink(target);

	for (unsigned i = 0; i < SRMI_ITEMS; i++)
		record(OP_ITEM, i + 1, 0, state(&w->items[i]));
	for (unsigned s = 0; s < SRMI_SCENES; s++) {
		long long list = 0;
		unsigned n = 0;
		for (struct obs_scene_item *item = w->scenes[s].first_item; item && n < SRMI_ITEMS;
		     item = item->next, n++)
			list = list * 16 + item_index(item);
		record(OP_LIST, s + 1, list, n);
	}

	current = NULL;
	free(w);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct srmi_log *x, const struct srmi_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < SRMI_LOG_MAX ? x->count : SRMI_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct srmi_entry *a = &x->entries[i];
		const struct srmi_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->state != b->state)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(unlink_fn expected, unlink_fn actual, const struct srmi_script *script)
{
	struct srmi_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, script);
	run(&logs[1], actual, script);
	unsigned result = 0;
	if (logs[0].count > SRMI_LOG_MAX || logs[1].count > SRMI_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

/* The original against the Rust export. */
unsigned oracle_sceneitem_remove_internal_probe(unlink_fn actual, const struct srmi_script *script)
{
	return compare(oracle_sceneitem_remove_internal, actual, script);
}

unsigned oracle_sceneitem_remove_internal_mutants(void)
{
	return M_COUNT;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_sceneitem_remove_internal_mutant_probe(unsigned index, const struct srmi_script *script)
{
	if (index >= M_COUNT)
		return 0;
	current_mutant = (int)index;
	unsigned result = compare(oracle_sceneitem_remove_internal, mutant_entry, script);
	current_mutant = -1;
	return result;
}
