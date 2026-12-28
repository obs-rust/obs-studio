/* Tier 3: the unchanged obs_sceneitem_group_add_item() and
 * obs_sceneitem_group_remove_item() of
 * libobs/obs-sceneitem-group-add-remove.c.h (#6055) as
 * oracle_obs_sceneitem_group_add_item() and
 * oracle_obs_sceneitem_group_remove_item(), against the Rust exports. Both
 * run on the same real-layout group item, item and scenes and through the
 * same recording stand-ins for full_lock(), full_unlock(),
 * move_would_recurse(), remove_group_transform(), detach_sceneitem(),
 * attach_sceneitem(), move_active_child(), apply_group_transform(),
 * resize_group(), signal_refresh(), blog() and obs_source_get_name(), the
 * exports through the production adapter
 * (libobs/obs-sceneitem-group-add-remove-fields.c.h, compiled here), so each
 * call is logged with its arguments and the scenes' lock depths, in order.
 * The detach and attach stand-ins set the parent as the real ones do. The
 * parent checks are the Rust obs_scene_item_order_add_item_allowed() and
 * obs_scene_item_order_remove_item_allowed() for both (the C remove check
 * let an item outside the group through, the intentional difference of
 * obs-scene-item-order.c.h). Planted mutants of the original run through the
 * same probe. The intentional differences are in the header of
 * item_group_add_remove_parity.rs. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define GM_TLS __declspec(thread)
#else
#define GM_TLS _Thread_local
#endif

enum gm_op {
	OP_LOCK = 1,
	OP_UNLOCK,
	OP_WOULD_RECURSE,
	OP_REMOVE_TRANSFORM,
	OP_DETACH,
	OP_ATTACH,
	OP_MOVE_ACTIVE_CHILD,
	OP_APPLY_TRANSFORM,
	OP_RESIZE,
	OP_REFRESH,
	OP_NAME,
	OP_LOG,
};

#define GM_LOG_MAX 32
#define GM_SCENES 3

/* Each pointer argument as an index: 0 NULL, 1 the group item, 2 the item,
 * 10 the scene, 11 the group's scene, 12 another scene, 20 the item's source,
 * 21 the group's source, 30 the item's name, 31 the group's name, 99 anything
 * else; `c` also carries a third argument, `d` a flag or a level. `depth`:
 * the lock depths of the scene, the group's scene and the other scene, one
 * decimal digit each, when the call starts. */
struct gm_entry {
	unsigned op;
	unsigned a;
	unsigned b;
	unsigned c;
	int d;
	int depth;
};

/* The call as the Rust test passes it. */
struct gm_script {
	/* 0 obs_sceneitem_group_add_item(), 1 obs_sceneitem_group_remove_item(). */
	uint32_t entry;
	bool null_group;
	bool null_item;
	bool is_group;
	/* The group's parent: 0 NULL, 1 the scene, 2 the group's scene, 3 the
	 * other scene. */
	uint32_t group_parent;
	/* The item's parent, as group_parent. */
	uint32_t item_parent;
	/* What move_would_recurse() answers. */
	bool recurse;
};

struct gm_log {
	unsigned count;
	struct gm_entry entries[GM_LOG_MAX];
};

static const char item_name[] = "item";
static const char group_name[] = "group";

struct gm_run {
	struct gm_log *log;
	const struct gm_script *script;
	struct obs_scene_item *group;
	struct obs_scene_item *item;
	struct obs_scene *scenes[GM_SCENES];
	struct obs_source *sources[2];
	int depth[GM_SCENES];
};

static GM_TLS struct gm_run *current_run;

static unsigned which(const void *ptr)
{
	struct gm_run *run = current_run;
	if (!ptr)
		return 0;
	if (ptr == run->group)
		return 1;
	if (ptr == run->item)
		return 2;
	for (unsigned i = 0; i < GM_SCENES; i++) {
		if (ptr == run->scenes[i])
			return 10 + i;
	}
	if (ptr == run->sources[0])
		return 20;
	if (ptr == run->sources[1])
		return 21;
	if (ptr == item_name)
		return 30;
	if (ptr == group_name)
		return 31;
	return 99;
}

static int *depth_of(const void *scene)
{
	struct gm_run *run = current_run;
	for (unsigned i = 0; i < GM_SCENES; i++) {
		if (scene == run->scenes[i])
			return &run->depth[i];
	}
	return NULL;
}

static void record(unsigned op, const void *a, const void *b, const void *c, int d)
{
	struct gm_run *run = current_run;
	if (!run)
		return;
	struct gm_log *log = run->log;
	if (log->count < GM_LOG_MAX) {
		struct gm_entry *e = &log->entries[log->count];
		e->op = op;
		e->a = which(a);
		e->b = which(b);
		e->c = which(c);
		e->d = d;
		e->depth = run->depth[0] * 100 + run->depth[1] * 10 + run->depth[2];
	}
	log->count++;
}

static void rec_lock(obs_scene_t *scene)
{
	record(OP_LOCK, scene, NULL, NULL, 0);
	int *depth = current_run ? depth_of(scene) : NULL;
	if (depth)
		++*depth;
}

static void rec_unlock(obs_scene_t *scene)
{
	record(OP_UNLOCK, scene, NULL, NULL, 0);
	int *depth = current_run ? depth_of(scene) : NULL;
	if (depth)
		--*depth;
}

static bool rec_would_recurse(obs_scene_t *to, obs_sceneitem_t *item)
{
	record(OP_WOULD_RECURSE, to, item, NULL, 0);
	return current_run && current_run->script->recurse;
}

static void rec_remove_transform(obs_sceneitem_t *group, obs_sceneitem_t *item)
{
	record(OP_REMOVE_TRANSFORM, group, item, NULL, 0);
}

static void rec_detach(obs_sceneitem_t *item)
{
	record(OP_DETACH, item, NULL, NULL, 0);
	item->parent = NULL;
}

static void rec_attach(obs_scene_t *parent, obs_sceneitem_t *item, obs_sceneitem_t *prev)
{
	record(OP_ATTACH, parent, item, prev, 0);
	item->parent = parent;
}

static void rec_move_active_child(obs_scene_t *from, obs_scene_t *to, obs_sceneitem_t *item)
{
	record(OP_MOVE_ACTIVE_CHILD, from, to, item, 0);
}

static void rec_apply_transform(obs_sceneitem_t *item, obs_sceneitem_t *group)
{
	record(OP_APPLY_TRANSFORM, item, group, NULL, 0);
}

static void rec_resize(obs_sceneitem_t *group, bool scene_resize)
{
	record(OP_RESIZE, group, NULL, NULL, scene_resize);
}

static void rec_refresh(obs_scene_t *scene)
{
	record(OP_REFRESH, scene, NULL, NULL, 0);
}

static const char *rec_name(const obs_source_t *source)
{
	record(OP_NAME, source, NULL, NULL, 0);
	struct gm_run *run = current_run;
	if (run && source == run->sources[0])
		return item_name;
	if (run && source == run->sources[1])
		return group_name;
	return NULL;
}

/* blog(level, format, item name, group name): the level, whether the format
 * is the original's, and which names it got. */
static void rec_log(int level, const char *format, ...)
{
	va_list args;
	va_start(args, format);
	const char *first = va_arg(args, const char *);
	const char *second = va_arg(args, const char *);
	va_end(args);
	bool same = strcmp(format, "Not adding '%s' to group '%s': it contains the group") == 0;
	record(OP_LOG, first, second, NULL, level * 10 + same);
}

#define full_lock rec_lock
#define full_unlock rec_unlock
#define move_would_recurse rec_would_recurse
#define remove_group_transform rec_remove_transform
#define detach_sceneitem rec_detach
#define attach_sceneitem rec_attach
#define move_active_child rec_move_active_child
#define apply_group_transform rec_apply_transform
#define resize_group rec_resize
#define signal_refresh rec_refresh
#define obs_source_get_name rec_name
#define blog rec_log

/* The production adapter the Rust exports call; the helpers are static in
 * obs-scene.c.h, so it reaches the stand-ins here. */
#include "libobs/obs-sceneitem-group-add-remove-fields.c.h"
#undef signal_refresh
#undef resize_group
#undef apply_group_transform
#undef move_active_child
#undef attach_sceneitem
#undef detach_sceneitem
#undef remove_group_transform
#undef move_would_recurse
#undef full_unlock
#undef full_lock

/* The originals, which reach them through the adapter. */
#define obs_sceneitem_group_add_item oracle_obs_sceneitem_group_add_item
#define obs_sceneitem_group_remove_item oracle_obs_sceneitem_group_remove_item
void oracle_obs_sceneitem_group_add_item(obs_sceneitem_t *group, obs_sceneitem_t *item);
void oracle_obs_sceneitem_group_remove_item(obs_sceneitem_t *group, obs_sceneitem_t *item);
#include "libobs/obs-sceneitem-group-add-remove.c.h"
#undef obs_sceneitem_group_remove_item
#undef obs_sceneitem_group_add_item

typedef void (*move_fn)(obs_sceneitem_t *group, obs_sceneitem_t *item);

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool skip_group_check;
	bool skip_parent_check;
	bool skip_recurse_check;
	bool continue_after_warning;
	bool warn_names_swapped;
	bool lock_group_scene_first;
	bool unlock_scene_first;
	bool skip_remove_transform;
	bool attach_to_parent_scene;
	bool active_child_reversed;
	bool apply_before_attach;
	bool apply_on_remove;
	bool skip_resize;
	bool resize_scene;
	bool refresh_locked;
	bool refresh_group_scene;
	bool skip_remove_check;
};

static void mutant_add_body(const struct mutant_shape *m, obs_sceneitem_t *group, obs_sceneitem_t *item)
{
	if (!group || (!group->is_group && !m->skip_group_check) || !item)
		return;

	obs_scene_t *scene = group->parent;
	obs_scene_t *groupscene = group->source->context.data;

	if (!m->skip_parent_check && !obs_scene_item_order_add_item_allowed(item->parent, scene, groupscene))
		return;

	if (!m->skip_recurse_check && obs_sceneitem_group_add_remove_would_recurse(groupscene, item)) {
		if (m->warn_names_swapped)
			rec_log(LOG_WARNING, "Not adding '%s' to group '%s': it contains the group",
				rec_name(group->source), rec_name(item->source));
		else
			rec_log(LOG_WARNING, "Not adding '%s' to group '%s': it contains the group",
				rec_name(item->source), rec_name(group->source));
		if (!m->continue_after_warning)
			return;
	}

	if (m->lock_group_scene_first) {
		obs_sceneitem_group_add_remove_lock(groupscene);
		obs_sceneitem_group_add_remove_lock(scene);
	} else {
		obs_sceneitem_group_add_remove_lock(scene);
		obs_sceneitem_group_add_remove_lock(groupscene);
	}

	if (!m->skip_remove_transform)
		obs_sceneitem_group_add_remove_remove_transform(group, item);

	obs_sceneitem_group_add_remove_detach(item);
	if (m->apply_before_attach)
		obs_sceneitem_group_add_remove_apply_transform(item, group);
	obs_sceneitem_group_add_remove_attach(m->attach_to_parent_scene ? scene : groupscene, item, NULL);
	if (m->active_child_reversed)
		obs_sceneitem_group_add_remove_move_active_child(groupscene, scene, item);
	else
		obs_sceneitem_group_add_remove_move_active_child(scene, groupscene, item);

	if (!m->apply_before_attach)
		obs_sceneitem_group_add_remove_apply_transform(item, group);

	if (!m->skip_resize)
		obs_sceneitem_group_add_remove_resize(group, m->resize_scene);

	if (m->refresh_locked)
		obs_sceneitem_group_add_remove_refresh(m->refresh_group_scene ? groupscene : scene);
	if (m->unlock_scene_first) {
		obs_sceneitem_group_add_remove_unlock(scene);
		obs_sceneitem_group_add_remove_unlock(groupscene);
	} else {
		obs_sceneitem_group_add_remove_unlock(groupscene);
		obs_sceneitem_group_add_remove_unlock(scene);
	}

	if (!m->refresh_locked)
		obs_sceneitem_group_add_remove_refresh(m->refresh_group_scene ? groupscene : scene);
}

static void mutant_remove_body(const struct mutant_shape *m, obs_sceneitem_t *group, obs_sceneitem_t *item)
{
	if (!item || !group || (!group->is_group && !m->skip_group_check))
		return;

	obs_scene_t *groupscene = item->parent;
	obs_scene_t *scene = group->parent;

	if (!m->skip_remove_check &&
	    !obs_scene_item_order_remove_item_allowed(item->parent == group->source->context.data))
		return;

	if (m->lock_group_scene_first) {
		obs_sceneitem_group_add_remove_lock(groupscene);
		obs_sceneitem_group_add_remove_lock(scene);
	} else {
		obs_sceneitem_group_add_remove_lock(scene);
		obs_sceneitem_group_add_remove_lock(groupscene);
	}

	if (!m->skip_remove_transform)
		obs_sceneitem_group_add_remove_remove_transform(group, item);

	obs_sceneitem_group_add_remove_detach(item);
	obs_sceneitem_group_add_remove_attach(m->attach_to_parent_scene ? groupscene : scene, item, NULL);
	if (m->active_child_reversed)
		obs_sceneitem_group_add_remove_move_active_child(scene, groupscene, item);
	else
		obs_sceneitem_group_add_remove_move_active_child(groupscene, scene, item);
	if (m->apply_on_remove)
		obs_sceneitem_group_add_remove_apply_transform(item, group);

	if (!m->skip_resize)
		obs_sceneitem_group_add_remove_resize(group, m->resize_scene);

	if (m->refresh_locked)
		obs_sceneitem_group_add_remove_refresh(m->refresh_group_scene ? groupscene : scene);
	if (m->unlock_scene_first) {
		obs_sceneitem_group_add_remove_unlock(scene);
		obs_sceneitem_group_add_remove_unlock(groupscene);
	} else {
		obs_sceneitem_group_add_remove_unlock(groupscene);
		obs_sceneitem_group_add_remove_unlock(scene);
	}

	if (!m->refresh_locked)
		obs_sceneitem_group_add_remove_refresh(m->refresh_group_scene ? groupscene : scene);
}

#define GM_MUTANTS 17

static const struct mutant_shape shapes[GM_MUTANTS] = {
	{.skip_group_check = true},
	{.skip_parent_check = true},
	{.skip_recurse_check = true},
	{.continue_after_warning = true},
	{.warn_names_swapped = true},
	{.lock_group_scene_first = true},
	{.unlock_scene_first = true},
	{.skip_remove_transform = true},
	{.attach_to_parent_scene = true},
	{.active_child_reversed = true},
	{.apply_before_attach = true},
	{.apply_on_remove = true},
	{.skip_resize = true},
	{.resize_scene = true},
	{.refresh_locked = true},
	{.refresh_group_scene = true},
	{.skip_remove_check = true},
};

static GM_TLS const struct mutant_shape *current_shape;

static void mutant_add(obs_sceneitem_t *group, obs_sceneitem_t *item)
{
	mutant_add_body(current_shape, group, item);
}

static void mutant_remove(obs_sceneitem_t *group, obs_sceneitem_t *item)
{
	mutant_remove_body(current_shape, group, item);
}

#undef blog
#undef obs_source_get_name

unsigned oracle_sceneitem_group_add_remove_probe(move_fn actual_add, move_fn actual_remove,
						 const struct gm_script *script);
unsigned oracle_sceneitem_group_add_remove_mutants(void);
unsigned oracle_sceneitem_group_add_remove_mutant_probe(unsigned index, const struct gm_script *script);

static struct obs_scene *scene_at(struct obs_scene *scenes, uint32_t index)
{
	return index && index <= GM_SCENES ? &scenes[index - 1] : NULL;
}

static void run(struct gm_log *log, move_fn add, move_fn remove, const struct gm_script *s)
{
	struct obs_scene_item group;
	struct obs_scene_item item;
	struct obs_scene scenes[GM_SCENES];
	/* Large, so on the heap; each run has its own (tests run in parallel). */
	struct obs_source *sources = calloc(2, sizeof(*sources));
	if (!sources)
		abort();
	memset(&group, 0, sizeof(group));
	memset(&item, 0, sizeof(item));
	memset(scenes, 0, sizeof(scenes));

	sources[1].context.data = &scenes[1];
	group.source = &sources[1];
	group.is_group = s->is_group;
	group.parent = scene_at(scenes, s->group_parent);
	item.source = &sources[0];
	item.parent = scene_at(scenes, s->item_parent);

	struct gm_run state = {
		.log = log,
		.script = s,
		.group = &group,
		.item = &item,
		.scenes = {&scenes[0], &scenes[1], &scenes[2]},
		.sources = {&sources[0], &sources[1]},
	};
	current_run = &state;
	obs_sceneitem_t *g = s->null_group ? NULL : &group;
	obs_sceneitem_t *i = s->null_item ? NULL : &item;
	if (s->entry)
		remove(g, i);
	else
		add(g, i);
	/* Where the item ended up, as one more entry. */
	record(0, item.parent, NULL, NULL, 0);
	current_run = NULL;
	free(sources);
}

/* Field by field: an entry may have padding (#6035). */
static bool logs_equal(const struct gm_log *a, const struct gm_log *b)
{
	if (a->count != b->count)
		return false;
	unsigned count = a->count < GM_LOG_MAX ? a->count : GM_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct gm_entry *x = &a->entries[i], *y = &b->entries[i];
		if (x->op != y->op || x->a != y->a || x->b != y->b || x->c != y->c || x->d != y->d ||
		    x->depth != y->depth)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(move_fn expected_add, move_fn expected_remove, move_fn actual_add, move_fn actual_remove,
			const struct gm_script *s)
{
	struct gm_log logs[2];
	memset(logs, 0, sizeof(logs));
	run(&logs[0], expected_add, expected_remove, s);
	run(&logs[1], actual_add, actual_remove, s);
	unsigned result = 0;
	if (logs[0].count > GM_LOG_MAX || logs[1].count > GM_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	return result;
}

/* The originals against `actual_add` and `actual_remove`, the Rust exports. */
unsigned oracle_sceneitem_group_add_remove_probe(move_fn actual_add, move_fn actual_remove,
						 const struct gm_script *script)
{
	return compare(oracle_obs_sceneitem_group_add_item, oracle_obs_sceneitem_group_remove_item, actual_add,
		       actual_remove, script);
}

unsigned oracle_sceneitem_group_add_remove_mutants(void)
{
	return GM_MUTANTS;
}

/* The originals against planted mutant `index`; 1 when it differs. */
unsigned oracle_sceneitem_group_add_remove_mutant_probe(unsigned index, const struct gm_script *script)
{
	if (index >= GM_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_sceneitem_group_add_item, oracle_obs_sceneitem_group_remove_item,
				  mutant_add, mutant_remove, script);
	current_shape = NULL;
	return result;
}
