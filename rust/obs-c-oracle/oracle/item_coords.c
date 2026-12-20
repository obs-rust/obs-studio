/* Tier 3 (#7344): the unchanged scene item coordinate wrappers of
 * libobs/obs-scenes-item-coords.c.h, renamed icrd_orig_*(), against the Rust
 * exports obs_scene_item_coords_*().
 *
 * Both run on the same real-layout item and parent scene, with the same
 * group and nested-scene flags, parent group flag, scale and scale_ref. The
 * canvas size comes through the same recording stand-in for
 * get_scene_dimensions(), which the export reaches through the production
 * adapter (libobs/obs-scenes-item-coords-fields.c.h, compiled here under its
 * own names). The originals convert with the C originals of
 * obs-scene-coords.c.h (oracle/scene_coords.c), the export with the Rust
 * ones. The stand-in can rewrite every flag, the scale, the scale_ref height
 * and the input vector after it answers, so where each is read (before or
 * after the dimensions) shows in the answer; the input can also be the item's
 * own position (or, for item_canvas_scale(), the output the item's own
 * scale), as the add and getter paths pass it. Each dimension read is logged
 * with its item, then the output and the item's position and scale as bit
 * patterns. Planted mutants of the originals run through the same probe. No
 * intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define ICRD_TLS __declspec(thread)
#else
#define ICRD_TLS _Thread_local
#endif

#define ICRD_LOG_MAX 12

enum icrd_op {
	ICRD_POS_FROM,
	ICRD_POS_TO,
	ICRD_SIZE_FROM,
	ICRD_SIZE_TO,
	ICRD_CANVAS_SCALE,
	ICRD_RELATIVE_SCALE,
	ICRD_OPS,
};

enum icrd_entry_op {
	OP_DIMENSIONS = 1,
	OP_OUT_X,
	OP_OUT_Y,
	OP_POS_X,
	OP_POS_Y,
	OP_SCALE_X,
	OP_SCALE_Y,
};

/* `struct Script` of item_coords_parity.rs. */
struct icrd_script {
	uint8_t op;
	bool parent;
	bool parent_group;
	bool is_group;
	bool is_scene;
	/* The dimension read rewrites the flags, the scale, the scale_ref height
	 * and the input after it answers. */
	bool flip;
	/* The input is the item's own position and the output the same (for
	 * item_canvas_scale(), the output is the item's own scale). */
	bool alias;
	float canvas_x;
	float canvas_y;
	float v_x;
	float v_y;
	float scale_x;
	float scale_y;
	float scale_ref_x;
	float scale_ref_y;
};

/* `a`: the item as an index (0 NULL, 1 the item, 99 anything else); `d`: a
 * bit pattern. */
struct icrd_entry {
	unsigned op;
	unsigned a;
	int64_t d;
};

struct icrd_log {
	unsigned count;
	struct icrd_entry entries[ICRD_LOG_MAX];
};

struct icrd_run {
	struct icrd_log *log;
	const struct icrd_script *script;
	struct obs_scene_item *item;
	struct obs_scene *scene;
	struct vec2 *v;
};

static ICRD_TLS struct icrd_run *current_run;

/* The bit pattern, with every NaN logged as one: neither C nor IEEE 754 fixes
 * the sign or payload of a NaN an operation returns, and the MSVC build's C
 * gave a NaN canvas width another encoding than the Rust did (Rust Tests
 * under Wine, #7347), though both answer NaN. */
static int64_t float_bits(float f)
{
	if (f != f)
		return INT64_C(0x7fc00000);
	uint32_t u;
	memcpy(&u, &f, sizeof(u));
	return (int64_t)u;
}

static unsigned which(const void *ptr)
{
	if (!ptr)
		return 0;
	if (ptr == current_run->item)
		return 1;
	return 99;
}

static void record(unsigned op, const void *a, int64_t d)
{
	struct icrd_log *log = current_run->log;
	if (log->count < ICRD_LOG_MAX) {
		struct icrd_entry *e = &log->entries[log->count];
		memset(e, 0, sizeof(*e));
		e->op = op;
		e->a = which(a);
		e->d = d;
	}
	log->count++;
}

/* The stand-in both sides read the canvas size through. */
static inline void icrd_rec_dimensions(const obs_sceneitem_t *item, float *x, float *y)
{
	struct icrd_run *run = current_run;
	const struct icrd_script *script = run->script;
	record(OP_DIMENSIONS, item, 0);
	*x = script->canvas_x;
	*y = script->canvas_y;
	if (script->flip) {
		struct obs_scene_item *it = run->item;
		it->is_group = !it->is_group;
		it->is_scene = !it->is_scene;
		run->scene->is_group = !run->scene->is_group;
		it->scale.x = it->scale.x * 2.0f + 1.0f;
		it->scale.y = it->scale.y * 2.0f + 3.0f;
		it->scale_ref.y += 5.0f;
		run->v->x += 7.0f;
		run->v->y -= 11.0f;
	}
}

/* The C originals of obs-scene-coords.c.h (oracle/scene_coords.c). */
bool oracle_obs_scene_coords_nudge(bool is_group, bool parent_is_group);
bool oracle_obs_scene_coords_keep_scale(bool is_group, bool is_scene);
void oracle_obs_scene_nudge_abs(struct vec2 *dst, const struct vec2 *v);
void oracle_obs_scene_pos_to_absolute(struct vec2 *dst, const struct vec2 *v, float canvas_x, float canvas_y,
				      bool nudge);
void oracle_obs_scene_pos_from_absolute(struct vec2 *dst, const struct vec2 *v, float canvas_x, float canvas_y);
void oracle_obs_scene_size_to_absolute(struct vec2 *dst, const struct vec2 *v, float canvas_y, bool nudge);
void oracle_obs_scene_size_from_absolute(struct vec2 *dst, const struct vec2 *v, float canvas_y);
void oracle_obs_scene_item_canvas_scale(struct vec2 *dst, const struct vec2 *scale, float canvas_y, float scale_ref_y);
void oracle_obs_scene_item_relative_scale(struct vec2 *dst, const struct vec2 *v, float canvas_y, float scale_ref_y);

#define get_scene_dimensions icrd_rec_dimensions

/* The production adapter the Rust exports call, under its real names. */
#include "libobs/obs-scenes-item-coords-fields.c.h"

/* The originals, on the C conversions. */
#define pos_from_absolute icrd_orig_pos_from_absolute
#define pos_to_absolute icrd_orig_pos_to_absolute
#define size_from_absolute icrd_orig_size_from_absolute
#define size_to_absolute icrd_orig_size_to_absolute
#define item_canvas_scale icrd_orig_item_canvas_scale
#define item_relative_scale icrd_orig_item_relative_scale
#define obs_scene_coords_nudge oracle_obs_scene_coords_nudge
#define obs_scene_coords_keep_scale oracle_obs_scene_coords_keep_scale
#define obs_scene_pos_from_absolute oracle_obs_scene_pos_from_absolute
#define obs_scene_pos_to_absolute oracle_obs_scene_pos_to_absolute
#define obs_scene_size_from_absolute oracle_obs_scene_size_from_absolute
#define obs_scene_size_to_absolute oracle_obs_scene_size_to_absolute
#define obs_scene_item_canvas_scale oracle_obs_scene_item_canvas_scale
#define obs_scene_item_relative_scale oracle_obs_scene_item_relative_scale
#include "libobs/obs-scenes-item-coords.c.h"
#undef obs_scene_item_relative_scale
#undef obs_scene_item_canvas_scale
#undef obs_scene_size_to_absolute
#undef obs_scene_size_from_absolute
#undef obs_scene_pos_to_absolute
#undef obs_scene_pos_from_absolute
#undef obs_scene_coords_keep_scale
#undef obs_scene_coords_nudge
#undef item_relative_scale
#undef item_canvas_scale
#undef size_to_absolute
#undef size_from_absolute
#undef pos_to_absolute
#undef pos_from_absolute

typedef void (*vec_fn)(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
typedef void (*scale_fn)(struct vec2 *dst, const obs_sceneitem_t *item);

/* `struct Exports` of item_coords_parity.rs: one entry per op. */
struct icrd_fns {
	vec_fn pos_from;
	vec_fn pos_to;
	vec_fn size_from;
	vec_fn size_to;
	scale_fn canvas_scale;
	vec_fn relative_scale;
};

static const struct icrd_fns originals = {
	icrd_orig_pos_from_absolute, icrd_orig_pos_to_absolute,   icrd_orig_size_from_absolute,
	icrd_orig_size_to_absolute,  icrd_orig_item_canvas_scale, icrd_orig_item_relative_scale,
};

/* Planted mutants of the originals, each one change. */
struct mutant_shape {
	/* pos_to_absolute() always nudges. */
	bool pos_to_always_nudges;
	/* pos_to_absolute() ignores the parent's group flag. */
	bool pos_to_no_parent;
	/* size_to_absolute() never nudges. */
	bool size_to_no_nudge;
	/* size_from_absolute() divides by the width. */
	bool size_from_width;
	/* pos_from_absolute() nudges. */
	bool pos_from_nudges;
	/* item_canvas_scale() keeps only a group's scale. */
	bool canvas_keep_no_scene;
	/* item_canvas_scale() reads the dimensions before the keep test. */
	bool canvas_dims_first;
	/* item_relative_scale() never keeps. */
	bool relative_no_keep;
	/* item_relative_scale() rescales against the scale_ref width. */
	bool relative_ref_x;
	/* pos_to_absolute() reads the flags before the dimensions. */
	bool pos_to_flags_first;
	/* item_canvas_scale() reads the scale before the dimensions. */
	bool canvas_scale_first;
	/* size_to_absolute() reads the input before the dimensions. */
	bool size_to_input_first;
};

#define ICRD_MUTANTS 12

static const struct mutant_shape shapes[ICRD_MUTANTS] = {
	{.pos_to_always_nudges = true}, {.pos_to_no_parent = true},   {.size_to_no_nudge = true},
	{.size_from_width = true},      {.pos_from_nudges = true},    {.canvas_keep_no_scene = true},
	{.canvas_dims_first = true},    {.relative_no_keep = true},   {.relative_ref_x = true},
	{.pos_to_flags_first = true},   {.canvas_scale_first = true}, {.size_to_input_first = true},
};

static ICRD_TLS const struct mutant_shape *current_shape;

static bool parent_is_group(const obs_sceneitem_t *item)
{
	return item->parent && item->parent->is_group;
}

static void mutant_pos_from(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	float x, y;
	icrd_rec_dimensions(item, &x, &y);
	oracle_obs_scene_pos_from_absolute(dst, v, x, y);
	if (current_shape->pos_from_nudges)
		oracle_obs_scene_nudge_abs(dst, dst);
}

static void mutant_pos_to(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	const struct mutant_shape *m = current_shape;
	float x, y;
	bool nudge = false;
	if (m->pos_to_flags_first)
		nudge = oracle_obs_scene_coords_nudge(item->is_group, parent_is_group(item));
	icrd_rec_dimensions(item, &x, &y);
	if (!m->pos_to_flags_first)
		nudge = oracle_obs_scene_coords_nudge(item->is_group,
						      m->pos_to_no_parent ? false : parent_is_group(item));
	if (m->pos_to_always_nudges)
		nudge = true;
	oracle_obs_scene_pos_to_absolute(dst, v, x, y, nudge);
}

static void mutant_size_from(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	float x, y;
	icrd_rec_dimensions(item, &x, &y);
	oracle_obs_scene_size_from_absolute(dst, v, current_shape->size_from_width ? x : y);
}

static void mutant_size_to(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	const struct mutant_shape *m = current_shape;
	struct vec2 input = *v;
	float x, y;
	icrd_rec_dimensions(item, &x, &y);
	if (!m->size_to_input_first)
		input = *v;
	bool nudge = m->size_to_no_nudge ? false : oracle_obs_scene_coords_nudge(item->is_group, parent_is_group(item));
	oracle_obs_scene_size_to_absolute(dst, &input, y, nudge);
}

static void mutant_canvas_scale(struct vec2 *dst, const obs_sceneitem_t *item)
{
	const struct mutant_shape *m = current_shape;
	float x = 0.0f, y = 0.0f;
	struct vec2 scale = item->scale;
	if (m->canvas_dims_first)
		icrd_rec_dimensions(item, &x, &y);
	if (oracle_obs_scene_coords_keep_scale(item->is_group, m->canvas_keep_no_scene ? false : item->is_scene)) {
		vec2_copy(dst, &item->scale);
		return;
	}
	if (!m->canvas_dims_first)
		icrd_rec_dimensions(item, &x, &y);
	if (!m->canvas_scale_first)
		scale = item->scale;
	oracle_obs_scene_item_canvas_scale(dst, &scale, y, item->scale_ref.y);
}

static void mutant_relative_scale(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	const struct mutant_shape *m = current_shape;
	if (!m->relative_no_keep && oracle_obs_scene_coords_keep_scale(item->is_group, item->is_scene)) {
		vec2_copy(dst, v);
		return;
	}
	float x, y;
	icrd_rec_dimensions(item, &x, &y);
	oracle_obs_scene_item_relative_scale(dst, v, y, m->relative_ref_x ? item->scale_ref.x : item->scale_ref.y);
}

static const struct icrd_fns mutants = {
	mutant_pos_from, mutant_pos_to, mutant_size_from, mutant_size_to, mutant_canvas_scale, mutant_relative_scale,
};

#undef get_scene_dimensions

/* One call of the script's op from `fns` on a fresh item and scene built from
 * the script; the output and the item's position and scale go last in the
 * log. */
static void run_one(const struct icrd_fns *fns, const struct icrd_script *script, struct icrd_log *log)
{
	struct icrd_run run;
	memset(&run, 0, sizeof(run));
	memset(log, 0, sizeof(*log));
	run.log = log;
	run.script = script;

	struct obs_scene_item *item = calloc(1, sizeof(*item));
	struct obs_scene *scene = calloc(1, sizeof(*scene));
	if (!item || !scene)
		abort();

	struct icrd_run *prev_run = current_run;
	current_run = &run;

	run.item = item;
	run.scene = scene;
	item->parent = script->parent ? scene : NULL;
	scene->is_group = script->parent_group;
	item->is_group = script->is_group;
	item->is_scene = script->is_scene;
	vec2_set(&item->pos, -0.5f, 0.75f);
	vec2_set(&item->scale, script->scale_x, script->scale_y);
	vec2_set(&item->scale_ref, script->scale_ref_x, script->scale_ref_y);

	/* Poisoned output, so an unwritten one shows. */
	struct vec2 input;
	struct vec2 out;
	vec2_set(&input, script->v_x, script->v_y);
	vec2_set(&out, -1.5f, -2.5f);
	struct vec2 *v = &input;
	struct vec2 *dst = &out;
	if (script->alias) {
		item->pos = input;
		v = &item->pos;
		dst = script->op == ICRD_CANVAS_SCALE ? &item->scale : &item->pos;
	}
	run.v = v;

	switch (script->op) {
	case ICRD_POS_FROM:
		fns->pos_from(dst, v, item);
		break;
	case ICRD_POS_TO:
		fns->pos_to(dst, v, item);
		break;
	case ICRD_SIZE_FROM:
		fns->size_from(dst, v, item);
		break;
	case ICRD_SIZE_TO:
		fns->size_to(dst, v, item);
		break;
	case ICRD_CANVAS_SCALE:
		fns->canvas_scale(dst, item);
		break;
	default:
		fns->relative_scale(dst, v, item);
		break;
	}
	record(OP_OUT_X, NULL, float_bits(dst->x));
	record(OP_OUT_Y, NULL, float_bits(dst->y));
	record(OP_POS_X, NULL, float_bits(item->pos.x));
	record(OP_POS_Y, NULL, float_bits(item->pos.y));
	record(OP_SCALE_X, NULL, float_bits(item->scale.x));
	record(OP_SCALE_Y, NULL, float_bits(item->scale.y));

	current_run = prev_run;

	free(scene);
	free(item);
}

static bool same_log(const struct icrd_log *a, const struct icrd_log *b)
{
	if (a->count != b->count)
		return false;
	unsigned count = a->count < ICRD_LOG_MAX ? a->count : ICRD_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct icrd_entry *x = &a->entries[i];
		const struct icrd_entry *y = &b->entries[i];
		if (x->op != y->op || x->a != y->a || x->d != y->d)
			return false;
	}
	return true;
}

/* 0 when both agree. */
static unsigned compare(const struct icrd_fns *a, const struct icrd_fns *b, const struct icrd_script *script)
{
	struct icrd_log log_a;
	struct icrd_log log_b;
	run_one(a, script, &log_a);
	run_one(b, script, &log_b);
	return same_log(&log_a, &log_b) ? 0 : 1;
}

unsigned oracle_item_coords_probe(const struct icrd_fns *fns, const struct icrd_script *script);
unsigned oracle_item_coords_mutants(void);
unsigned oracle_item_coords_mutant_probe(unsigned index, const struct icrd_script *script);

/* The originals against the exports. */
unsigned oracle_item_coords_probe(const struct icrd_fns *fns, const struct icrd_script *script)
{
	return compare(&originals, fns, script);
}

unsigned oracle_item_coords_mutants(void)
{
	return ICRD_MUTANTS;
}

/* The originals against planted mutant `index`; nonzero when it differs. */
unsigned oracle_item_coords_mutant_probe(unsigned index, const struct icrd_script *script)
{
	if (index >= ICRD_MUTANTS)
		return 0;
	const struct mutant_shape *prev = current_shape;
	current_shape = &shapes[index];
	unsigned result = compare(&originals, &mutants, script);
	current_shape = prev;
	return result;
}
