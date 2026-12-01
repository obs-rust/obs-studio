/* Tier 3 (#6071): the unchanged scene_enum_sources() of
 * libobs/obs-scene-enum-sources.c.h, through its wrappers
 * scene_enum_active_sources() and scene_enum_all_sources() renamed
 * oracle_scene_enum_active_sources() and oracle_scene_enum_all_sources(),
 * against the Rust exports.
 *
 * Both walk the same real-layout scene, items and sources, with the same
 * scripted callback, through the same recording stand-ins for the scene's
 * full lock, scene_transition_active(), obs_sceneitem_addref() and
 * obs_sceneitem_release(); the exports reach them through the production
 * adapter (libobs/obs-scene-enum-sources-fields.c.h, compiled here under its
 * own names, the one definition of each step in the oracle library), which
 * also reads the item links and fields and the scene's source. Each lock,
 * running check and reference is logged with its argument, the lock depth
 * and every item's references; each callback with its parent, child and
 * param. The callback can remove an item, change its active_refs, clear its
 * transitions, give it a running hide transition, stop every transition,
 * append an unlisted item or clear an item's source. After the call the log
 * gets every item's links, parent and removed flag, and the scene's first
 * item. Planted mutants of the original run through the same probe. No
 * intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define SES_TLS __declspec(thread)
#else
#define SES_TLS _Thread_local
#endif

#define SES_ITEMS 5
#define SES_TRANSITIONS 2
#define SES_ACTIONS 4
#define SES_LOG_MAX 192

enum ses_op {
	OP_LOCK = 1,
	OP_UNLOCK,
	OP_ADDREF,
	OP_RELEASE,
	OP_RUNNING,
	OP_VISIT,
	OP_ITEM,
	OP_FIRST,
};

enum ses_action {
	ACT_NONE,
	/* obs_sceneitem_remove(): marked removed, unlinked, the scene's
	 * reference dropped. Only a listed item. */
	ACT_REMOVE,
	/* active_refs to 0, or to 1. */
	ACT_DEACTIVATE,
	ACT_ACTIVATE,
	/* Both transitions to NULL. */
	ACT_CLEAR,
	/* Transition 1 as the hide transition, running. */
	ACT_RUN_HIDE,
	/* Both transitions stop running. */
	ACT_STOP,
	/* An unlisted item appended, with the scene's reference. */
	ACT_APPEND,
	/* The item's source to NULL. */
	ACT_NULL_SOURCE,
};

/* The call as the Rust test passes it. */
struct ses_script {
	/* The enum_active_sources walk, else enum_all_sources. */
	bool active;
	/* Items 0 to count - 1 start listed, in order; the rest unlisted. */
	uint8_t count;
	/* Bit i: item i starts with active_refs 1, else 0. */
	uint8_t active_mask;
	/* Bits 0 and 1: transition 0 runs video, audio; bits 2 and 3:
	 * transition 1. */
	uint8_t running;
	/* Each item's show and hide transition: 0 none, 1 or 2 transition 0
	 * or 1. */
	uint8_t show[SES_ITEMS];
	uint8_t hide[SES_ITEMS];
	/* On call v < SES_ACTIONS, action[v] on item target[v], before the
	 * callback returns. */
	uint8_t action[SES_ACTIONS];
	uint8_t target[SES_ACTIONS];
};

/* Each pointer as an index: 0 NULL, 1 the scene, 2 its source, 10 to 14 the
 * items, 20 to 24 their sources, 30 and 31 the transitions, 40 the param, 99
 * anything else. `d` a flag or an item's links; `depth` the scene's lock
 * depth and `refs` every item's references, one decimal digit each, when the
 * call starts. */
struct ses_entry {
	unsigned op;
	unsigned a;
	unsigned b;
	unsigned c;
	int64_t d;
	int depth;
	int64_t refs;
};

struct ses_log {
	unsigned count;
	struct ses_entry entries[SES_LOG_MAX];
};

struct ses_run {
	struct ses_log *log;
	const struct ses_script *script;
	struct obs_scene *scene;
	struct obs_scene_item *items;
	/* The scene's source, the items' sources, the transitions. */
	struct obs_source *sources;
	long refs[SES_ITEMS];
	int depth;
	unsigned calls;
	/* The param both sides pass. */
	int param;
};

#define SCENE_SOURCE 0
#define ITEM_SOURCE(i) (1 + (i))
#define TRANSITION(i) (1 + SES_ITEMS + (i))
#define SES_SOURCES (1 + SES_ITEMS + SES_TRANSITIONS)

static SES_TLS struct ses_run *current_run;

static unsigned which(const void *ptr)
{
	struct ses_run *run = current_run;
	if (!ptr)
		return 0;
	if (ptr == run->scene)
		return 1;
	if (ptr == &run->sources[SCENE_SOURCE])
		return 2;
	for (unsigned i = 0; i < SES_ITEMS; i++) {
		if (ptr == &run->items[i])
			return 10 + i;
		if (ptr == &run->sources[ITEM_SOURCE(i)])
			return 20 + i;
	}
	for (unsigned i = 0; i < SES_TRANSITIONS; i++) {
		if (ptr == &run->sources[TRANSITION(i)])
			return 30 + i;
	}
	if (ptr == &run->param)
		return 40;
	return 99;
}

static int item_index(const struct obs_scene_item *item)
{
	struct ses_run *run = current_run;
	for (int i = 0; i < SES_ITEMS; i++) {
		if (item == &run->items[i])
			return i;
	}
	return -1;
}

static int64_t all_refs(void)
{
	struct ses_run *run = current_run;
	int64_t refs = 0;
	for (unsigned i = 0; i < SES_ITEMS; i++)
		refs = refs * 10 + run->refs[i];
	return refs;
}

static void record(unsigned op, const void *a, const void *b, const void *c, int64_t d)
{
	struct ses_run *run = current_run;
	struct ses_log *log = run->log;
	if (log->count < SES_LOG_MAX) {
		struct ses_entry *e = &log->entries[log->count];
		memset(e, 0, sizeof(*e));
		e->op = op;
		e->a = which(a);
		e->b = which(b);
		e->c = which(c);
		e->d = d;
		e->depth = run->depth;
		e->refs = all_refs();
	}
	log->count++;
}

/* The stand-ins both sides lock, ask and reference through. */
static inline void ses_rec_lock(struct obs_scene *scene)
{
	record(OP_LOCK, scene, NULL, NULL, 0);
	if (scene == current_run->scene)
		current_run->depth++;
}

static inline void ses_rec_unlock(struct obs_scene *scene)
{
	record(OP_UNLOCK, scene, NULL, NULL, 0);
	if (scene == current_run->scene)
		current_run->depth--;
}

static inline bool ses_rec_running(obs_source_t *transition)
{
	record(OP_RUNNING, transition, NULL, NULL, 0);
	return transition && (os_atomic_load_bool(&transition->transitioning_audio) ||
			      os_atomic_load_bool(&transition->transitioning_video));
}

static void ses_rec_addref(obs_sceneitem_t *item)
{
	record(OP_ADDREF, item, NULL, NULL, 0);
	int index = item_index(item);
	if (index >= 0)
		current_run->refs[index]++;
}

static void ses_rec_release(obs_sceneitem_t *item)
{
	record(OP_RELEASE, item, NULL, NULL, 0);
	int index = item_index(item);
	if (index >= 0)
		current_run->refs[index]--;
}

/* The production adapter the Rust exports call, under its real names. */
#define full_lock ses_rec_lock
#define full_unlock ses_rec_unlock
#define scene_transition_active ses_rec_running
#define obs_sceneitem_addref ses_rec_addref
#define obs_sceneitem_release ses_rec_release
#include "libobs/obs-scene-enum-sources-fields.c.h"
#undef scene_transition_active
#undef full_unlock
#undef full_lock

/* The original, which locks through obs_scene_atomic_full_lock() and
 * obs_scene_atomic_full_unlock() and asks
 * obs_sceneitem_do_transition_running() (here the same stand-ins), and
 * references through the public calls. */
void ses_orig_lock(obs_scene_t *scene);
void ses_orig_unlock(obs_scene_t *scene);
bool ses_orig_running(obs_source_t *transition);
void ses_orig_lock(obs_scene_t *scene)
{
	ses_rec_lock(scene);
}

void ses_orig_unlock(obs_scene_t *scene)
{
	ses_rec_unlock(scene);
}

bool ses_orig_running(obs_source_t *transition)
{
	return ses_rec_running(transition);
}

#define obs_scene_atomic_full_lock ses_orig_lock
#define obs_scene_atomic_full_unlock ses_orig_unlock
#define obs_sceneitem_do_transition_running ses_orig_running
#define scene_enum_active_sources oracle_scene_enum_active_sources
#define scene_enum_all_sources oracle_scene_enum_all_sources
#include "libobs/obs-scene-enum-sources.c.h"
#undef scene_enum_all_sources
#undef scene_enum_active_sources
#undef obs_sceneitem_do_transition_running
#undef obs_scene_atomic_full_unlock
#undef obs_scene_atomic_full_lock
#undef obs_sceneitem_release
#undef obs_sceneitem_addref

typedef void (*enum_fn)(void *data, obs_source_enum_proc_t callback, void *param);

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool next_after;
	bool no_refs;
	bool release_early;
	bool hide_first;
	bool both_running;
	bool source_always;
	bool active_before;
	bool all_running_only;
	bool all_source_first;
	bool parent_item_source;
};

static SES_TLS const struct mutant_shape *current_shape;

static void mutant_body(const struct mutant_shape *m, void *data, obs_source_enum_proc_t cb, void *param, bool active)
{
	struct obs_scene *scene = data;
	struct obs_scene_item *item;
	struct obs_scene_item *next = NULL;

	ses_rec_lock(scene);
	item = scene->first_item;

	while (item) {
		if (!m->next_after)
			next = item->next;

		if (!m->no_refs)
			ses_rec_addref(item);
		if (m->release_early)
			ses_rec_release(item);

		obs_source_t *parent = m->parent_item_source ? item->source : scene->source;
		if (active) {
			bool item_active = os_atomic_load_long(&item->active_refs) > 0;
			if (m->both_running) {
				if (ses_rec_running(item->show_transition))
					cb(parent, item->show_transition, param);
				if (ses_rec_running(item->hide_transition))
					cb(parent, item->hide_transition, param);
			} else if (m->hide_first) {
				if (ses_rec_running(item->hide_transition))
					cb(parent, item->hide_transition, param);
				else if (ses_rec_running(item->show_transition))
					cb(parent, item->show_transition, param);
			} else {
				if (ses_rec_running(item->show_transition))
					cb(parent, item->show_transition, param);
				else if (ses_rec_running(item->hide_transition))
					cb(parent, item->hide_transition, param);
			}
			if (!m->active_before)
				item_active = os_atomic_load_long(&item->active_refs) > 0;
			if (m->source_always || item_active)
				cb(parent, item->source, param);
		} else {
			if (m->all_source_first)
				cb(parent, item->source, param);
			if (item->show_transition && (!m->all_running_only || ses_rec_running(item->show_transition)))
				cb(parent, item->show_transition, param);
			if (item->hide_transition && (!m->all_running_only || ses_rec_running(item->hide_transition)))
				cb(parent, item->hide_transition, param);
			if (!m->all_source_first)
				cb(parent, item->source, param);
		}

		if (!m->no_refs && !m->release_early)
			ses_rec_release(item);

		if (m->next_after)
			next = item->next;
		item = next;
	}

	ses_rec_unlock(scene);
}

#define SES_MUTANTS 10

static const struct mutant_shape shapes[SES_MUTANTS] = {
	{.next_after = true},         {.no_refs = true},          {.release_early = true},
	{.hide_first = true},         {.both_running = true},     {.source_always = true},
	{.active_before = true},      {.all_running_only = true}, {.all_source_first = true},
	{.parent_item_source = true},
};

static void mutant_active(void *data, obs_source_enum_proc_t cb, void *param)
{
	mutant_body(current_shape, data, cb, param, true);
}

static void mutant_all(void *data, obs_source_enum_proc_t cb, void *param)
{
	mutant_body(current_shape, data, cb, param, false);
}

/* The probe's scene. */
static bool listed(struct obs_scene_item *item)
{
	for (struct obs_scene_item *cur = current_run->scene->first_item; cur; cur = cur->next) {
		if (cur == item)
			return true;
	}
	return false;
}

static void unlink_item(struct obs_scene *scene, struct obs_scene_item *item)
{
	if (item->prev)
		item->prev->next = item->next;
	else
		scene->first_item = item->next;
	if (item->next)
		item->next->prev = item->prev;
	item->prev = NULL;
	item->next = NULL;
	item->parent = NULL;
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

static void set_running(struct obs_source *transition, bool video, bool audio)
{
	os_atomic_store_bool(&transition->transitioning_video, video);
	os_atomic_store_bool(&transition->transitioning_audio, audio);
}

static void act(enum ses_action action, unsigned target)
{
	struct ses_run *run = current_run;
	if (target >= SES_ITEMS)
		return;
	struct obs_scene_item *item = &run->items[target];
	switch (action) {
	case ACT_REMOVE:
		if (listed(item)) {
			item->removed = true;
			unlink_item(run->scene, item);
			run->refs[target]--;
		}
		break;
	case ACT_DEACTIVATE:
		os_atomic_set_long(&item->active_refs, 0);
		break;
	case ACT_ACTIVATE:
		os_atomic_set_long(&item->active_refs, 1);
		break;
	case ACT_CLEAR:
		item->show_transition = NULL;
		item->hide_transition = NULL;
		break;
	case ACT_RUN_HIDE:
		item->hide_transition = &run->sources[TRANSITION(1)];
		set_running(&run->sources[TRANSITION(1)], true, false);
		break;
	case ACT_STOP:
		for (unsigned i = 0; i < SES_TRANSITIONS; i++)
			set_running(&run->sources[TRANSITION(i)], false, false);
		break;
	case ACT_APPEND:
		if (!listed(item)) {
			item->removed = false;
			link_last(run->scene, item);
			run->refs[target]++;
		}
		break;
	case ACT_NULL_SOURCE:
		item->source = NULL;
		break;
	default:
		break;
	}
}

static void ses_callback_fn(obs_source_t *parent, obs_source_t *child, void *param)
{
	struct ses_run *run = current_run;
	unsigned call = run->calls++;
	record(OP_VISIT, parent, child, param, call);
	if (call < SES_ACTIONS)
		act((enum ses_action)run->script->action[call], run->script->target[call]);
}

static obs_source_t *slot(struct ses_run *run, uint8_t value)
{
	return value >= 1 && value <= SES_TRANSITIONS ? &run->sources[TRANSITION(value - 1)] : NULL;
}

/* An item's parent, links and removed flag, as one number. */
static int64_t links(const struct obs_scene_item *item)
{
	return (int64_t)which(item->parent) * 1000000 + (int64_t)which(item->prev) * 10000 +
	       (int64_t)which(item->next) * 100 + (item->removed ? 1 : 0);
}

static void run(struct ses_log *log, enum_fn fn, const struct ses_script *s)
{
	struct obs_scene *scene = calloc(1, sizeof(*scene));
	struct obs_scene_item *items = calloc(SES_ITEMS, sizeof(*items));
	struct obs_source *sources = calloc(SES_SOURCES, sizeof(*sources));
	struct ses_run *state = calloc(1, sizeof(*state));
	if (!scene || !items || !sources || !state)
		abort();
	state->log = log;
	state->script = s;
	state->scene = scene;
	state->items = items;
	state->sources = sources;
	current_run = state;

	scene->source = &sources[SCENE_SOURCE];
	unsigned count = s->count < SES_ITEMS ? s->count : SES_ITEMS;
	for (unsigned i = 0; i < SES_ITEMS; i++) {
		items[i].source = &sources[ITEM_SOURCE(i)];
		items[i].show_transition = slot(state, s->show[i]);
		items[i].hide_transition = slot(state, s->hide[i]);
		os_atomic_set_long(&items[i].active_refs, (s->active_mask >> i) & 1);
		if (i < count) {
			link_last(scene, &items[i]);
			state->refs[i] = 1;
		}
	}
	for (unsigned i = 0; i < SES_TRANSITIONS; i++)
		set_running(&sources[TRANSITION(i)], (s->running >> (2 * i)) & 1, (s->running >> (2 * i + 1)) & 1);

	fn(scene, ses_callback_fn, &state->param);

	for (unsigned i = 0; i < SES_ITEMS; i++)
		record(OP_ITEM, &items[i], NULL, NULL, links(&items[i]));
	record(OP_FIRST, scene, scene->first_item, NULL, state->depth);

	current_run = NULL;
	free(state);
	free(sources);
	free(items);
	free(scene);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct ses_log *x, const struct ses_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < SES_LOG_MAX ? x->count : SES_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct ses_entry *a = &x->entries[i];
		const struct ses_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->c != b->c || a->d != b->d ||
		    a->depth != b->depth || a->refs != b->refs)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(enum_fn expected, enum_fn actual, const struct ses_script *s)
{
	struct ses_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > SES_LOG_MAX || logs[1].count > SES_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_scene_enum_sources_probe(enum_fn active, enum_fn all, const struct ses_script *script);
unsigned oracle_scene_enum_sources_mutants(void);
unsigned oracle_scene_enum_sources_mutant_probe(unsigned index, const struct ses_script *script);

/* The original against `active` or `all`, the Rust exports, as the script's
 * walk asks. */
unsigned oracle_scene_enum_sources_probe(enum_fn active, enum_fn all, const struct ses_script *script)
{
	if (script->active)
		return compare(oracle_scene_enum_active_sources, active, script);
	return compare(oracle_scene_enum_all_sources, all, script);
}

unsigned oracle_scene_enum_sources_mutants(void)
{
	return SES_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_scene_enum_sources_mutant_probe(unsigned index, const struct ses_script *script)
{
	if (index >= SES_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = script->active ? compare(oracle_scene_enum_active_sources, mutant_active, script)
					 : compare(oracle_scene_enum_all_sources, mutant_all, script);
	current_shape = NULL;
	return result;
}
