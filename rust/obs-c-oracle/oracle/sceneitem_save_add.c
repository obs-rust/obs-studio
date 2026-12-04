/* Tier 3: the unchanged obs_sceneitem_save(), sceneitem_restore() and
 * obs_sceneitems_add() of libobs/obs-sceneitem-save-add.c.h (#6045) as
 * oracle_obs_sceneitem_save(), oracle_sceneitem_restore() and
 * oracle_obs_sceneitems_add(), against the Rust exports. Both run through
 * the production adapter (libobs/obs-sceneitem-save-add-fields.c.h,
 * compiled here) and the same recording stand-ins for scene_save_item(),
 * scene_load_item() and obs_data_array_enum(), so each call is logged with
 * its arguments in order. The enumeration stand-in skips a NULL array or
 * callback, as the real one does, and otherwise hands the callback each of
 * the script's elements with the parameter. The stand-ins dereference
 * nothing, so NULL arguments are covered too. Planted mutants of the
 * original run through the same probe. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define SAVE_ADD_TLS __declspec(thread)
#else
#define SAVE_ADD_TLS _Thread_local
#endif

enum save_add_op {
	OP_SAVE = 1,
	OP_LOAD,
	OP_ENUM,
};

#define SAVE_ADD_LOG_MAX 12
#define SAVE_ADD_ELEMENTS 3

/* Pointers as indexes: 0 NULL, 1 the scene, 2 the other scene, 3 the item,
 * 4 the other item, 5 the array, 6 the other array, 7.. the elements, 19
 * anything else. */
struct save_add_entry {
	unsigned op;
	/* OP_SAVE: array, item, backup group; OP_LOAD: scene, element;
	 * OP_ENUM: array, parameter, whether a callback was passed. */
	unsigned a;
	unsigned b;
	unsigned c;
};

/* The call as the Rust test passes it. */
struct save_add_script {
	/* 0 obs_sceneitem_save(), 1 sceneitem_restore(), 2
	 * obs_sceneitems_add(). */
	uint32_t entry;
	/* The first argument and the second, as indexes (see above). */
	uint32_t first;
	uint32_t second;
	/* How many elements the array holds. */
	uint32_t count;
};

struct save_add_log {
	unsigned count;
	struct save_add_entry entries[SAVE_ADD_LOG_MAX];
};

struct save_add_world {
	char scenes[2];
	char items[2];
	char arrays[2];
	char elements[SAVE_ADD_ELEMENTS];
};

struct save_add_run {
	struct save_add_log *log;
	const struct save_add_script *script;
	struct save_add_world *world;
};

static SAVE_ADD_TLS struct save_add_run *current_run;

static unsigned which(const void *ptr)
{
	struct save_add_world *w = current_run->world;
	if (!ptr)
		return 0;
	for (unsigned i = 0; i < 2; i++) {
		if (ptr == &w->scenes[i])
			return 1 + i;
		if (ptr == &w->items[i])
			return 3 + i;
		if (ptr == &w->arrays[i])
			return 5 + i;
	}
	for (unsigned i = 0; i < SAVE_ADD_ELEMENTS; i++) {
		if (ptr == &w->elements[i])
			return 7 + i;
	}
	return 19;
}

static void *pointer(unsigned index)
{
	struct save_add_world *w = current_run->world;
	switch (index) {
	case 1:
	case 2:
		return &w->scenes[index - 1];
	case 3:
	case 4:
		return &w->items[index - 3];
	case 5:
	case 6:
		return &w->arrays[index - 5];
	default:
		if (index >= 7 && index < 7 + SAVE_ADD_ELEMENTS)
			return &w->elements[index - 7];
		return NULL;
	}
}

static void record(unsigned op, unsigned a, unsigned b, unsigned c)
{
	struct save_add_log *log = current_run->log;
	if (log->count < SAVE_ADD_LOG_MAX) {
		struct save_add_entry *e = &log->entries[log->count];
		e->op = op;
		e->a = a;
		e->b = b;
		e->c = c;
	}
	log->count++;
}

static void rec_save_item(obs_data_array_t *array, struct obs_scene_item *item, struct obs_scene_item *backup_group)
{
	record(OP_SAVE, which(array), which(item), which(backup_group));
}

static void rec_load_item(struct obs_scene *scene, obs_data_t *item_data)
{
	record(OP_LOAD, which(scene), which(item_data), 0);
}

static void rec_enum(obs_data_array_t *array, void (*cb)(obs_data_t *data, void *param), void *param)
{
	record(OP_ENUM, which(array), which(param), cb != NULL);
	if (!array || !cb)
		return;
	for (uint32_t i = 0; i < current_run->script->count && i < SAVE_ADD_ELEMENTS; i++)
		cb((obs_data_t *)&current_run->world->elements[i], param);
}

#define scene_save_item rec_save_item
#define scene_load_item rec_load_item
#define obs_data_array_enum rec_enum

/* The production adapter the Rust exports call; scene_save_item() and
 * scene_load_item() are static in obs-scene.c.h, so it reaches the
 * stand-ins here. */
#include "libobs/obs-sceneitem-save-add-fields.c.h"
#undef scene_load_item
#undef scene_save_item

/* The original, which reaches them through the adapter and calls
 * obs_data_array_enum() (still the stand-in) itself. */
#define obs_sceneitem_save oracle_obs_sceneitem_save
#define sceneitem_restore oracle_sceneitem_restore
#define obs_sceneitems_add oracle_obs_sceneitems_add
void oracle_obs_sceneitem_save(obs_sceneitem_t *item, obs_data_array_t *arr);
void oracle_obs_sceneitems_add(obs_scene_t *scene, obs_data_array_t *data);
#include "libobs/obs-sceneitem-save-add.c.h"
#undef obs_sceneitems_add
#undef sceneitem_restore
#undef obs_sceneitem_save

typedef void (*save_fn)(void *item, void *arr);
typedef void (*restore_fn)(void *data, void *vp);
typedef void (*add_fn)(void *scene, void *data);

struct save_add_fns {
	save_fn save;
	restore_fn restore;
	add_fn add;
};

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool save_skip;
	bool save_backup_item;
	bool save_twice;
	bool restore_skip;
	bool restore_null_scene;
	bool restore_twice;
	bool add_skip;
	bool add_null_cb;
	bool add_null_param;
	bool add_twice;
};

#define SAVE_ADD_MUTANTS 10

static const struct mutant_shape shapes[SAVE_ADD_MUTANTS] = {
	{.save_skip = true},          {.save_backup_item = true}, {.save_twice = true}, {.restore_skip = true},
	{.restore_null_scene = true}, {.restore_twice = true},    {.add_skip = true},   {.add_null_cb = true},
	{.add_null_param = true},     {.add_twice = true},
};

static SAVE_ADD_TLS const struct mutant_shape *current_shape;

static void mutant_save(void *item, void *arr)
{
	const struct mutant_shape *m = current_shape;
	if (m->save_skip)
		return;
	obs_sceneitem_save_item(arr, item, m->save_backup_item ? item : NULL);
	if (m->save_twice)
		obs_sceneitem_save_item(arr, item, NULL);
}

static void mutant_restore(void *data, void *vp)
{
	const struct mutant_shape *m = current_shape;
	if (m->restore_skip)
		return;
	obs_sceneitems_add_load(m->restore_null_scene ? NULL : vp, data);
	if (m->restore_twice)
		obs_sceneitems_add_load(vp, data);
}

static void mutant_restore_cb(obs_data_t *data, void *vp)
{
	mutant_restore(data, vp);
}

static void mutant_add(void *scene, void *data)
{
	const struct mutant_shape *m = current_shape;
	if (m->add_skip)
		return;
	obs_data_array_enum(data, m->add_null_cb ? NULL : mutant_restore_cb, m->add_null_param ? NULL : scene);
	if (m->add_twice)
		obs_data_array_enum(data, mutant_restore_cb, scene);
}

#undef obs_data_array_enum

static void original_save(void *item, void *arr)
{
	oracle_obs_sceneitem_save(item, arr);
}

static void original_restore(void *data, void *vp)
{
	oracle_sceneitem_restore(data, vp);
}

static void original_add(void *scene, void *data)
{
	oracle_obs_sceneitems_add(scene, data);
}

static const struct save_add_fns original = {original_save, original_restore, original_add};
static const struct save_add_fns mutant = {mutant_save, mutant_restore, mutant_add};

unsigned oracle_sceneitem_save_add_probe(const struct save_add_fns *actual, const struct save_add_script *script);
unsigned oracle_sceneitem_save_add_mutants(void);
unsigned oracle_sceneitem_save_add_mutant_probe(unsigned index, const struct save_add_script *script);

static void run(struct save_add_log *log, const struct save_add_fns *fns, const struct save_add_script *s)
{
	struct save_add_world *w = calloc(1, sizeof(*w));
	if (!w)
		abort();
	struct save_add_run state = {.log = log, .script = s, .world = w};
	current_run = &state;
	void *first = pointer(s->first);
	void *second = pointer(s->second);
	if (s->entry == 0)
		fns->save(first, second);
	else if (s->entry == 1)
		fns->restore(first, second);
	else
		fns->add(first, second);
	current_run = NULL;
	free(w);
}

/* Field by field: an entry may have padding (#6035). */
static bool logs_equal(const struct save_add_log *x, const struct save_add_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < SAVE_ADD_LOG_MAX ? x->count : SAVE_ADD_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct save_add_entry *a = &x->entries[i];
		const struct save_add_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->c != b->c)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(const struct save_add_fns *expected, const struct save_add_fns *actual,
			const struct save_add_script *s)
{
	struct save_add_log logs[2];
	memset(logs, 0, sizeof(logs));
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > SAVE_ADD_LOG_MAX || logs[1].count > SAVE_ADD_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	return result;
}

/* The original against `actual`, the Rust exports. */
unsigned oracle_sceneitem_save_add_probe(const struct save_add_fns *actual, const struct save_add_script *script)
{
	return compare(&original, actual, script);
}

unsigned oracle_sceneitem_save_add_mutants(void)
{
	return SAVE_ADD_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_sceneitem_save_add_mutant_probe(unsigned index, const struct save_add_script *script)
{
	if (index >= SAVE_ADD_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(&original, &mutant, script);
	current_shape = NULL;
	return result;
}
