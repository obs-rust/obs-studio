/* Tier 3 (#6289): the unchanged scene_getwidth() and scene_getheight() of
 * libobs/obs-scene-size.c.h, renamed oracle_scene_getwidth() and
 * oracle_scene_getheight(), against the Rust exports.
 *
 * Both read the same real-layout scene and source, with the same custom-size
 * flag, stored size and weak canvas reference, and the same main canvas and
 * mix, which stand in for the core's (obs is a thread-local stand-in core
 * here). The stored size and the canvas's base size come through the same
 * recording stand-ins for scene_load_cx(), scene_load_cy(),
 * canvas_getwidth() and canvas_getheight(); the exports reach them through
 * the production adapter (libobs/obs-scene-size-fields.c.h, compiled here
 * under its own names, the one definition of each step in the oracle
 * library). Each stand-in call is logged with its argument, then the answer.
 * Planted mutants of the original run through the same probe. Intentional
 * difference (#7743): the exports hold a weak canvas reference of their own
 * for the read. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define SSZ_TLS __declspec(thread)
#else
#define SSZ_TLS _Thread_local
#endif

#define SSZ_LOG_MAX 8

enum ssz_op {
	OP_LOAD_CX = 1,
	OP_LOAD_CY,
	OP_CANVAS_WIDTH,
	OP_CANVAS_HEIGHT,
	OP_ANSWER,
};

/* The call as the Rust test passes it. */
struct ssz_script {
	bool custom;
	uint32_t cx;
	uint32_t cy;
	/* The scene's source's weak canvas reference: 0 NULL, 1 or 2 one of
	 * two references. */
	uint8_t canvas;
	/* What canvas_getwidth() and canvas_getheight() answer for it (0 for
	 * a canvas that is gone). */
	uint32_t canvas_cx;
	uint32_t canvas_cy;
	/* The main canvas has a mix, with this base size. */
	bool mix;
	uint32_t mix_cx;
	uint32_t mix_cy;
	/* The main canvas's own base size, which no branch reads. */
	uint32_t main_cx;
	uint32_t main_cy;
};

/* `a`: the argument as an index (0 NULL, 1 the scene, 10 and 11 the weak
 * references, 99 anything else); `d`: the answer. */
struct ssz_entry {
	unsigned op;
	unsigned a;
	int64_t d;
};

struct ssz_log {
	unsigned count;
	struct ssz_entry entries[SSZ_LOG_MAX];
};

struct ssz_run {
	/* The weak references the Rust side holds (#7743); the C reads the
	 * source's own. */
	int own_weak;
	struct ssz_log *log;
	const struct ssz_script *script;
	struct obs_scene *scene;
	/* Two weak references, never dereferenced. */
	char weak[2];
};

static SSZ_TLS struct ssz_run *current_run;
static SSZ_TLS struct obs_core *ssz_obs;

static unsigned which(const void *ptr)
{
	struct ssz_run *run = current_run;
	if (!ptr)
		return 0;
	if (ptr == run->scene)
		return 1;
	if (ptr == &run->weak[0])
		return 10;
	if (ptr == &run->weak[1])
		return 11;
	return 99;
}

static void record(unsigned op, const void *a, int64_t d)
{
	struct ssz_log *log = current_run->log;
	if (log->count < SSZ_LOG_MAX) {
		struct ssz_entry *e = &log->entries[log->count];
		memset(e, 0, sizeof(*e));
		e->op = op;
		e->a = which(a);
		e->d = d;
	}
	log->count++;
}

/* The stand-ins both sides read the stored and the canvas size through. */
static inline uint32_t ssz_rec_load_cx(const struct obs_scene *scene)
{
	uint32_t cx = (uint32_t)os_atomic_load_long(&scene->cx);
	record(OP_LOAD_CX, scene, cx);
	return cx;
}

static inline uint32_t ssz_rec_load_cy(const struct obs_scene *scene)
{
	uint32_t cy = (uint32_t)os_atomic_load_long(&scene->cy);
	record(OP_LOAD_CY, scene, cy);
	return cy;
}

static obs_weak_canvas_t *ssz_own_weak(const obs_source_t *source)
{
	if (source->canvas)
		current_run->own_weak++;
	return source->canvas;
}

static void ssz_release_weak(obs_weak_canvas_t *weak)
{
	if (weak)
		current_run->own_weak--;
}

static uint32_t ssz_rec_canvas_width(obs_weak_canvas_t *weak)
{
	uint32_t cx = current_run->script->canvas_cx;
	record(OP_CANVAS_WIDTH, weak, cx);
	return cx;
}

static uint32_t ssz_rec_canvas_height(obs_weak_canvas_t *weak)
{
	uint32_t cy = current_run->script->canvas_cy;
	record(OP_CANVAS_HEIGHT, weak, cy);
	return cy;
}

#define obs ssz_obs
#define scene_load_cx ssz_rec_load_cx
#define scene_load_cy ssz_rec_load_cy
#define canvas_getwidth ssz_rec_canvas_width
#define canvas_getheight ssz_rec_canvas_height

/* The production adapter the Rust exports call, under its real names. */
#define obs_source_canvas_getter_weak ssz_own_weak
#define obs_weak_canvas_release ssz_release_weak
#include "libobs/obs-scene-size-fields.c.h"
#undef obs_weak_canvas_release
#undef obs_source_canvas_getter_weak

/* The original. */
#define scene_getwidth oracle_scene_getwidth
#define scene_getheight oracle_scene_getheight
#include "libobs/obs-scene-size.c.h"
#undef scene_getheight
#undef scene_getwidth

typedef uint32_t (*size_fn)(void *data);

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	/* The canvas checked before the custom size. */
	bool canvas_first;
	/* The custom size not checked. */
	bool no_custom;
	/* A canvas answering 0 falls back to the main mix. */
	bool zero_falls_back;
	/* The width reads the stored cy. */
	bool stored_axis;
	/* The width reads the canvas's height. */
	bool canvas_axis;
	/* The width reads the mix's base height. */
	bool mix_axis;
	/* The main canvas's own base size instead of its mix's. */
	bool main_canvas_size;
	/* No main mix branch: 0 with no canvas. */
	bool no_mix;
};

#define SSZ_MUTANTS 8

static const struct mutant_shape shapes[SSZ_MUTANTS] = {
	{.canvas_first = true}, {.no_custom = true}, {.zero_falls_back = true},  {.stored_axis = true},
	{.canvas_axis = true},  {.mix_axis = true},  {.main_canvas_size = true}, {.no_mix = true},
};

static SSZ_TLS const struct mutant_shape *current_shape;

static uint32_t mutant_size(void *data, bool height)
{
	const struct mutant_shape *m = current_shape;
	obs_scene_t *scene = data;
	bool flip_stored = height != m->stored_axis;
	bool flip_canvas = height != m->canvas_axis;
	bool flip_mix = height != m->mix_axis;

	if (m->canvas_first && scene->source->canvas)
		return flip_canvas ? ssz_rec_canvas_height(scene->source->canvas)
				   : ssz_rec_canvas_width(scene->source->canvas);
	if (!m->no_custom && os_atomic_load_bool(&scene->custom_size))
		return flip_stored ? ssz_rec_load_cy(scene) : ssz_rec_load_cx(scene);
	if (scene->source->canvas) {
		uint32_t size = flip_canvas ? ssz_rec_canvas_height(scene->source->canvas)
					    : ssz_rec_canvas_width(scene->source->canvas);
		if (!m->zero_falls_back || size)
			return size;
	}
	if (m->main_canvas_size)
		return flip_mix ? ssz_obs->data.main_canvas->ovi.base_height
				: ssz_obs->data.main_canvas->ovi.base_width;
	if (!m->no_mix && ssz_obs->data.main_canvas->mix)
		return flip_mix ? ssz_obs->data.main_canvas->mix->ovi.base_height
				: ssz_obs->data.main_canvas->mix->ovi.base_width;
	return 0;
}

static uint32_t mutant_width(void *data)
{
	return mutant_size(data, false);
}

static uint32_t mutant_height(void *data)
{
	return mutant_size(data, true);
}

#undef canvas_getheight
#undef canvas_getwidth
#undef scene_load_cy
#undef scene_load_cx
#undef obs

/* One call of `fn` on a fresh scene, source, core, main canvas and mix built
 * from the script; the answer goes last in the log. */
static void run_one(size_fn fn, const struct ssz_script *script, struct ssz_log *log)
{
	struct ssz_run run;
	memset(&run, 0, sizeof(run));
	memset(log, 0, sizeof(*log));
	run.log = log;
	run.script = script;

	struct obs_scene *scene = calloc(1, sizeof(*scene));
	struct obs_source *source = calloc(1, sizeof(*source));
	struct obs_core *core = calloc(1, sizeof(*core));
	struct obs_canvas *main_canvas = calloc(1, sizeof(*main_canvas));
	struct obs_core_video_mix *mix = calloc(1, sizeof(*mix));
	if (!scene || !source || !core || !main_canvas || !mix)
		abort();

	run.scene = scene;
	scene->source = source;
	os_atomic_set_bool(&scene->custom_size, script->custom);
	os_atomic_set_long(&scene->cx, (long)script->cx);
	os_atomic_set_long(&scene->cy, (long)script->cy);
	source->canvas = script->canvas ? (obs_weak_canvas_t *)&run.weak[(script->canvas - 1) & 1] : NULL;
	core->data.main_canvas = main_canvas;
	main_canvas->ovi.base_width = script->main_cx;
	main_canvas->ovi.base_height = script->main_cy;
	main_canvas->mix = script->mix ? mix : NULL;
	mix->ovi.base_width = script->mix_cx;
	mix->ovi.base_height = script->mix_cy;

	struct ssz_run *prev_run = current_run;
	struct obs_core *prev_obs = ssz_obs;
	current_run = &run;
	ssz_obs = core;
	uint32_t answer = fn(scene);
	record(OP_ANSWER, NULL, answer);
	if (run.own_weak != 0) {
		fprintf(stderr, "%d weak canvas references left\n", run.own_weak);
		abort();
	}

	ssz_obs = prev_obs;
	current_run = prev_run;

	free(mix);
	free(main_canvas);
	free(core);
	free(source);
	free(scene);
}

static bool same_log(const struct ssz_log *a, const struct ssz_log *b)
{
	if (a->count != b->count)
		return false;
	unsigned count = a->count < SSZ_LOG_MAX ? a->count : SSZ_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct ssz_entry *x = &a->entries[i];
		const struct ssz_entry *y = &b->entries[i];
		if (x->op != y->op || x->a != y->a || x->d != y->d)
			return false;
	}
	return true;
}

/* 0 when both pairs agree; bit 0 the widths differ, bit 1 the heights. */
static unsigned compare(size_fn width_a, size_fn height_a, size_fn width_b, size_fn height_b,
			const struct ssz_script *script)
{
	struct ssz_log a;
	struct ssz_log b;
	unsigned result = 0;
	run_one(width_a, script, &a);
	run_one(width_b, script, &b);
	if (!same_log(&a, &b))
		result |= 1;
	run_one(height_a, script, &a);
	run_one(height_b, script, &b);
	if (!same_log(&a, &b))
		result |= 2;
	return result;
}

unsigned oracle_scene_size_probe(size_fn width, size_fn height, const struct ssz_script *script);
unsigned oracle_scene_size_mutants(void);
unsigned oracle_scene_size_mutant_probe(unsigned index, const struct ssz_script *script);

/* The original against the exports. */
unsigned oracle_scene_size_probe(size_fn width, size_fn height, const struct ssz_script *script)
{
	return compare(oracle_scene_getwidth, oracle_scene_getheight, width, height, script);
}

unsigned oracle_scene_size_mutants(void)
{
	return SSZ_MUTANTS;
}

/* The original against planted mutant `index`; nonzero when it differs. */
unsigned oracle_scene_size_mutant_probe(unsigned index, const struct ssz_script *script)
{
	if (index >= SSZ_MUTANTS)
		return 0;
	const struct mutant_shape *prev = current_shape;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_scene_getwidth, oracle_scene_getheight, mutant_width, mutant_height, script);
	current_shape = prev;
	return result;
}
