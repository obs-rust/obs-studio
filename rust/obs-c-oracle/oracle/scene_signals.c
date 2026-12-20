/* Tier 3 (#7355): the unchanged signal_reorder() and signal_refresh() of
 * libobs/obs-scenes-signals.c.h, renamed oracle_signal_reorder() and
 * oracle_signal_refresh(), against the Rust exports
 * obs_scene_signal_reorder_run() and obs_scene_signal_refresh_run(), called
 * directly and through the static wrappers of the production adapter
 * (libobs/obs-scenes-signals-fields.c.h, compiled here under its own names).
 *
 * Every side runs the same script of signals on the same real-layout scenes
 * and items through the same recording stand-in for signal_parent(), which
 * logs the scene it got (or NULL), the command, the calldata's state (fixed,
 * capacity, size) and whether "scene" could be set in it, so the parent read,
 * the command, the fixed 128-byte stack and the one signal per call show.
 * Planted mutants of the originals run through the same probe. No
 * intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define SSIG_TLS __declspec(thread)
#else
#define SSIG_TLS _Thread_local
#endif

#define SSIG_ITEMS 3
#define SSIG_SCENES 2
#define SSIG_STEPS 6
#define SSIG_LOG_MAX 16

enum ssig_command {
	CMD_REORDER = 1,
	CMD_REFRESH,
	CMD_OTHER,
};

/* `struct Script` of scene_signals_parity.rs. Scenes are numbered from 1; 0
 * is NULL. */
struct ssig_script {
	/* Each item's parent. */
	uint32_t parents[SSIG_ITEMS];
	uint32_t steps;
	/* 0: signal_reorder(item arg), 1: signal_refresh(scene arg). */
	uint32_t op[SSIG_STEPS];
	uint32_t arg[SSIG_STEPS];
};

struct ssig_entry {
	uint32_t scene;
	uint32_t command;
	uint32_t fixed;
	uint64_t capacity;
	uint64_t size;
	uint32_t scene_set;
};

struct ssig_log {
	unsigned count;
	struct ssig_entry entries[SSIG_LOG_MAX];
};

struct ssig_run {
	struct ssig_log *log;
	struct obs_scene *scenes[SSIG_SCENES];
};

static SSIG_TLS struct ssig_run *current_run;

static uint32_t scene_index(obs_scene_t *scene)
{
	for (uint32_t i = 0; i < SSIG_SCENES; i++) {
		if (scene == current_run->scenes[i])
			return i + 1;
	}
	return scene ? 99u : 0u;
}

/* The stand-in every side signals through: logs what the original
 * signal_parent() is handed, then sets "scene" as it does (the signal itself
 * needs a live source, so it is not sent). */
static void ssig_rec_signal_parent(obs_scene_t *parent, const char *command, calldata_t *params)
{
	struct ssig_log *log = current_run->log;
	struct ssig_entry e;
	memset(&e, 0, sizeof(e));
	e.scene = scene_index(parent);
	if (strcmp(command, "reorder") == 0)
		e.command = CMD_REORDER;
	else if (strcmp(command, "refresh") == 0)
		e.command = CMD_REFRESH;
	else
		e.command = CMD_OTHER;
	e.fixed = params->fixed ? 1u : 0u;
	e.capacity = (uint64_t)params->capacity;
	e.size = (uint64_t)params->size;
	calldata_set_ptr(params, "scene", parent);
	e.scene_set = calldata_ptr(params, "scene") == (void *)parent ? 1u : 0u;
	if (log->count < SSIG_LOG_MAX)
		log->entries[log->count] = e;
	log->count++;
}

#define signal_parent ssig_rec_signal_parent

/* The production adapter the Rust exports call, under its real names; its
 * static wrappers are a third side of each probe. */
#include "libobs/obs-scenes-signals-fields.c.h"

/* The originals. */
#define signal_reorder oracle_signal_reorder
#define signal_refresh oracle_signal_refresh
#define signal_item_remove oracle_signal_item_remove
#include "libobs/obs-scenes-signals.c.h"
#undef signal_item_remove
#undef signal_refresh
#undef signal_reorder

typedef void (*reorder_fn)(struct obs_scene_item *item);
typedef void (*refresh_fn)(obs_scene_t *scene);

/* Planted mutants of the originals, each one change. */
enum mutant {
	/* Reorder signals "refresh". */
	MUT_REORDER_AS_REFRESH,
	/* Refresh signals "reorder". */
	MUT_REFRESH_AS_REORDER,
	/* Reorder signals NULL, not the parent. */
	MUT_REORDER_NULL,
	/* Reorder signals the first scene whatever the parent. */
	MUT_REORDER_FIRST_SCENE,
	/* Reorder skips a NULL parent. */
	MUT_REORDER_CHECKS_PARENT,
	/* A growable calldata, not the fixed stack. */
	MUT_NOT_FIXED,
	/* A 64-byte stack. */
	MUT_SMALL_STACK,
	/* Refresh signals twice. */
	MUT_REFRESH_TWICE,
	/* Refresh does nothing. */
	MUT_REFRESH_NONE,
	SSIG_MUTANTS,
};

static SSIG_TLS unsigned current_mutant;

static void mutant_signal(obs_scene_t *scene, const char *command)
{
	struct calldata params;
	uint8_t stack[128];

	if (current_mutant == MUT_NOT_FIXED) {
		calldata_init(&params);
		ssig_rec_signal_parent(scene, command, &params);
		calldata_free(&params);
		return;
	}
	calldata_init_fixed(&params, stack, current_mutant == MUT_SMALL_STACK ? 64 : sizeof(stack));
	ssig_rec_signal_parent(scene, command, &params);
}

static void mutant_signal_reorder(struct obs_scene_item *item)
{
	switch (current_mutant) {
	case MUT_REORDER_AS_REFRESH:
		mutant_signal(item->parent, "refresh");
		return;
	case MUT_REORDER_NULL:
		mutant_signal(NULL, "reorder");
		return;
	case MUT_REORDER_FIRST_SCENE:
		mutant_signal(current_run->scenes[0], "reorder");
		return;
	case MUT_REORDER_CHECKS_PARENT:
		if (!item->parent)
			return;
		mutant_signal(item->parent, "reorder");
		return;
	case MUT_NOT_FIXED:
	case MUT_SMALL_STACK:
		mutant_signal(item->parent, "reorder");
		return;
	default:
		oracle_signal_reorder(item);
	}
}

static void mutant_signal_refresh(obs_scene_t *scene)
{
	switch (current_mutant) {
	case MUT_REFRESH_AS_REORDER:
		mutant_signal(scene, "reorder");
		return;
	case MUT_REFRESH_TWICE:
		oracle_signal_refresh(scene);
		oracle_signal_refresh(scene);
		return;
	case MUT_REFRESH_NONE:
		return;
	case MUT_NOT_FIXED:
	case MUT_SMALL_STACK:
		mutant_signal(scene, "refresh");
		return;
	default:
		oracle_signal_refresh(scene);
	}
}

#undef signal_parent

static struct obs_scene *scene_arg(struct ssig_run *run, uint32_t index)
{
	return index >= 1 && index <= SSIG_SCENES ? run->scenes[index - 1] : NULL;
}

/* One run of the script on fresh scenes and items. */
static void run_one(reorder_fn reorder, refresh_fn refresh, const struct ssig_script *script, struct ssig_log *log)
{
	struct ssig_run run;
	memset(&run, 0, sizeof(run));
	memset(log, 0, sizeof(*log));
	run.log = log;

	for (size_t i = 0; i < SSIG_SCENES; i++) {
		run.scenes[i] = calloc(1, sizeof(struct obs_scene));
		if (!run.scenes[i])
			abort();
	}
	struct obs_scene_item *items[SSIG_ITEMS];
	for (size_t i = 0; i < SSIG_ITEMS; i++) {
		items[i] = calloc(1, sizeof(struct obs_scene_item));
		if (!items[i])
			abort();
		items[i]->parent = scene_arg(&run, script->parents[i]);
	}

	struct ssig_run *prev_run = current_run;
	current_run = &run;
	uint32_t steps = script->steps < SSIG_STEPS ? script->steps : SSIG_STEPS;
	for (uint32_t s = 0; s < steps; s++) {
		if (script->op[s] == 0)
			reorder(items[script->arg[s] % SSIG_ITEMS]);
		else
			refresh(scene_arg(&run, script->arg[s]));
	}
	current_run = prev_run;

	for (size_t i = 0; i < SSIG_ITEMS; i++)
		free(items[i]);
	for (size_t i = 0; i < SSIG_SCENES; i++)
		free(run.scenes[i]);
}

static bool same_entry(const struct ssig_entry *a, const struct ssig_entry *b)
{
	return a->scene == b->scene && a->command == b->command && a->fixed == b->fixed && a->capacity == b->capacity &&
	       a->size == b->size && a->scene_set == b->scene_set;
}

static bool same_log(const struct ssig_log *a, const struct ssig_log *b)
{
	if (a->count != b->count)
		return false;
	unsigned count = a->count < SSIG_LOG_MAX ? a->count : SSIG_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		if (!same_entry(&a->entries[i], &b->entries[i]))
			return false;
	}
	return true;
}

/* 0 when both agree. */
static unsigned compare(reorder_fn ra, refresh_fn fa, reorder_fn rb, refresh_fn fb, const struct ssig_script *script)
{
	struct ssig_log log_a;
	struct ssig_log log_b;
	run_one(ra, fa, script, &log_a);
	run_one(rb, fb, script, &log_b);
	return same_log(&log_a, &log_b) ? 0 : 1;
}

unsigned oracle_scene_signals_probe(reorder_fn reorder, refresh_fn refresh, const struct ssig_script *script);
unsigned oracle_scene_signals_mutants(void);
unsigned oracle_scene_signals_mutant_probe(unsigned index, const struct ssig_script *script);

/* The originals against the exports (bit 0) and the adapter's static
 * wrappers (bit 1). */
unsigned oracle_scene_signals_probe(reorder_fn reorder, refresh_fn refresh, const struct ssig_script *script)
{
	unsigned result = 0;
	result |= compare(oracle_signal_reorder, oracle_signal_refresh, reorder, refresh, script) << 0;
	result |= compare(oracle_signal_reorder, oracle_signal_refresh, signal_reorder, signal_refresh, script) << 1;
	return result;
}

unsigned oracle_scene_signals_mutants(void)
{
	return SSIG_MUTANTS;
}

/* The originals against planted mutant `index`; nonzero when it differs. */
unsigned oracle_scene_signals_mutant_probe(unsigned index, const struct ssig_script *script)
{
	if (index >= SSIG_MUTANTS)
		return 0;
	unsigned prev = current_mutant;
	current_mutant = index;
	unsigned result = compare(oracle_signal_reorder, oracle_signal_refresh, mutant_signal_reorder,
				  mutant_signal_refresh, script);
	current_mutant = prev;
	return result;
}
