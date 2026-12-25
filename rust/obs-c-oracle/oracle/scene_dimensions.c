/* Tier 3 (#7264): the unchanged get_scene_dimensions() of
 * libobs/obs-scenes-scene-dimensions.c.h, renamed
 * oracle_get_scene_dimensions(), against the Rust export
 * obs_scene_dimensions_run().
 *
 * Both read the same real-layout item, parent scene and scene source, with
 * the same parent, group flag and weak canvas reference, and the same main
 * canvas and mix, which stand in for the core's (obs is a thread-local
 * stand-in core here). The canvas base sizes and the scene sizes come through
 * the same recording stand-ins for canvas_getwidth(), canvas_getheight(),
 * scene_getwidth() and scene_getheight(); the export reaches them through the
 * production adapter (libobs/obs-scenes-scene-dimensions-fields.c.h,
 * compiled here under its own names). The canvas_getwidth() stand-in can
 * point the scene's source at another weak reference, so the reference read
 * again for the height is observed. Each stand-in call is logged with its
 * argument and answer, then both outputs as bit patterns. Planted mutants of
 * the original run through the same probe. Intentional
 * difference (#7743): the export holds a weak canvas reference of its own for
 * each read. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define SDIM_TLS __declspec(thread)
#else
#define SDIM_TLS _Thread_local
#endif

#define SDIM_LOG_MAX 8

enum sdim_op {
	OP_CANVAS_WIDTH = 1,
	OP_CANVAS_HEIGHT,
	OP_SCENE_WIDTH,
	OP_SCENE_HEIGHT,
	OP_X,
	OP_Y,
};

/* `struct Script` of scene_dimensions_parity.rs. */
struct sdim_script {
	/* The item has a parent scene. */
	bool parent;
	bool group;
	/* The scene's source's weak canvas reference: 0 NULL, 1 or 2 one of two
	 * references; `after_width` is what canvas_getwidth() leaves there. */
	uint8_t canvas;
	uint8_t after_width;
	/* What canvas_getwidth() and canvas_getheight() answer for each
	 * reference (0 for a canvas that is gone). */
	uint32_t canvas_cx[2];
	uint32_t canvas_cy[2];
	/* What scene_getwidth() and scene_getheight() answer. */
	uint32_t scene_cx;
	uint32_t scene_cy;
	/* The core has a main canvas, which has a mix, with these base sizes. */
	bool main_canvas;
	bool mix;
	uint32_t mix_cx;
	uint32_t mix_cy;
	/* The main canvas's own base size, which no branch reads. */
	uint32_t main_cx;
	uint32_t main_cy;
};

/* `a`: the argument as an index (0 NULL, 1 the scene, 10 and 11 the weak
 * references, 99 anything else); `d`: the answer or the bit pattern. */
struct sdim_entry {
	unsigned op;
	unsigned a;
	int64_t d;
};

struct sdim_log {
	unsigned count;
	struct sdim_entry entries[SDIM_LOG_MAX];
};

struct sdim_run {
	/* The weak references the Rust side holds (#7743); the C reads the
	 * source's own. */
	int own_weak;
	struct sdim_log *log;
	const struct sdim_script *script;
	struct obs_scene *scene;
	struct obs_source *source;
	/* Two weak references, never dereferenced. */
	char weak[2];
};

static SDIM_TLS struct sdim_run *current_run;
static SDIM_TLS struct obs_core *sdim_obs;

static obs_weak_canvas_t *weak_ref(uint8_t index)
{
	return index ? (obs_weak_canvas_t *)&current_run->weak[(index - 1) & 1] : NULL;
}

static unsigned which(const void *ptr)
{
	struct sdim_run *run = current_run;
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
	struct sdim_log *log = current_run->log;
	if (log->count < SDIM_LOG_MAX) {
		struct sdim_entry *e = &log->entries[log->count];
		memset(e, 0, sizeof(*e));
		e->op = op;
		e->a = which(a);
		e->d = d;
	}
	log->count++;
}

/* The stand-ins both sides read the canvas and scene sizes through. */
static obs_weak_canvas_t *sdim_own_weak(const obs_source_t *source)
{
	if (source->canvas)
		current_run->own_weak++;
	return source->canvas;
}

static void sdim_release_weak(obs_weak_canvas_t *weak)
{
	if (weak)
		current_run->own_weak--;
}

static uint32_t sdim_rec_canvas_width(obs_weak_canvas_t *weak)
{
	unsigned index = which(weak);
	uint32_t cx = index >= 10 ? current_run->script->canvas_cx[index - 10] : 0;
	record(OP_CANVAS_WIDTH, weak, cx);
	current_run->source->canvas = weak_ref(current_run->script->after_width);
	return cx;
}

static uint32_t sdim_rec_canvas_height(obs_weak_canvas_t *weak)
{
	unsigned index = which(weak);
	uint32_t cy = index >= 10 ? current_run->script->canvas_cy[index - 10] : 0;
	record(OP_CANVAS_HEIGHT, weak, cy);
	return cy;
}

uint32_t sdim_rec_scene_width(void *data);
uint32_t sdim_rec_scene_width(void *data)
{
	uint32_t cx = current_run->script->scene_cx;
	record(OP_SCENE_WIDTH, data, cx);
	return cx;
}

uint32_t sdim_rec_scene_height(void *data);
uint32_t sdim_rec_scene_height(void *data)
{
	uint32_t cy = current_run->script->scene_cy;
	record(OP_SCENE_HEIGHT, data, cy);
	return cy;
}

#define obs sdim_obs
#define canvas_getwidth sdim_rec_canvas_width
#define canvas_getheight sdim_rec_canvas_height
#define scene_getwidth sdim_rec_scene_width
#define scene_getheight sdim_rec_scene_height

/* The production adapter the Rust export calls, under its real names. */
#define obs_source_canvas_getter_weak sdim_own_weak
#define obs_weak_canvas_release sdim_release_weak
#include "libobs/obs-scenes-scene-dimensions-fields.c.h"
#undef obs_weak_canvas_release
#undef obs_source_canvas_getter_weak

/* The original. */
#define get_scene_dimensions oracle_get_scene_dimensions
#include "libobs/obs-scenes-scene-dimensions.c.h"
#undef get_scene_dimensions

typedef void (*dimensions_fn)(const obs_sceneitem_t *item, float *x, float *y);

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	/* A group with no canvas asks its scene, not the main mix. */
	bool group_asks_scene;
	/* An item with no parent answers 0x0. */
	bool orphan_zero;
	/* A group with a canvas reads the main mix. */
	bool group_canvas_mix;
	/* A canvas answering 0 falls back to the main mix. */
	bool zero_falls_back;
	/* The height reads the reference the width read. */
	bool height_reuses_ref;
	/* The width reads the mix's base height. */
	bool mix_axis;
	/* The main canvas's own base size instead of its mix's. */
	bool main_canvas_size;
	/* A plain scene with a canvas reads the canvas, not the scene. */
	bool scene_reads_canvas;
	/* Any parent with no canvas reads the main mix. */
	bool no_group_check;
	/* The height reads the canvas's width. */
	bool canvas_axis;
};

#define SDIM_MUTANTS 10

static const struct mutant_shape shapes[SDIM_MUTANTS] = {
	{.group_asks_scene = true},  {.orphan_zero = true}, {.group_canvas_mix = true}, {.zero_falls_back = true},
	{.height_reuses_ref = true}, {.mix_axis = true},    {.main_canvas_size = true}, {.scene_reads_canvas = true},
	{.no_group_check = true},    {.canvas_axis = true},
};

static SDIM_TLS const struct mutant_shape *current_shape;

static void mutant_main(float *x, float *y)
{
	const struct mutant_shape *m = current_shape;
	const obs_canvas_t *canvas = sdim_obs->data.main_canvas;
	if (m->main_canvas_size) {
		*x = canvas ? (float)canvas->ovi.base_width : 0.0f;
		*y = canvas ? (float)canvas->ovi.base_height : 0.0f;
		return;
	}
	const struct obs_core_video_mix *mix = canvas ? canvas->mix : NULL;
	*x = mix ? (float)(m->mix_axis ? mix->ovi.base_height : mix->ovi.base_width) : 0.0f;
	*y = mix ? (float)mix->ovi.base_height : 0.0f;
}

static void mutant_dimensions(const obs_sceneitem_t *item, float *x, float *y)
{
	const struct mutant_shape *m = current_shape;
	obs_scene_t *parent = item->parent;
	if (!parent) {
		if (m->orphan_zero) {
			*x = 0.0f;
			*y = 0.0f;
			return;
		}
		mutant_main(x, y);
		return;
	}
	bool group = m->no_group_check ? true : parent->is_group;
	if (group && !parent->source->canvas && !m->group_asks_scene) {
		mutant_main(x, y);
	} else if (group && parent->source->canvas) {
		if (m->group_canvas_mix) {
			mutant_main(x, y);
			return;
		}
		obs_weak_canvas_t *weak = parent->source->canvas;
		uint32_t cx = sdim_rec_canvas_width(weak);
		obs_weak_canvas_t *again = m->height_reuses_ref ? weak : parent->source->canvas;
		uint32_t cy = m->canvas_axis ? sdim_rec_canvas_width(again) : sdim_rec_canvas_height(again);
		if (m->zero_falls_back && !cx && !cy) {
			mutant_main(x, y);
			return;
		}
		*x = (float)cx;
		*y = (float)cy;
	} else if (m->scene_reads_canvas && parent->source->canvas) {
		*x = (float)sdim_rec_canvas_width(parent->source->canvas);
		*y = (float)sdim_rec_canvas_height(parent->source->canvas);
	} else {
		*x = (float)sdim_rec_scene_width(parent);
		*y = (float)sdim_rec_scene_height(parent);
	}
}

#undef scene_getheight
#undef scene_getwidth
#undef canvas_getheight
#undef canvas_getwidth
#undef obs

static int64_t float_bits(float f)
{
	uint32_t u;
	memcpy(&u, &f, sizeof(u));
	return (int64_t)u;
}

/* One call of `fn` on a fresh item, scene, source, core, main canvas and mix
 * built from the script; the outputs go last in the log. */
static void run_one(dimensions_fn fn, const struct sdim_script *script, struct sdim_log *log)
{
	struct sdim_run run;
	memset(&run, 0, sizeof(run));
	memset(log, 0, sizeof(*log));
	run.log = log;
	run.script = script;

	struct obs_scene_item *item = calloc(1, sizeof(*item));
	struct obs_scene *scene = calloc(1, sizeof(*scene));
	struct obs_source *source = calloc(1, sizeof(*source));
	struct obs_core *core = calloc(1, sizeof(*core));
	struct obs_canvas *main_canvas = calloc(1, sizeof(*main_canvas));
	struct obs_core_video_mix *mix = calloc(1, sizeof(*mix));
	if (!item || !scene || !source || !core || !main_canvas || !mix)
		abort();

	struct sdim_run *prev_run = current_run;
	struct obs_core *prev_obs = sdim_obs;
	current_run = &run;
	sdim_obs = core;

	run.scene = scene;
	run.source = source;
	item->parent = script->parent ? scene : NULL;
	scene->source = source;
	scene->is_group = script->group;
	source->canvas = weak_ref(script->canvas);
	core->data.main_canvas = script->main_canvas ? main_canvas : NULL;
	main_canvas->ovi.base_width = script->main_cx;
	main_canvas->ovi.base_height = script->main_cy;
	main_canvas->mix = script->mix ? mix : NULL;
	mix->ovi.base_width = script->mix_cx;
	mix->ovi.base_height = script->mix_cy;

	/* Poisoned outputs, so an unwritten one shows. */
	float x = -1.5f;
	float y = -2.5f;
	fn(item, &x, &y);
	record(OP_X, NULL, float_bits(x));
	record(OP_Y, NULL, float_bits(y));

	if (run.own_weak != 0) {
		fprintf(stderr, "%d weak canvas references left\n", run.own_weak);
		abort();
	}

	sdim_obs = prev_obs;
	current_run = prev_run;

	free(mix);
	free(main_canvas);
	free(core);
	free(source);
	free(scene);
	free(item);
}

static bool same_log(const struct sdim_log *a, const struct sdim_log *b)
{
	if (a->count != b->count)
		return false;
	unsigned count = a->count < SDIM_LOG_MAX ? a->count : SDIM_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct sdim_entry *x = &a->entries[i];
		const struct sdim_entry *y = &b->entries[i];
		if (x->op != y->op || x->a != y->a || x->d != y->d)
			return false;
	}
	return true;
}

/* 0 when both agree. */
static unsigned compare(dimensions_fn a, dimensions_fn b, const struct sdim_script *script)
{
	struct sdim_log log_a;
	struct sdim_log log_b;
	run_one(a, script, &log_a);
	run_one(b, script, &log_b);
	return same_log(&log_a, &log_b) ? 0 : 1;
}

unsigned oracle_scene_dimensions_probe(dimensions_fn fn, const struct sdim_script *script);
unsigned oracle_scene_dimensions_mutants(void);
unsigned oracle_scene_dimensions_mutant_probe(unsigned index, const struct sdim_script *script);

/* The original against the export. */
unsigned oracle_scene_dimensions_probe(dimensions_fn fn, const struct sdim_script *script)
{
	return compare(oracle_get_scene_dimensions, fn, script);
}

unsigned oracle_scene_dimensions_mutants(void)
{
	return SDIM_MUTANTS;
}

/* The original against planted mutant `index`; nonzero when it differs. */
unsigned oracle_scene_dimensions_mutant_probe(unsigned index, const struct sdim_script *script)
{
	if (index >= SDIM_MUTANTS)
		return 0;
	const struct mutant_shape *prev = current_shape;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_get_scene_dimensions, mutant_dimensions, script);
	current_shape = prev;
	return result;
}
