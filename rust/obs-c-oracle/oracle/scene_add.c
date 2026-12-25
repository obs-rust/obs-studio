/* Tier 3: the unchanged obs_scene_add() of libobs/obs-scene-add.c.h (#6041)
 * as oracle_obs_scene_add(), against the Rust export. Both run on the same
 * real-layout scenes and through the same recording stand-ins for
 * obs_scene_add_internal() and signal_handler_signal(), the export through
 * the production adapter (libobs/obs-scene-add-fields.c.h, compiled here),
 * so each call is logged with its arguments, and the signal with its
 * handler, its name and its calldata (the "scene" and "item" pointers, the
 * fixed flag, the capacity and the size). The add stand-in answers NULL for
 * a NULL scene or source, as the real one does, and otherwise what the
 * script says. Planted mutants of the original run through the same probe.
 * One intentional difference (#7740): the export's item comes with a
 * reference, whose release is counted, not logged. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define ADD_TLS __declspec(thread)
#else
#define ADD_TLS _Thread_local
#endif

enum add_op {
	OP_ADD = 1,
	OP_SIGNAL,
};

#define ADD_LOG_MAX 8

/* Pointers as indexes: 0 NULL, 1 the scene, 2 the other scene, 3 the source,
 * 4 the item, 5 the other item, 6 the scene's signal handler, 7 the other
 * scene's, 9 anything else. */
struct add_entry {
	unsigned op;
	unsigned a;
	unsigned b;
	/* OP_ADD: insert_after, id; OP_SIGNAL: whether the name is "item_add",
	 * the calldata's "scene", "item", fixed flag, capacity and size. */
	unsigned c;
	int64_t d;
	unsigned name;
	unsigned cd_scene;
	unsigned cd_item;
	bool fixed;
	size_t capacity;
	size_t size;
};

/* The call as the Rust test passes it. */
struct add_script {
	bool null_scene;
	bool null_source;
	/* What the add answers for a non-NULL scene and source: 0 NULL, 1 the
	 * item, 2 the other item. */
	uint32_t answer;
	/* The scene: 0 the scene, 1 the other scene. */
	uint32_t scene;
};

struct add_log {
	unsigned count;
	struct add_entry entries[ADD_LOG_MAX];
	unsigned result;
	/* Items the add gave, and releases of them; only the export releases. */
	unsigned added;
	unsigned released;
};

struct add_run {
	struct add_log *log;
	const struct add_script *script;
	struct obs_scene *scenes[2];
	struct obs_source *source;
	struct obs_scene_item *items[2];
};

static ADD_TLS struct add_run *current_run;

/* Stand-in signal handlers: nothing dereferences them. */
static char handlers[2];

static unsigned which(const void *ptr)
{
	struct add_run *run = current_run;
	if (!ptr)
		return 0;
	if (ptr == run->scenes[0])
		return 1;
	if (ptr == run->scenes[1])
		return 2;
	if (ptr == run->source)
		return 3;
	if (ptr == run->items[0])
		return 4;
	if (ptr == run->items[1])
		return 5;
	if (ptr == &handlers[0])
		return 6;
	if (ptr == &handlers[1])
		return 7;
	return 9;
}

static struct add_entry *next_entry(void)
{
	struct add_log *log = current_run->log;
	struct add_entry *e = log->count < ADD_LOG_MAX ? &log->entries[log->count] : NULL;
	log->count++;
	return e;
}

static obs_sceneitem_t *rec_add_internal(obs_scene_t *scene, obs_source_t *source, obs_sceneitem_t *insert_after,
					 int64_t id)
{
	struct add_run *run = current_run;
	struct add_entry *e = next_entry();
	if (e) {
		e->op = OP_ADD;
		e->a = which(scene);
		e->b = which(source);
		e->c = which(insert_after);
		e->d = id;
	}
	if (!scene || !source || !run->script->answer)
		return NULL;
	run->log->added++;
	return run->items[run->script->answer == 1 ? 0 : 1];
}

static void rec_item_release(obs_sceneitem_t *item)
{
	struct add_run *run = current_run;
	/* The answered item, after its signal. */
	if (item != run->items[run->script->answer == 1 ? 0 : 1] || run->log->count != 2)
		abort();
	run->log->released++;
}

static void rec_signal(signal_handler_t *handler, const char *signal, calldata_t *params)
{
	struct add_entry *e = next_entry();
	if (!e)
		return;
	e->op = OP_SIGNAL;
	e->a = which(handler);
	e->name = signal && strcmp(signal, "item_add") == 0;
	e->cd_scene = which(calldata_ptr(params, "scene"));
	e->cd_item = which(calldata_ptr(params, "item"));
	e->fixed = params->fixed;
	e->capacity = params->capacity;
	e->size = params->size;
}

#define obs_scene_add_internal rec_add_internal
#define signal_handler_signal rec_signal
#define obs_sceneitem_release rec_item_release

/* The production adapter the Rust export calls; obs_scene_add_internal() is
 * static in obs-scene.c.h, so it reaches the stand-in here. */
#include "libobs/obs-scene-add-fields.c.h"
#undef obs_sceneitem_release
#undef obs_scene_add_internal

/* The original, which reaches it through the adapter. */
#define obs_scene_add oracle_obs_scene_add
obs_sceneitem_t *oracle_obs_scene_add(obs_scene_t *scene, obs_source_t *source);
#include "libobs/obs-scene-add.c.h"
#undef obs_scene_add

typedef obs_sceneitem_t *(*add_fn)(obs_scene_t *scene, obs_source_t *source);

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool skip_null_check;
	bool skip_signal;
	bool signal_twice;
	bool swap_params;
	bool wrong_name;
	bool insert_after_scene;
	bool id_one;
	bool return_null;
	bool small_stack;
	bool signal_other_scene;
};

static obs_sceneitem_t *mutant_body(const struct mutant_shape *m, obs_scene_t *scene, obs_source_t *source)
{
	obs_sceneitem_t *item =
		obs_scene_add_attach(scene, source, m->insert_after_scene ? (void *)scene : NULL, m->id_one ? 1 : 0);
	struct calldata params;
	uint8_t stack[128];

	if (!item && !m->skip_null_check)
		return NULL;
	if (!scene)
		return item;

	calldata_init_fixed(&params, stack, m->small_stack ? 96 : sizeof(stack));
	calldata_set_ptr(&params, "scene", m->swap_params ? (void *)item : (void *)scene);
	calldata_set_ptr(&params, "item", m->swap_params ? (void *)scene : (void *)item);
	obs_scene_t *target = m->signal_other_scene ? current_run->scenes[1] : scene;
	if (!m->skip_signal)
		signal_handler_signal(target->source->context.signals, m->wrong_name ? "item_added" : "item_add",
				      &params);
	if (m->signal_twice)
		signal_handler_signal(target->source->context.signals, "item_add", &params);
	return m->return_null ? NULL : item;
}

#define ADD_MUTANTS 10

static const struct mutant_shape shapes[ADD_MUTANTS] = {
	{.skip_null_check = true}, {.skip_signal = true},        {.signal_twice = true}, {.swap_params = true},
	{.wrong_name = true},      {.insert_after_scene = true}, {.id_one = true},       {.return_null = true},
	{.small_stack = true},     {.signal_other_scene = true},
};

static ADD_TLS const struct mutant_shape *current_shape;

static obs_sceneitem_t *mutant(obs_scene_t *scene, obs_source_t *source)
{
	return mutant_body(current_shape, scene, source);
}

#undef signal_handler_signal

unsigned oracle_scene_add_probe(add_fn actual, const struct add_script *script);
unsigned oracle_scene_add_mutants(void);
unsigned oracle_scene_add_mutant_probe(unsigned index, const struct add_script *script);

/* Real-layout scenes, their sources and the items, fresh for each run; only
 * the fields the signal path reads are set. */
struct add_world {
	struct obs_source scene_sources[2];
	struct obs_source input;
	struct obs_scene scenes[2];
	struct obs_scene_item items[2];
};

static void run(struct add_log *log, add_fn fn, const struct add_script *s)
{
	struct add_world *w = calloc(1, sizeof(*w));
	if (!w)
		abort();
	for (int i = 0; i < 2; i++) {
		w->scene_sources[i].context.signals = (signal_handler_t *)&handlers[i];
		w->scenes[i].source = &w->scene_sources[i];
	}

	struct add_run state = {
		.log = log,
		.script = s,
		.scenes = {&w->scenes[0], &w->scenes[1]},
		.source = &w->input,
		.items = {&w->items[0], &w->items[1]},
	};
	current_run = &state;
	obs_scene_t *scene = s->null_scene ? NULL : &w->scenes[s->scene ? 1 : 0];
	obs_source_t *source = s->null_source ? NULL : &w->input;
	log->result = which(fn(scene, source));
	current_run = NULL;
	free(w);
}

/* Field by field: an entry may have padding (#6035). */
static bool entries_equal(const struct add_entry *x, const struct add_entry *y)
{
	if (x->op != y->op || x->a != y->a)
		return false;
	if (x->op == OP_ADD)
		return x->b == y->b && x->c == y->c && x->d == y->d;
	return x->name == y->name && x->cd_scene == y->cd_scene && x->cd_item == y->cd_item && x->fixed == y->fixed &&
	       x->capacity == y->capacity && x->size == y->size;
}

static bool logs_equal(const struct add_log *a, const struct add_log *b)
{
	if (a->count != b->count || a->result != b->result)
		return false;
	unsigned count = a->count < ADD_LOG_MAX ? a->count : ADD_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		if (!entries_equal(&a->entries[i], &b->entries[i]))
			return false;
	}
	return true;
}

/* Bit 0: the logs or results differ; bit 1: a log overflowed; bit 2: the
 * export kept or over-released the item's reference. */
static unsigned compare(add_fn expected, add_fn actual, const struct add_script *s, bool export)
{
	struct add_log logs[2];
	memset(logs, 0, sizeof(logs));
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > ADD_LOG_MAX || logs[1].count > ADD_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	/* The caller's reference to an added item (#7740), which the C does not
	 * give or release. */
	if (export && logs[1].added != logs[1].released)
		result |= 4;
	return result;
}

/* The original against `actual`, the Rust export. */
unsigned oracle_scene_add_probe(add_fn actual, const struct add_script *script)
{
	return compare(oracle_obs_scene_add, actual, script, true);
}

unsigned oracle_scene_add_mutants(void)
{
	return ADD_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_scene_add_mutant_probe(unsigned index, const struct add_script *script)
{
	if (index >= ADD_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_scene_add, mutant, script, false);
	current_shape = NULL;
	return result;
}
