/* Tier 3: the unchanged obs_scene_add_group(), obs_scene_add_group2() and
 * obs_scene_insert_group2() of libobs/obs-scene-add-group.c.h (#6049) as
 * oracle_obs_scene_add_group(), oracle_obs_scene_add_group2() and
 * oracle_obs_scene_insert_group2(), against the Rust exports. Both run
 * through the production adapter (libobs/obs-scene-add-group-fields.c.h,
 * compiled here) and the same recording stand-ins for
 * obs_scene_insert_group() and signal_refresh(), so each call is logged with
 * its arguments in order, then the entry's result. The insert stand-in
 * answers what the script says (NULL or one of two items). The stand-ins
 * dereference nothing, so NULL arguments are covered too. Planted mutants of
 * the original run through the same probe. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define ADD_GROUP_TLS __declspec(thread)
#else
#define ADD_GROUP_TLS _Thread_local
#endif

enum add_group_op {
	OP_INSERT = 1,
	OP_REFRESH,
	OP_RETURN,
};

#define ADD_GROUP_LOG_MAX 8

/* Pointers as indexes: 0 NULL, 1 the scene, 2 the other scene, 3 the name, 4
 * the other name, 5 the items array, 6 the other array, 7 the group item, 8
 * the other item, 19 anything else. */
struct add_group_entry {
	unsigned op;
	/* OP_INSERT: scene, name, items, count; OP_REFRESH: scene; OP_RETURN:
	 * the result. */
	unsigned a;
	unsigned b;
	unsigned c;
	uint64_t d;
};

/* The call as the Rust test passes it. */
struct add_group_script {
	/* 0 obs_scene_add_group(), 1 obs_scene_add_group2(), 2
	 * obs_scene_insert_group2(). */
	uint32_t entry;
	/* The arguments, as indexes (see above), and the count. */
	uint32_t scene;
	uint32_t name;
	uint32_t items;
	uint32_t count;
	uint32_t signal;
	/* What obs_scene_insert_group() answers: 0 NULL, 7 or 8 an item. */
	uint32_t result;
};

struct add_group_log {
	unsigned count;
	struct add_group_entry entries[ADD_GROUP_LOG_MAX];
};

struct add_group_world {
	char scenes[2];
	char names[2][2];
	char arrays[2];
	char items[2];
};

struct add_group_run {
	struct add_group_log *log;
	const struct add_group_script *script;
	struct add_group_world *world;
};

static ADD_GROUP_TLS struct add_group_run *current_run;

static unsigned which(const void *ptr)
{
	struct add_group_world *w = current_run->world;
	if (!ptr)
		return 0;
	for (unsigned i = 0; i < 2; i++) {
		if (ptr == &w->scenes[i])
			return 1 + i;
		if (ptr == w->names[i])
			return 3 + i;
		if (ptr == &w->arrays[i])
			return 5 + i;
		if (ptr == &w->items[i])
			return 7 + i;
	}
	return 19;
}

static void *pointer(unsigned index)
{
	struct add_group_world *w = current_run->world;
	switch (index) {
	case 1:
	case 2:
		return &w->scenes[index - 1];
	case 3:
	case 4:
		return w->names[index - 3];
	case 5:
	case 6:
		return &w->arrays[index - 5];
	case 7:
	case 8:
		return &w->items[index - 7];
	default:
		return NULL;
	}
}

static void record(unsigned op, unsigned a, unsigned b, unsigned c, uint64_t d)
{
	struct add_group_log *log = current_run->log;
	if (log->count < ADD_GROUP_LOG_MAX) {
		struct add_group_entry *e = &log->entries[log->count];
		e->op = op;
		e->a = a;
		e->b = b;
		e->c = c;
		e->d = d;
	}
	log->count++;
}

static obs_sceneitem_t *rec_insert_group(obs_scene_t *scene, const char *name, obs_sceneitem_t **items, size_t count)
{
	record(OP_INSERT, which(scene), which(name), which(items), (uint64_t)count);
	return pointer(current_run->script->result);
}

static inline void rec_refresh(obs_scene_t *scene)
{
	record(OP_REFRESH, which(scene), 0, 0, 0);
}

#define obs_scene_insert_group rec_insert_group
#define signal_refresh rec_refresh

/* The production adapter the Rust exports call; signal_refresh() is static
 * in obs-scene.c.h, so it reaches the stand-ins here. */
#include "libobs/obs-scene-add-group-fields.c.h"
#undef signal_refresh

/* The original, which reaches signal_refresh() through the adapter and
 * calls obs_scene_insert_group() (still the stand-in) itself. */
#define obs_scene_add_group oracle_obs_scene_add_group
#define obs_scene_add_group2 oracle_obs_scene_add_group2
#define obs_scene_insert_group2 oracle_obs_scene_insert_group2
obs_sceneitem_t *oracle_obs_scene_add_group(obs_scene_t *scene, const char *name);
obs_sceneitem_t *oracle_obs_scene_add_group2(obs_scene_t *scene, const char *name, bool signal);
obs_sceneitem_t *oracle_obs_scene_insert_group2(obs_scene_t *scene, const char *name, obs_sceneitem_t **items,
						size_t count, bool signal);
#include "libobs/obs-scene-add-group.c.h"
#undef obs_scene_insert_group2
#undef obs_scene_add_group2
#undef obs_scene_add_group
#undef obs_scene_insert_group

typedef void *(*add_group_fn)(void *scene, const char *name);
typedef void *(*add_group2_fn)(void *scene, const char *name, bool signal);
typedef void *(*insert_group2_fn)(void *scene, const char *name, void **items, size_t count, bool signal);

struct add_group_fns {
	add_group_fn add_group;
	add_group2_fn add_group2;
	insert_group2_fn insert_group2;
};

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool add_skip;
	bool add_refresh;
	bool add_count;
	bool add2_never_signal;
	bool add2_always_signal;
	bool insert_refresh_on_null;
	bool insert_refresh_unasked;
	bool insert_refresh_first;
	bool insert_drop_items;
	bool insert_return_null;
	bool insert_refresh_null_scene;
	bool insert_null_name;
};

#define ADD_GROUP_MUTANTS 12

static const struct mutant_shape shapes[ADD_GROUP_MUTANTS] = {
	{.add_skip = true},
	{.add_refresh = true},
	{.add_count = true},
	{.add2_never_signal = true},
	{.add2_always_signal = true},
	{.insert_refresh_on_null = true},
	{.insert_refresh_unasked = true},
	{.insert_refresh_first = true},
	{.insert_drop_items = true},
	{.insert_return_null = true},
	{.insert_refresh_null_scene = true},
	{.insert_null_name = true},
};

static ADD_GROUP_TLS const struct mutant_shape *current_shape;

static void *mutant_insert_group2(void *scene, const char *name, void **items, size_t count, bool signal)
{
	const struct mutant_shape *m = current_shape;
	if (m->insert_refresh_first && signal)
		obs_scene_add_group_refresh(scene);
	obs_sceneitem_t *item = obs_scene_add_group_insert(scene, m->insert_null_name ? NULL : name,
							   m->insert_drop_items ? NULL : (obs_sceneitem_t **)items,
							   m->insert_drop_items ? 0 : count);
	bool refresh = m->insert_refresh_on_null ? signal : m->insert_refresh_unasked ? item != NULL : signal && item;
	if (refresh && !m->insert_refresh_first)
		obs_scene_add_group_refresh(m->insert_refresh_null_scene ? NULL : scene);
	return m->insert_return_null ? NULL : item;
}

static void *mutant_add_group(void *scene, const char *name)
{
	const struct mutant_shape *m = current_shape;
	if (m->add_skip)
		return NULL;
	obs_sceneitem_t *item = obs_scene_add_group_insert(scene, name, NULL, m->add_count ? 1 : 0);
	if (m->add_refresh && item)
		obs_scene_add_group_refresh(scene);
	return item;
}

static void *mutant_add_group2(void *scene, const char *name, bool signal)
{
	const struct mutant_shape *m = current_shape;
	if (m->add2_never_signal)
		signal = false;
	if (m->add2_always_signal)
		signal = true;
	return mutant_insert_group2(scene, name, NULL, 0, signal);
}

static void *original_add_group(void *scene, const char *name)
{
	return oracle_obs_scene_add_group(scene, name);
}

static void *original_add_group2(void *scene, const char *name, bool signal)
{
	return oracle_obs_scene_add_group2(scene, name, signal);
}

static void *original_insert_group2(void *scene, const char *name, void **items, size_t count, bool signal)
{
	return oracle_obs_scene_insert_group2(scene, name, (obs_sceneitem_t **)items, count, signal);
}

static const struct add_group_fns original = {original_add_group, original_add_group2, original_insert_group2};
static const struct add_group_fns mutant = {mutant_add_group, mutant_add_group2, mutant_insert_group2};

unsigned oracle_scene_add_group_probe(const struct add_group_fns *actual, const struct add_group_script *script);
unsigned oracle_scene_add_group_mutants(void);
unsigned oracle_scene_add_group_mutant_probe(unsigned index, const struct add_group_script *script);

static void run(struct add_group_log *log, const struct add_group_fns *fns, const struct add_group_script *s)
{
	struct add_group_world *w = calloc(1, sizeof(*w));
	if (!w)
		abort();
	struct add_group_run state = {.log = log, .script = s, .world = w};
	current_run = &state;
	void *scene = pointer(s->scene);
	const char *name = pointer(s->name);
	void **items = pointer(s->items);
	void *result;
	if (s->entry == 0)
		result = fns->add_group(scene, name);
	else if (s->entry == 1)
		result = fns->add_group2(scene, name, s->signal != 0);
	else
		result = fns->insert_group2(scene, name, items, s->count, s->signal != 0);
	record(OP_RETURN, which(result), 0, 0, 0);
	current_run = NULL;
	free(w);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct add_group_log *x, const struct add_group_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < ADD_GROUP_LOG_MAX ? x->count : ADD_GROUP_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct add_group_entry *a = &x->entries[i];
		const struct add_group_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->c != b->c || a->d != b->d)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(const struct add_group_fns *expected, const struct add_group_fns *actual,
			const struct add_group_script *s)
{
	struct add_group_log logs[2];
	memset(logs, 0, sizeof(logs));
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > ADD_GROUP_LOG_MAX || logs[1].count > ADD_GROUP_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	return result;
}

/* The original against `actual`, the Rust exports. */
unsigned oracle_scene_add_group_probe(const struct add_group_fns *actual, const struct add_group_script *script)
{
	return compare(&original, actual, script);
}

unsigned oracle_scene_add_group_mutants(void)
{
	return ADD_GROUP_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_scene_add_group_mutant_probe(unsigned index, const struct add_group_script *script)
{
	if (index >= ADD_GROUP_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(&original, &mutant, script);
	current_shape = NULL;
	return result;
}
