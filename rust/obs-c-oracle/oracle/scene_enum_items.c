/* The oracle library's one definition of each scene and item step the Rust
 * obs_scene_enum_items() asks of libobs (oracle/scene_enum_items.h), and the
 * enumeration's own Tier 3 probe.
 *
 * Every step goes to the probe running on this thread: the canvas-move probe
 * (oracle/canvas_move.c), the group-enumeration probe
 * (oracle/scene_group_enum.c) or the probe below. Outside a probe the scene
 * is empty and nothing is locked or referenced.
 *
 * Tier 3 (#6066): the unchanged obs_scene_enum_items() of
 * libobs/obs-scene-enum-items.c.h as oracle_obs_scene_enum_items(), against
 * the Rust export. Both walk the same real-layout scenes and items, with the
 * same scripted callback, through the same recording stand-ins for the
 * scene's full lock, obs_sceneitem_addref() and obs_sceneitem_release(); the
 * export reaches them through the production adapter
 * (libobs/obs-scene-enum-items-fields.c.h, compiled here), which also reads
 * the item links and removed flags. Each call is logged with its arguments,
 * the two scenes' lock depths and every item's references; each callback
 * with its scene, item and param. The callback can stop the walk, remove an
 * item, mark it removed, move it into the other scene (a group's) or append
 * an unlisted item. After the call the log gets every item's links, parent,
 * removed flag and references, and each scene's first item and lock depth.
 * Planted mutants of the original run through the same probe. No
 * intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>
#include "scene_enum_items.h"

#if defined(_MSC_VER)
#define SEI_TLS __declspec(thread)
#else
#define SEI_TLS _Thread_local
#endif

#define SEI_SCENES 2
#define SEI_ITEMS 6
#define SEI_ACTIONS 4
#define SEI_LOG_MAX 192

enum sei_op {
	OP_LOCK = 1,
	OP_UNLOCK,
	OP_ADDREF,
	OP_RELEASE,
	OP_VISIT,
	OP_ITEM,
	OP_FIRST,
};

enum sei_action {
	ACT_NONE,
	/* obs_sceneitem_remove(): marked removed, unlinked, the scene's
	 * reference dropped. Only an item in scene 0. */
	ACT_REMOVE,
	/* Marked removed, still listed (its removal signals run first). */
	ACT_MARK,
	/* Into scene 1 (a group's scene), keeping its reference. Only an item
	 * in scene 0. */
	ACT_MOVE,
	/* An unlisted item appended to scene 0, with the scene's reference. */
	ACT_APPEND,
};

/* The call as the Rust test passes it. */
struct sei_script {
	bool null_scene;
	bool null_callback;
	/* Items 0 to count - 1 start in scene 0, in order; the rest unlisted. */
	uint8_t count;
	/* Bit i: item i starts marked removed (still listed). */
	uint8_t marked;
	/* The callback returns false on this visit (0-based); past the items
	 * never. */
	uint8_t stop;
	/* On visit v < SEI_ACTIONS, action[v] on item target[v], before the
	 * callback returns. */
	uint8_t action[SEI_ACTIONS];
	uint8_t target[SEI_ACTIONS];
};

/* Each pointer as an index: 0 NULL, 1 and 2 the scenes, 10 to 15 the items,
 * 40 the param, 99 anything else. `d` a flag or an item's references or
 * links; `depth` the two scenes' lock depths and `refs` every item's
 * references, one decimal digit each, when the call starts. */
struct sei_entry {
	unsigned op;
	unsigned a;
	unsigned b;
	unsigned c;
	int64_t d;
	int depth;
	int64_t refs;
};

struct sei_log {
	unsigned count;
	struct sei_entry entries[SEI_LOG_MAX];
};

struct sei_run {
	struct sei_log *log;
	const struct sei_script *script;
	struct obs_scene *scenes;
	struct obs_scene_item *items;
	long refs[SEI_ITEMS];
	int depth[SEI_SCENES];
	unsigned visits;
	/* The param both sides pass. */
	int param;
};

static SEI_TLS struct sei_run *current_run;

static unsigned which(const void *ptr)
{
	struct sei_run *run = current_run;
	if (!ptr)
		return 0;
	for (unsigned i = 0; i < SEI_SCENES; i++) {
		if (ptr == &run->scenes[i])
			return 1 + i;
	}
	for (unsigned i = 0; i < SEI_ITEMS; i++) {
		if (ptr == &run->items[i])
			return 10 + i;
	}
	if (ptr == &run->param)
		return 40;
	return 99;
}

static int item_index(const struct obs_scene_item *item)
{
	struct sei_run *run = current_run;
	for (int i = 0; i < SEI_ITEMS; i++) {
		if (item == &run->items[i])
			return i;
	}
	return -1;
}

static int *depth_of(const struct obs_scene *scene)
{
	struct sei_run *run = current_run;
	for (unsigned i = 0; i < SEI_SCENES; i++) {
		if (scene == &run->scenes[i])
			return &run->depth[i];
	}
	return NULL;
}

static int64_t all_refs(void)
{
	struct sei_run *run = current_run;
	int64_t refs = 0;
	for (unsigned i = 0; i < SEI_ITEMS; i++)
		refs = refs * 10 + run->refs[i];
	return refs;
}

static void record(unsigned op, const void *a, const void *b, const void *c, int64_t d)
{
	struct sei_run *run = current_run;
	struct sei_log *log = run->log;
	if (log->count < SEI_LOG_MAX) {
		struct sei_entry *e = &log->entries[log->count];
		memset(e, 0, sizeof(*e));
		e->op = op;
		e->a = which(a);
		e->b = which(b);
		e->c = which(c);
		e->d = d;
		e->depth = run->depth[0] * 10 + run->depth[1];
		e->refs = all_refs();
	}
	log->count++;
}

/* The stand-ins both sides lock and reference through. */
static inline void sei_rec_lock(struct obs_scene *scene)
{
	record(OP_LOCK, scene, NULL, NULL, 0);
	int *depth = depth_of(scene);
	if (depth)
		++*depth;
}

static inline void sei_rec_unlock(struct obs_scene *scene)
{
	record(OP_UNLOCK, scene, NULL, NULL, 0);
	int *depth = depth_of(scene);
	if (depth)
		--*depth;
}

static void sei_rec_addref(obs_sceneitem_t *item)
{
	record(OP_ADDREF, item, NULL, NULL, 0);
	int index = item_index(item);
	if (index >= 0)
		current_run->refs[index]++;
}

static void sei_rec_release(obs_sceneitem_t *item)
{
	record(OP_RELEASE, item, NULL, NULL, 0);
	int index = item_index(item);
	if (index >= 0)
		current_run->refs[index]--;
}

/* The production adapter the Rust export calls, under its own names; the
 * dispatcher below hands the probe's calls to it. */
#define full_lock sei_rec_lock
#define full_unlock sei_rec_unlock
#define obs_sceneitem_addref sei_rec_addref
#define obs_sceneitem_release sei_rec_release
#define obs_scene_enum_items_lock sei_adapter_lock
#define obs_scene_enum_items_unlock sei_adapter_unlock
#define obs_scene_enum_items_first sei_adapter_first
#define obs_scene_enum_items_next sei_adapter_next
#define obs_scene_enum_items_addref sei_adapter_addref
#define obs_scene_enum_items_release sei_adapter_release
#define obs_scene_enum_items_removed sei_adapter_removed
#define obs_scene_enum_items_generation sei_adapter_generation
#include "libobs/obs-scene-enum-items-fields.c.h"
#undef obs_scene_enum_items_generation
#undef obs_scene_enum_items_removed
#undef obs_scene_enum_items_release
#undef obs_scene_enum_items_addref
#undef obs_scene_enum_items_next
#undef obs_scene_enum_items_first
#undef obs_scene_enum_items_unlock
#undef obs_scene_enum_items_lock
#undef full_unlock
#undef full_lock

/* The original, which locks through obs_scene_atomic_full_lock() and
 * obs_scene_atomic_full_unlock() (here the same stand-ins) and references
 * through the public calls. */
void sei_orig_lock(obs_scene_t *scene);
void sei_orig_unlock(obs_scene_t *scene);
void sei_orig_lock(obs_scene_t *scene)
{
	sei_rec_lock(scene);
}

void sei_orig_unlock(obs_scene_t *scene)
{
	sei_rec_unlock(scene);
}

#define obs_scene_atomic_full_lock sei_orig_lock
#define obs_scene_atomic_full_unlock sei_orig_unlock
#define obs_scene_enum_items oracle_obs_scene_enum_items
void oracle_obs_scene_enum_items(obs_scene_t *scene, bool (*callback)(obs_scene_t *, obs_sceneitem_t *, void *),
				 void *param);
#include "libobs/obs-scene-enum-items.c.h"
#undef obs_scene_enum_items
#undef obs_scene_atomic_full_unlock
#undef obs_scene_atomic_full_lock

typedef bool (*sei_callback)(obs_scene_t *, obs_sceneitem_t *, void *);
typedef void (*enum_fn)(obs_scene_t *scene, sei_callback callback, void *param);

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool skip_has_item;
	bool skip_removed;
	bool live_walk;
	bool ignore_false;
	bool unlock_before_release;
	bool snapshot_before_lock;
	bool keep_refs_on_stop;
	bool null_callback_walks;
	bool release_reversed;
	bool skip_first;
};

static bool mutant_has_item(const struct obs_scene *scene, const struct obs_scene_item *item)
{
	for (const struct obs_scene_item *cur = scene->first_item; cur; cur = cur->next) {
		if (cur == item)
			return true;
	}
	return false;
}

static void mutant_body(const struct mutant_shape *m, obs_scene_t *scene, sei_callback callback, void *param)
{
	struct obs_scene_item *items[SEI_ITEMS * 2];
	size_t num = 0;

	if (!scene || (!callback && !m->null_callback_walks))
		return;

	if (m->live_walk) {
		sei_rec_lock(scene);
		struct obs_scene_item *item = scene->first_item;
		while (item) {
			struct obs_scene_item *next;
			sei_rec_addref(item);
			bool go = item->removed || !callback || callback(scene, item, param);
			next = item->next;
			sei_rec_release(item);
			if (!go)
				break;
			item = next;
		}
		sei_rec_unlock(scene);
		return;
	}

	if (!m->snapshot_before_lock)
		sei_rec_lock(scene);
	for (struct obs_scene_item *item = scene->first_item; item && num < SEI_ITEMS * 2; item = item->next) {
		sei_rec_addref(item);
		items[num++] = item;
	}
	if (m->snapshot_before_lock)
		sei_rec_lock(scene);

	size_t start = m->skip_first ? 1 : 0;
	for (size_t i = start; i < num; i++) {
		struct obs_scene_item *item = items[i];
		if ((!m->skip_has_item && !mutant_has_item(scene, item)) || (!m->skip_removed && item->removed))
			continue;
		if (!callback)
			break;
		if (!callback(scene, item, param) && !m->ignore_false) {
			if (m->keep_refs_on_stop) {
				sei_rec_unlock(scene);
				return;
			}
			break;
		}
	}

	if (m->unlock_before_release)
		sei_rec_unlock(scene);
	for (size_t i = 0; i < num; i++)
		sei_rec_release(items[m->release_reversed ? num - 1 - i : i]);
	if (!m->unlock_before_release)
		sei_rec_unlock(scene);
}

#define SEI_MUTANTS 10

static const struct mutant_shape shapes[SEI_MUTANTS] = {
	{.skip_has_item = true},     {.skip_removed = true},          {.live_walk = true},
	{.ignore_false = true},      {.unlock_before_release = true}, {.snapshot_before_lock = true},
	{.keep_refs_on_stop = true}, {.null_callback_walks = true},   {.release_reversed = true},
	{.skip_first = true},
};

static SEI_TLS const struct mutant_shape *current_shape;

static void mutant(obs_scene_t *scene, sei_callback callback, void *param)
{
	mutant_body(current_shape, scene, callback, param);
}

/* The probe's steps for the dispatcher: the production adapter. */
static const struct oracle_scene_enum_ops sei_ops = {
	.lock = sei_adapter_lock,
	.unlock = sei_adapter_unlock,
	.first = sei_adapter_first,
	.next = sei_adapter_next,
	.addref = sei_adapter_addref,
	.release = sei_adapter_release,
	.removed = sei_adapter_removed,
	.generation = sei_adapter_generation,
};

static const struct oracle_scene_enum_ops *current_ops(void)
{
	const struct oracle_scene_enum_ops *ops = oracle_canvas_move_enum_ops();
	if (!ops)
		ops = oracle_group_enum_enum_ops();
	if (!ops && current_run)
		ops = &sei_ops;
	return ops;
}

/* The dispatcher: the one definition of each adapter step. */
void obs_scene_enum_items_lock(obs_scene_t *scene);
void obs_scene_enum_items_unlock(obs_scene_t *scene);
obs_sceneitem_t *obs_scene_enum_items_first(obs_scene_t *scene);
obs_sceneitem_t *obs_scene_enum_items_next(obs_sceneitem_t *item);
void obs_scene_enum_items_addref(obs_sceneitem_t *item);
void obs_scene_enum_items_release(obs_sceneitem_t *item);
bool obs_scene_enum_items_removed(obs_sceneitem_t *item);
int64_t obs_scene_enum_items_generation(obs_scene_t *scene);

void obs_scene_enum_items_lock(obs_scene_t *scene)
{
	const struct oracle_scene_enum_ops *ops = current_ops();
	if (ops)
		ops->lock(scene);
}

void obs_scene_enum_items_unlock(obs_scene_t *scene)
{
	const struct oracle_scene_enum_ops *ops = current_ops();
	if (ops)
		ops->unlock(scene);
}

obs_sceneitem_t *obs_scene_enum_items_first(obs_scene_t *scene)
{
	const struct oracle_scene_enum_ops *ops = current_ops();
	return ops ? ops->first(scene) : NULL;
}

obs_sceneitem_t *obs_scene_enum_items_next(obs_sceneitem_t *item)
{
	const struct oracle_scene_enum_ops *ops = current_ops();
	return ops ? ops->next(item) : NULL;
}

void obs_scene_enum_items_addref(obs_sceneitem_t *item)
{
	const struct oracle_scene_enum_ops *ops = current_ops();
	if (ops)
		ops->addref(item);
}

void obs_scene_enum_items_release(obs_sceneitem_t *item)
{
	const struct oracle_scene_enum_ops *ops = current_ops();
	if (ops)
		ops->release(item);
}

bool obs_scene_enum_items_removed(obs_sceneitem_t *item)
{
	const struct oracle_scene_enum_ops *ops = current_ops();
	return ops ? ops->removed(item) : false;
}

int64_t obs_scene_enum_items_generation(obs_scene_t *scene)
{
	static SEI_TLS int64_t changing;
	const struct oracle_scene_enum_ops *ops = current_ops();
	return ops && ops->generation ? ops->generation(scene) : ++changing;
}

/* The probe's scenes. */
static bool listed_in(struct obs_scene *scene, struct obs_scene_item *item)
{
	return mutant_has_item(scene, item);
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
	/* As the production detach does (obs-scenes-item-link-fields.c.h). */
	obs_scene_item_leave(item, NULL);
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

static void act(enum sei_action action, unsigned target)
{
	struct sei_run *run = current_run;
	if (target >= SEI_ITEMS)
		return;
	struct obs_scene_item *item = &run->items[target];
	struct obs_scene *scene = &run->scenes[0];
	switch (action) {
	case ACT_REMOVE:
		if (listed_in(scene, item)) {
			item->removed = true;
			unlink_item(scene, item);
			run->refs[target]--;
		}
		break;
	case ACT_MARK:
		item->removed = true;
		break;
	case ACT_MOVE:
		if (listed_in(scene, item)) {
			unlink_item(scene, item);
			link_last(&run->scenes[1], item);
		}
		break;
	case ACT_APPEND:
		if (!listed_in(scene, item) && !listed_in(&run->scenes[1], item)) {
			link_last(scene, item);
			run->refs[target]++;
		}
		break;
	default:
		break;
	}
}

static bool sei_callback_fn(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	struct sei_run *run = current_run;
	unsigned visit = run->visits++;
	record(OP_VISIT, scene, item, param, visit);
	if (visit < SEI_ACTIONS)
		act((enum sei_action)run->script->action[visit], run->script->target[visit]);
	return visit != run->script->stop;
}

/* An item's parent, links and removed flag, as one number. */
static int64_t links(const struct obs_scene_item *item)
{
	return (int64_t)which(item->parent) * 1000000 + (int64_t)which(item->prev) * 10000 +
	       (int64_t)which(item->next) * 100 + (item->removed ? 1 : 0);
}

static void run(struct sei_log *log, enum_fn fn, const struct sei_script *s)
{
	struct obs_scene *scenes = calloc(SEI_SCENES, sizeof(*scenes));
	struct obs_scene_item *items = calloc(SEI_ITEMS, sizeof(*items));
	struct sei_run *state = calloc(1, sizeof(*state));
	if (!scenes || !items || !state)
		abort();
	unsigned count = s->count < SEI_ITEMS ? s->count : SEI_ITEMS;
	for (unsigned i = 0; i < SEI_SCENES; i++)
		scenes[i].is_group = i > 0;
	for (unsigned i = 0; i < count; i++) {
		link_last(&scenes[0], &items[i]);
		items[i].removed = (s->marked >> i) & 1;
		state->refs[i] = 1;
	}
	state->log = log;
	state->script = s;
	state->scenes = scenes;
	state->items = items;
	current_run = state;

	fn(s->null_scene ? NULL : &scenes[0], s->null_callback ? NULL : sei_callback_fn, &state->param);

	for (unsigned i = 0; i < SEI_ITEMS; i++)
		record(OP_ITEM, &items[i], NULL, NULL, links(&items[i]));
	for (unsigned i = 0; i < SEI_SCENES; i++)
		record(OP_FIRST, &scenes[i], scenes[i].first_item, NULL, 0);

	current_run = NULL;
	free(state);
	free(items);
	free(scenes);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct sei_log *x, const struct sei_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < SEI_LOG_MAX ? x->count : SEI_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct sei_entry *a = &x->entries[i];
		const struct sei_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->c != b->c || a->d != b->d ||
		    a->depth != b->depth || a->refs != b->refs)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(enum_fn expected, enum_fn actual, const struct sei_script *s)
{
	struct sei_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > SEI_LOG_MAX || logs[1].count > SEI_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_scene_enum_items_probe(enum_fn actual, const struct sei_script *script);
unsigned oracle_scene_enum_items_mutants(void);
unsigned oracle_scene_enum_items_mutant_probe(unsigned index, const struct sei_script *script);

/* The original against `actual`, the Rust export. */
unsigned oracle_scene_enum_items_probe(enum_fn actual, const struct sei_script *script)
{
	return compare(oracle_obs_scene_enum_items, actual, script);
}

unsigned oracle_scene_enum_items_mutants(void)
{
	return SEI_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_scene_enum_items_mutant_probe(unsigned index, const struct sei_script *script)
{
	if (index >= SEI_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_scene_enum_items, mutant, script);
	current_shape = NULL;
	return result;
}
