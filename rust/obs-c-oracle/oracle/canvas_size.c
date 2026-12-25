/* Tier 3 (#7348): the unchanged canvas_getwidth() and canvas_getheight() of
 * libobs/obs-scenes-canvas-size.c.h, renamed oracle_canvas_getwidth() and
 * oracle_canvas_getheight(), against the Rust exports
 * obs_scene_canvas_width_run() and obs_scene_canvas_height_run(), called
 * directly and through the static wrappers of the production adapter
 * (libobs/obs-scenes-canvas-size-fields.c.h, compiled here under its own
 * names).
 *
 * Both read the same real-layout canvas and weak reference. The original
 * goes through recording stand-ins for obs_weak_canvas_get_canvas() (NULL for
 * a NULL reference or a gone canvas) and obs_canvas_release(). The release
 * stand-in overwrites the canvas's base size, so a read after the release
 * shows, and the strong count the stand-ins keep must be back at 0 after each
 * call. Each stand-in call is logged with its argument and answer, then the
 * size and the count. Planted mutants of the original are compared with it on
 * the whole log.
 *
 * Intentional difference (#7763): the exports take no strong reference, so
 * they call neither stand-in. They are compared on the size and on what they
 * leave: the strong count, the weak reference and the canvas's size. A gone
 * canvas is freed memory for them. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define CSIZE_TLS __declspec(thread)
#else
#define CSIZE_TLS _Thread_local
#endif

#define CSIZE_LOG_MAX 8
#define CSIZE_CLOBBER 0xdeadbeefu

enum csize_op {
	OP_UPGRADE = 1,
	OP_RELEASE,
	OP_SIZE,
	OP_STRONG,
	OP_WEAK_CHANGED,
};

/* `struct Script` of canvas_size_parity.rs. */
struct csize_script {
	/* The reference passed: NULL or the canvas's. */
	bool weak;
	/* The canvas is still there. */
	bool alive;
	uint32_t cx;
	uint32_t cy;
};

/* `a`: the argument as an index (0 NULL, 1 the reference, 2 the canvas, 99
 * anything else); `d`: the answer. */
struct csize_entry {
	unsigned op;
	unsigned a;
	int64_t d;
};

struct csize_log {
	unsigned count;
	struct csize_entry entries[CSIZE_LOG_MAX];
};

struct csize_run {
	struct csize_log *log;
	const struct csize_script *script;
	struct obs_canvas *canvas;
	/* The weak reference; only the exports look into it. */
	struct obs_weak_canvas weak;
	long strong;
};

static CSIZE_TLS struct csize_run *current_run;

static unsigned which(const void *ptr)
{
	struct csize_run *run = current_run;
	if (!ptr)
		return 0;
	if (ptr == &run->weak)
		return 1;
	if (ptr == run->canvas)
		return 2;
	return 99;
}

static void record(unsigned op, const void *a, int64_t d)
{
	struct csize_log *log = current_run->log;
	if (log->count < CSIZE_LOG_MAX) {
		struct csize_entry *e = &log->entries[log->count];
		memset(e, 0, sizeof(*e));
		e->op = op;
		e->a = which(a);
		e->d = d;
	}
	log->count++;
}

/* The stand-ins both sides upgrade and release through. */
static obs_canvas_t *csize_rec_upgrade(obs_weak_canvas_t *weak)
{
	struct csize_run *run = current_run;
	obs_canvas_t *canvas = NULL;
	if (which(weak) == 1 && run->script->alive) {
		canvas = run->canvas;
		run->strong++;
	}
	record(OP_UPGRADE, weak, which(canvas));
	return canvas;
}

static void csize_rec_release(obs_canvas_t *canvas)
{
	struct csize_run *run = current_run;
	record(OP_RELEASE, canvas, 0);
	if (canvas == run->canvas) {
		run->strong--;
		canvas->ovi.base_width = CSIZE_CLOBBER;
		canvas->ovi.base_height = CSIZE_CLOBBER;
	}
}

#define obs_weak_canvas_get_canvas csize_rec_upgrade
#define obs_canvas_release csize_rec_release

/* The production adapter the Rust exports call, under its real names; its
 * static wrappers are a third side of each probe. */
#include "libobs/obs-scenes-canvas-size-fields.c.h"

/* The originals. */
#define canvas_getwidth oracle_canvas_getwidth
#define canvas_getheight oracle_canvas_getheight
#include "libobs/obs-scenes-canvas-size.c.h"
#undef canvas_getheight
#undef canvas_getwidth

typedef uint32_t (*size_fn)(obs_weak_canvas_t *weak);

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	/* Releases before it reads. */
	bool release_first;
	/* Never releases. */
	bool no_release;
	/* Releases the NULL a gone canvas answers. */
	bool release_gone;
	/* Reads the other axis. */
	bool other_axis;
	/* Upgrades twice and releases once. */
	bool double_upgrade;
	/* Answers 1 for a gone canvas. */
	bool gone_one;
};

#define CSIZE_MUTANTS 6

static const struct mutant_shape shapes[CSIZE_MUTANTS] = {
	{.release_first = true}, {.no_release = true},     {.release_gone = true},
	{.other_axis = true},    {.double_upgrade = true}, {.gone_one = true},
};

static CSIZE_TLS const struct mutant_shape *current_shape;
static CSIZE_TLS bool mutant_height;

static uint32_t mutant_size(obs_weak_canvas_t *weak)
{
	const struct mutant_shape *m = current_shape;
	obs_canvas_t *canvas = csize_rec_upgrade(weak);
	if (m->double_upgrade)
		(void)csize_rec_upgrade(weak);
	if (!canvas) {
		if (m->release_gone)
			csize_rec_release(canvas);
		return m->gone_one ? 1 : 0;
	}
	if (m->release_first)
		csize_rec_release(canvas);
	bool height = m->other_axis ? !mutant_height : mutant_height;
	uint32_t size = height ? canvas->ovi.base_height : canvas->ovi.base_width;
	if (!m->release_first && !m->no_release)
		csize_rec_release(canvas);
	return size;
}

#undef obs_canvas_release
#undef obs_weak_canvas_get_canvas

/* One call of `fn` on a fresh canvas built from the script; the size and the
 * strong count go last in the log. */
static void run_one(size_fn fn, const struct csize_script *script, struct csize_log *log)
{
	struct csize_run run;
	memset(&run, 0, sizeof(run));
	memset(log, 0, sizeof(*log));
	run.log = log;
	run.script = script;

	struct obs_canvas *canvas = calloc(1, sizeof(*canvas));
	if (!canvas)
		abort();
	canvas->ovi.base_width = script->cx;
	canvas->ovi.base_height = script->cy;
	run.weak.canvas = canvas;
	run.weak.ref.refs = script->alive ? 0 : -1;
	const struct obs_weak_canvas weak_before = run.weak;
	run.canvas = canvas;

	struct csize_run *prev_run = current_run;
	current_run = &run;

	uint32_t size = fn(script->weak ? &run.weak : NULL);
	record(OP_SIZE, NULL, size);
	record(OP_STRONG, NULL, run.strong);
	if (memcmp(&run.weak, &weak_before, sizeof(weak_before)) != 0)
		record(OP_WEAK_CHANGED, NULL, 0);

	current_run = prev_run;
	free(canvas);
}

/* The size and the strong count, the last two entries. */
static bool same_state(const struct csize_log *a, const struct csize_log *b)
{
	if (a->count < 2 || b->count != 2)
		return false;
	for (unsigned i = 1; i <= 2; i++) {
		const struct csize_entry *x = &a->entries[a->count - i];
		const struct csize_entry *y = &b->entries[b->count - i];
		if (x->op != y->op || x->d != y->d)
			return false;
	}
	return true;
}

static bool same_log(const struct csize_log *a, const struct csize_log *b)
{
	if (a->count != b->count)
		return false;
	unsigned count = a->count < CSIZE_LOG_MAX ? a->count : CSIZE_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct csize_entry *x = &a->entries[i];
		const struct csize_entry *y = &b->entries[i];
		if (x->op != y->op || x->a != y->a || x->d != y->d)
			return false;
	}
	return true;
}

/* 0 when both agree. */
static unsigned compare(size_fn a, size_fn b, const struct csize_script *script)
{
	struct csize_log log_a;
	struct csize_log log_b;
	run_one(a, script, &log_a);
	run_one(b, script, &log_b);
	return same_log(&log_a, &log_b) ? 0 : 1;
}

/* 0 when the export answers and leaves what the original does. */
static unsigned compare_export(size_fn original, size_fn export, const struct csize_script *script)
{
	struct csize_log log_a;
	struct csize_log log_b;
	run_one(original, script, &log_a);
	run_one(export, script, &log_b);
	return same_state(&log_a, &log_b) ? 0 : 1;
}

static uint32_t mutant_width(obs_weak_canvas_t *weak)
{
	mutant_height = false;
	return mutant_size(weak);
}

static uint32_t mutant_height_fn(obs_weak_canvas_t *weak)
{
	mutant_height = true;
	return mutant_size(weak);
}

unsigned oracle_canvas_size_probe(size_fn width, size_fn height, const struct csize_script *script);
unsigned oracle_canvas_size_mutants(void);
unsigned oracle_canvas_size_mutant_probe(unsigned index, const struct csize_script *script);

/* The originals against the exports and the adapter's wrappers: bit 0 the
 * width export, bit 1 the height export, bit 2 the width wrapper, bit 3 the
 * height wrapper. */
unsigned oracle_canvas_size_probe(size_fn width, size_fn height, const struct csize_script *script)
{
	unsigned result = 0;
	result |= compare_export(oracle_canvas_getwidth, width, script) << 0;
	result |= compare_export(oracle_canvas_getheight, height, script) << 1;
	result |= compare_export(oracle_canvas_getwidth, canvas_getwidth, script) << 2;
	result |= compare_export(oracle_canvas_getheight, canvas_getheight, script) << 3;
	return result;
}

unsigned oracle_canvas_size_mutants(void)
{
	return CSIZE_MUTANTS;
}

/* The originals against planted mutant `index` on both axes; nonzero when
 * it differs. */
unsigned oracle_canvas_size_mutant_probe(unsigned index, const struct csize_script *script)
{
	if (index >= CSIZE_MUTANTS)
		return 0;
	const struct mutant_shape *prev = current_shape;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_canvas_getwidth, mutant_width, script);
	result |= compare(oracle_canvas_getheight, mutant_height_fn, script);
	current_shape = prev;
	return result;
}
