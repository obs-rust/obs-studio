/* Tier 3: the unchanged render_item_texture() of
 * libobs/obs-scenes-item-texture.c.h (#7308), with render_effect() and
 * render_technique_name(), as oracle_scene_item_texture(), against the Rust
 * export obs_scene_item_texture_run(). Both run on the same real-layout
 * scene item and through the same recording stand-ins for
 * gs_texrender_get_texture(), the debug marker, gs_texture_get_width() and
 * gs_texture_get_height(), obs->video's five effects and point sampler,
 * gs_effect_get_param_by_name() (which effect, which name; the script says
 * which names each effect has), gs_effect_set_next_sampler(),
 * gs_effect_set_vec2() and gs_effect_set_float() (the values as bits),
 * gs_blend_state_push() and gs_blend_state_pop(), the blend table (a stand-in
 * table whose every field differs), gs_blend_function_separate(),
 * gs_blend_op(), gs_effect_loop() (which effect, which technique; the script
 * says how many passes) and obs_source_draw(). The export goes through the
 * production adapter (libobs/obs-scenes-item-texture-fields.c.h, compiled
 * here). Each call is logged in order with the marker and blend depth at it
 * (libobs builds the markers out; here both sides record them).
 * Planted mutants of the original run through the same probe. No
 * intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
/* The original initializes struct vec2, whose members sit in a union, with
 * a flat list, as libobs (-Wno-missing-braces) allows and the oracle's
 * -Wmissing-braces does not. */
#if defined(__GNUC__) || defined(__clang__)
#pragma GCC diagnostic ignored "-Wmissing-braces"
#endif
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define SIT_TLS __declspec(thread)
#else
#define SIT_TLS _Thread_local
#endif

#define SIT_LOG_MAX 64
#define SIT_EFFECTS 5
#define SIT_NAMES 4
#define SIT_TECHS 8

enum sit_op {
	OP_TEXTURE = 1,
	OP_MARKER_BEGIN,
	OP_MARKER_END,
	OP_WIDTH,
	OP_HEIGHT,
	OP_EFFECT,
	OP_PARAM,
	OP_SAMPLER,
	OP_VEC2,
	OP_FLOAT,
	OP_PUSH,
	OP_POP,
	OP_FUNC,
	OP_FUNC2,
	OP_OP,
	OP_LOOP,
	OP_DRAW,
};

/* `struct Script` of scene_item_texture_parity.rs. */
struct sit_script {
	uint32_t width;
	uint32_t height;
	int32_t effect;
	int32_t technique;
	float multiplier;
	int32_t blend_row;
	/* bit (effect slot * SIT_NAMES + name): the effect has that name */
	uint32_t params;
	uint32_t passes;
	bool has_texture;
	bool point_sampler;
	bool base_dimension;
};

struct sit_entry {
	int op;
	long long a;
	long long b;
	long long state;
};

struct sit_log {
	unsigned count;
	struct sit_entry entries[SIT_LOG_MAX];
};

struct sit_world {
	struct obs_core core;
	struct obs_scene_item item;
	char texrender;
	char texture;
	char effects[SIT_EFFECTS];
	char sampler;
	char params[SIT_EFFECTS][SIT_NAMES];
	const struct sit_script *script;
	struct sit_log *log;
	unsigned passes_left;
	int marker;
	int blend_depth;
};

static SIT_TLS struct sit_world *current;

static const char *const names[SIT_NAMES] = {"image", "base_dimension", "base_dimension_i", "multiplier"};
static const char *const techs[SIT_TECHS] = {
	"Draw",        "DrawMultiply",        "DrawTonemap",        "DrawMultiplyTonemap",
	"DrawUpscale", "DrawUpscaleMultiply", "DrawUpscaleTonemap", "DrawUpscaleMultiplyTonemap"};

/* Every field differs from every other, so a swapped or dropped argument
 * shows. */
static const struct obs_blend_mode_param rec_table[7] = {
	{10, 11, 12, 13, 14}, {20, 21, 22, 23, 24}, {30, 31, 32, 33, 34}, {40, 41, 42, 43, 44},
	{50, 51, 52, 53, 54}, {60, 61, 62, 63, 64}, {70, 71, 72, 73, 74},
};

static void record(int op, long long a, long long b)
{
	struct sit_log *log = current->log;
	if (log->count < SIT_LOG_MAX) {
		log->entries[log->count].op = op;
		log->entries[log->count].a = a;
		log->entries[log->count].b = b;
		log->entries[log->count].state = (long long)current->marker | ((long long)current->blend_depth << 4);
	}
	log->count++;
}

static long long bits(float f)
{
	uint32_t u;
	memcpy(&u, &f, sizeof(u));
	return (long long)u;
}

static long long texture_index(const gs_texture_t *tex)
{
	return tex == (const gs_texture_t *)&current->texture ? 0 : tex ? -2 : -1;
}

static long long effect_index(const gs_effect_t *effect)
{
	for (long long i = 0; i < SIT_EFFECTS; i++)
		if (effect == (const gs_effect_t *)&current->effects[i])
			return i;
	return effect ? -2 : -1;
}

static long long param_index(const gs_eparam_t *param)
{
	for (long long e = 0; e < SIT_EFFECTS; e++)
		for (long long n = 0; n < SIT_NAMES; n++)
			if (param == (const gs_eparam_t *)&current->params[e][n])
				return e * SIT_NAMES + n;
	return param ? -2 : -1;
}

static gs_texture_t *rec_get_texture(const gs_texrender_t *texrender)
{
	record(OP_TEXTURE, texrender == (const gs_texrender_t *)&current->texrender ? 0 : -2, 0);
	return current->script->has_texture ? (gs_texture_t *)&current->texture : NULL;
}

static void rec_marker_begin(const char *name)
{
	record(OP_MARKER_BEGIN, strcmp(name, "render_item_texture") == 0, 0);
	current->marker++;
}

static void rec_marker_end(void)
{
	current->marker--;
	record(OP_MARKER_END, 0, 0);
}

static uint32_t rec_width(const gs_texture_t *tex)
{
	record(OP_WIDTH, texture_index(tex), 0);
	return current->script->width;
}

static uint32_t rec_height(const gs_texture_t *tex)
{
	record(OP_HEIGHT, texture_index(tex), 0);
	return current->script->height;
}

static gs_eparam_t *rec_param(const gs_effect_t *effect, const char *name)
{
	long long n = -1;
	for (long long i = 0; i < SIT_NAMES; i++)
		if (strcmp(name, names[i]) == 0)
			n = i;
	const long long e = effect_index(effect);
	record(OP_PARAM, e, n);
	if (e < 0 || n < 0 || !((current->script->params >> (e * SIT_NAMES + n)) & 1))
		return NULL;
	return (gs_eparam_t *)&current->params[e][n];
}

static void rec_next_sampler(gs_eparam_t *param, gs_samplerstate_t *sampler)
{
	record(OP_SAMPLER, param_index(param), sampler == (gs_samplerstate_t *)&current->sampler ? 0 : -2);
}

static void rec_vec2(gs_eparam_t *param, const struct vec2 *val)
{
	record(OP_VEC2, param_index(param), bits(val->x) | (bits(val->y) << 32));
}

static void rec_float(gs_eparam_t *param, float val)
{
	record(OP_FLOAT, param_index(param), bits(val));
}

static void rec_push(void)
{
	current->blend_depth++;
	record(OP_PUSH, 0, 0);
}

static void rec_pop(void)
{
	record(OP_POP, 0, 0);
	current->blend_depth--;
}

static void rec_func(enum gs_blend_type src_color, enum gs_blend_type dst_color, enum gs_blend_type src_alpha,
		     enum gs_blend_type dst_alpha)
{
	record(OP_FUNC, src_color, dst_color);
	record(OP_FUNC2, src_alpha, dst_alpha);
}

static void rec_op(enum gs_blend_op_type op)
{
	record(OP_OP, op, 0);
}

static bool rec_loop(gs_effect_t *effect, const char *technique)
{
	long long t = -1;
	for (long long i = 0; i < SIT_TECHS; i++)
		if (strcmp(technique, techs[i]) == 0)
			t = i;
	record(OP_LOOP, effect_index(effect), t);
	if (!current->passes_left)
		return false;
	current->passes_left--;
	return true;
}

static void rec_draw(gs_texture_t *image, int x, int y, uint32_t cx, uint32_t cy, bool flip)
{
	record(OP_DRAW, texture_index(image),
	       (long long)x | (long long)y << 8 | (long long)cx << 16 | (long long)cy << 24 | (long long)flip << 32);
}

static SIT_TLS struct obs_core *rec_obs;

#undef GS_DEBUG_MARKER_BEGIN
#undef GS_DEBUG_MARKER_END
/* libobs builds the markers out (GS_USE_DEBUG_MARKERS is 0, so the colour
 * constants do not exist); both sides still open and close them, so the
 * stand-in records the name and drops the colour. */
#define GS_DEBUG_MARKER_BEGIN(color, name) rec_marker_begin(name)
#define GS_DEBUG_MARKER_END() rec_marker_end()
#define gs_texrender_get_texture rec_get_texture
#define gs_texture_get_width rec_width
#define gs_texture_get_height rec_height
#define gs_effect_get_param_by_name rec_param
#define gs_effect_set_next_sampler rec_next_sampler
#define gs_effect_set_vec2 rec_vec2
#define gs_effect_set_float rec_float
#define gs_blend_state_push rec_push
#define gs_blend_state_pop rec_pop
#define gs_blend_function_separate rec_func
#define gs_blend_op rec_op
#define gs_effect_loop rec_loop
#define obs_source_draw rec_draw
#define obs_blend_mode_params rec_table
#define obs rec_obs

/* The adapter; its own static wrapper is renamed so the original's keeps
 * its name. */
#define render_item_texture fields_render_item_texture
#include "libobs/obs-scenes-item-texture-fields.c.h"
#undef render_item_texture

/* The original. */
#include "libobs/obs-scenes-item-texture.c.h"

typedef void (*draw_fn)(obs_sceneitem_t *item, int effect, bool point_sampler, bool base_dimension, int technique,
			float multiplier, int blend_row);

void oracle_scene_item_texture(obs_sceneitem_t *item, int effect, bool point_sampler, bool base_dimension,
			       int technique, float multiplier, int blend_row);
void oracle_scene_item_texture(obs_sceneitem_t *item, int effect, bool point_sampler, bool base_dimension,
			       int technique, float multiplier, int blend_row)
{
	const struct obs_scene_render_item_plan plan = {
		.blend_row = blend_row,
		.technique = technique,
		.effect = {.effect = effect, .point_sampler = point_sampler, .base_dimension = base_dimension},
		.multiplier = multiplier,
	};
	render_item_texture(item, &plan);
}

/* Planted mutants of the original, each one change. */
enum mutant {
	M_NO_TEXTURE_CHECK,
	M_MARKER_BEFORE_TEXTURE,
	M_HEIGHT_FIRST,
	M_BICUBIC_IS_LANCZOS,
	M_OUTSIDE_IS_AREA,
	M_POINT_ONLY_WITH_IMAGE,
	M_POINT_IGNORED,
	M_BASE_SWAPPED,
	M_BASE_I_NOT_RECIPROCAL,
	M_BASE_I_FIRST,
	M_MULTIPLIER_UNCHECKED,
	M_MULTIPLIER_BEFORE_BASE,
	M_OUTSIDE_TECH_IS_UPSCALE,
	M_TECH_OFF_BY_ONE,
	M_ROW_ALPHA_COLOR_SWAPPED,
	M_ROW_NEXT,
	M_NO_OP,
	M_DRAW_ONCE,
	M_POP_BEFORE_LOOP,
	M_COUNT,
};

static SIT_TLS int current_mutant = -1;

#define MUT(m) (current_mutant == (m))

static gs_effect_t *mutant_effect(int effect)
{
	switch (effect) {
	case OBS_SCENE_RENDER_EFFECT_BILINEAR_LOWRES:
		return obs->video.bilinear_lowres_effect;
	case OBS_SCENE_RENDER_EFFECT_BICUBIC:
		return MUT(M_BICUBIC_IS_LANCZOS) ? obs->video.lanczos_effect : obs->video.bicubic_effect;
	case OBS_SCENE_RENDER_EFFECT_LANCZOS:
		return obs->video.lanczos_effect;
	case OBS_SCENE_RENDER_EFFECT_AREA:
		return obs->video.area_effect;
	}
	return MUT(M_OUTSIDE_IS_AREA) && effect != 0 ? obs->video.area_effect : obs->video.default_effect;
}

static const char *mutant_tech(int tech)
{
	if (MUT(M_TECH_OFF_BY_ONE) && tech == 2)
		return render_technique_name(OBS_SCENE_RENDER_TECH_DRAW_MULTIPLY_TONEMAP);
	if (MUT(M_OUTSIDE_TECH_IS_UPSCALE) && (tech < 0 || tech > 7))
		return "DrawUpscale";
	return render_technique_name((enum obs_scene_render_technique_id)tech);
}

static void mutant_draw(struct obs_scene_item *item, const struct obs_scene_render_item_plan *plan)
{
	if (MUT(M_MARKER_BEFORE_TEXTURE))
		GS_DEBUG_MARKER_BEGIN(GS_DEBUG_COLOR_ITEM_TEXTURE, "render_item_texture");

	gs_texture_t *tex = gs_texrender_get_texture(item->item_render);
	if (!tex && !MUT(M_NO_TEXTURE_CHECK)) {
		if (MUT(M_MARKER_BEFORE_TEXTURE))
			GS_DEBUG_MARKER_END();
		return;
	}

	if (!MUT(M_MARKER_BEFORE_TEXTURE))
		GS_DEBUG_MARKER_BEGIN(GS_DEBUG_COLOR_ITEM_TEXTURE, "render_item_texture");

	uint32_t cx, cy;
	if (MUT(M_HEIGHT_FIRST)) {
		cy = gs_texture_get_height(tex);
		cx = gs_texture_get_width(tex);
	} else {
		cx = gs_texture_get_width(tex);
		cy = gs_texture_get_height(tex);
	}

	gs_effect_t *effect = mutant_effect(plan->effect.effect);

	if (plan->effect.point_sampler && !MUT(M_POINT_IGNORED)) {
		gs_eparam_t *image = gs_effect_get_param_by_name(effect, "image");
		if (image || !MUT(M_POINT_ONLY_WITH_IMAGE))
			gs_effect_set_next_sampler(image, obs->video.point_sampler);
	}

	gs_eparam_t *multiplier_param = NULL;
	if (MUT(M_MULTIPLIER_BEFORE_BASE)) {
		multiplier_param = gs_effect_get_param_by_name(effect, "multiplier");
		if (multiplier_param)
			gs_effect_set_float(multiplier_param, plan->multiplier);
	}

	if (plan->effect.base_dimension) {
		gs_eparam_t *scale_param = NULL;
		if (!MUT(M_BASE_I_FIRST)) {
			scale_param = gs_effect_get_param_by_name(effect, "base_dimension");
			if (scale_param) {
				struct vec2 base_res = {(float)cx, (float)cy};
				if (MUT(M_BASE_SWAPPED))
					base_res = (struct vec2){(float)cy, (float)cx};
				gs_effect_set_vec2(scale_param, &base_res);
			}
		}

		gs_eparam_t *const scale_i_param = gs_effect_get_param_by_name(effect, "base_dimension_i");
		if (scale_i_param) {
			struct vec2 base_res_i = {1.0f / (float)cx, 1.0f / (float)cy};
			if (MUT(M_BASE_I_NOT_RECIPROCAL))
				base_res_i = (struct vec2){(float)cx, (float)cy};
			gs_effect_set_vec2(scale_i_param, &base_res_i);
		}

		if (MUT(M_BASE_I_FIRST)) {
			scale_param = gs_effect_get_param_by_name(effect, "base_dimension");
			if (scale_param) {
				struct vec2 base_res = {(float)cx, (float)cy};
				gs_effect_set_vec2(scale_param, &base_res);
			}
		}
	}

	const char *tech_name = mutant_tech(plan->technique);

	if (!MUT(M_MULTIPLIER_BEFORE_BASE)) {
		multiplier_param = gs_effect_get_param_by_name(effect, "multiplier");
		if (multiplier_param || MUT(M_MULTIPLIER_UNCHECKED))
			gs_effect_set_float(multiplier_param, plan->multiplier);
	}

	gs_blend_state_push();

	int row = plan->blend_row;
	if (MUT(M_ROW_NEXT))
		row = (row + 1) % 7;
	const struct obs_blend_mode_param *blend = &obs_blend_mode_params[row];
	if (MUT(M_ROW_ALPHA_COLOR_SWAPPED))
		gs_blend_function_separate(blend->src_color, blend->src_alpha, blend->dst_color, blend->dst_alpha);
	else
		gs_blend_function_separate(blend->src_color, blend->dst_color, blend->src_alpha, blend->dst_alpha);
	if (!MUT(M_NO_OP))
		gs_blend_op(blend->op);

	if (MUT(M_POP_BEFORE_LOOP))
		gs_blend_state_pop();

	if (MUT(M_DRAW_ONCE)) {
		if (gs_effect_loop(effect, tech_name))
			obs_source_draw(tex, 0, 0, 0, 0, 0);
	} else {
		while (gs_effect_loop(effect, tech_name))
			obs_source_draw(tex, 0, 0, 0, 0, 0);
	}

	if (!MUT(M_POP_BEFORE_LOOP))
		gs_blend_state_pop();

	GS_DEBUG_MARKER_END();
}

static void mutant_entry(obs_sceneitem_t *item, int effect, bool point_sampler, bool base_dimension, int technique,
			 float multiplier, int blend_row)
{
	const struct obs_scene_render_item_plan plan = {
		.blend_row = blend_row,
		.technique = technique,
		.effect = {.effect = effect, .point_sampler = point_sampler, .base_dimension = base_dimension},
		.multiplier = multiplier,
	};
	mutant_draw(item, &plan);
}

#undef MUT
#undef obs
#undef obs_blend_mode_params
#undef obs_source_draw
#undef gs_effect_loop
#undef gs_blend_op
#undef gs_blend_function_separate
#undef gs_blend_state_pop
#undef gs_blend_state_push
#undef gs_effect_set_float
#undef gs_effect_set_vec2
#undef gs_effect_set_next_sampler
#undef gs_effect_get_param_by_name
#undef gs_texture_get_height
#undef gs_texture_get_width
#undef gs_texrender_get_texture

unsigned oracle_scene_item_texture_probe(draw_fn actual, const struct sit_script *script);
unsigned oracle_scene_item_texture_mutants(void);
unsigned oracle_scene_item_texture_mutant_probe(unsigned index, const struct sit_script *script);

static void run(struct sit_log *log, draw_fn draw, const struct sit_script *script)
{
	struct sit_world *w = calloc(1, sizeof(*w));
	if (!w)
		abort();
	current = w;
	rec_obs = &w->core;
	w->log = log;
	w->script = script;
	w->passes_left = script->passes;
	w->item.item_render = (gs_texrender_t *)&w->texrender;
	w->core.video.default_effect = (gs_effect_t *)&w->effects[OBS_SCENE_RENDER_EFFECT_DEFAULT];
	w->core.video.bilinear_lowres_effect = (gs_effect_t *)&w->effects[OBS_SCENE_RENDER_EFFECT_BILINEAR_LOWRES];
	w->core.video.bicubic_effect = (gs_effect_t *)&w->effects[OBS_SCENE_RENDER_EFFECT_BICUBIC];
	w->core.video.lanczos_effect = (gs_effect_t *)&w->effects[OBS_SCENE_RENDER_EFFECT_LANCZOS];
	w->core.video.area_effect = (gs_effect_t *)&w->effects[OBS_SCENE_RENDER_EFFECT_AREA];
	w->core.video.point_sampler = (gs_samplerstate_t *)&w->sampler;

	draw(&w->item, script->effect, script->point_sampler, script->base_dimension, script->technique,
	     script->multiplier, script->blend_row);

	/* The draw leaves the marker and the blend state as it found them. */
	record(OP_MARKER_END + 100, w->marker, w->blend_depth);

	rec_obs = NULL;
	current = NULL;
	free(w);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct sit_log *x, const struct sit_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < SIT_LOG_MAX ? x->count : SIT_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct sit_entry *a = &x->entries[i];
		const struct sit_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->state != b->state)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(draw_fn expected, draw_fn actual, const struct sit_script *script)
{
	struct sit_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, script);
	run(&logs[1], actual, script);
	unsigned result = 0;
	if (logs[0].count > SIT_LOG_MAX || logs[1].count > SIT_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

/* The original against the Rust export. */
unsigned oracle_scene_item_texture_probe(draw_fn actual, const struct sit_script *script)
{
	return compare(oracle_scene_item_texture, actual, script);
}

unsigned oracle_scene_item_texture_mutants(void)
{
	return M_COUNT;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_scene_item_texture_mutant_probe(unsigned index, const struct sit_script *script)
{
	if (index >= M_COUNT)
		return 0;
	current_mutant = (int)index;
	unsigned result = compare(oracle_scene_item_texture, mutant_entry, script);
	current_mutant = -1;
	return result;
}
