/* Tier 3: the unchanged extracted obs_source_render_async_video()
 * (libobs/obs-source-async-render.c.h: with rotate_async_video() and
 * obs_source_draw_texture()), renamed oracle_obs_source_render_async_video,
 * against the Rust export, over the real source layout. The draw decisions
 * it asks are the oracle's original C (source_draw_plan.c).
 *
 * The production adapters the Rust export calls
 * (libobs/obs-source-async-render-fields.c.h) are compiled here under their
 * real names, the one definition of each in the test binaries. Both they
 * and the original go through the same stand-ins: the profiler's begin and
 * end, the default effect, the current colour space, linear sRGB, the SDR
 * white level, the technique and param lookups, the float and texture
 * sets, the technique and pass calls, the matrix and blend stacks, the
 * texrender's texture, the framebuffer sRGB flag and the sprite log one
 * event each, with the matrix and blend depths and the technique and pass
 * state at that moment. Linear sRGB and the framebuffer flag are kept as
 * the graphics module keeps them. With the clobber bits set the stand-ins
 * also rewrite fields and that state as they go, so a field read in
 * another place than the C's shows. The log is per thread.
 *
 * Each side of a case (0 the C, 1 the Rust) has its own source, effect,
 * techniques, params, textures, texrenders and timer, so the two can be
 * compared by token and byte for byte afterwards. */
#define _NO_CRT_STDIO_INLINE
#include <stddef.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"

#define AR_TEXTURES 4
#define AR_TEXRENDERS 2
#define AR_TECHS 7
#define AR_PARAMS 3
#define AR_EVENTS 64
/* the token of a pointer that is none of the side's */
#define AR_FOREIGN 99

enum ar_kind {
	AR_BEGIN = 1,
	AR_END,
	AR_EFFECT,
	AR_COLOR_SPACE,
	AR_GET_LINEAR,
	AR_WHITE,
	AR_SET_LINEAR,
	AR_TECHNIQUE,
	AR_PARAM,
	AR_SET_FLOAT,
	AR_TECH_BEGIN,
	AR_PASS_BEGIN,
	AR_MATRIX_PUSH,
	AR_TRANSLATE,
	AR_ROTATE,
	AR_BLEND_PUSH,
	AR_BLEND_FUNCTION,
	AR_TEXRENDER_TEXTURE,
	AR_FB_GET,
	AR_FB_SET,
	AR_SET_TEXTURE_SRGB,
	AR_SET_TEXTURE,
	AR_DRAW,
	AR_BLEND_POP,
	AR_MATRIX_POP,
	AR_PASS_END,
	AR_TECH_END,
};

struct oracle_ar_event {
	uint32_t kind;
	int32_t matrix;
	int32_t blend;
	/* bit 0: in a technique, bit 1: in a pass, bit 2: profiling */
	int32_t state;
	int64_t a;
	int64_t b;
	int64_t c;
	int64_t d;
};

struct oracle_ar_log {
	uint32_t events;
	struct oracle_ar_event event[AR_EVENTS];
};

/* A case: the source's fields and the graphics state. A token of -1 is
 * NULL. Mirrored by the parity test. */
struct oracle_ar_spec {
	uint64_t start;
	int64_t rotation;
	int64_t clob_rotation;
	float white;
	int32_t current_space;
	/* 0: BGRA, default transfer; 1: P010, sRGB; 2: P010, PQ; 3: P010, HLG */
	int32_t space_case;
	uint32_t width;
	uint32_t height;
	int32_t tex;
	int32_t texrender;
	int32_t tr_tex;
	int32_t clob_tex;
	/* bit 0: the profiler's begin moves the source to the next space case
	 * and flips async_linear_alpha; bit 1: gs_technique_begin_pass() sets
	 * async_rotation to clob_rotation; bit 2: gs_matrix_push() grows
	 * async_width by 7 and async_height by 11; bit 3:
	 * gs_technique_begin() points async_textures[0] at clob_tex and toggles
	 * async_texrender between NULL and texrender 1; bit 4: the "image"
	 * lookup flips async_flip; bit 5: gs_framebuffer_srgb_enabled() flips
	 * linear sRGB */
	uint32_t clobber;
	/* bit i < 6: the technique of value i is not found; bit 6: no "image";
	 * bit 7: no "multiplier" */
	uint32_t missing;
	bool active;
	bool stale;
	bool linear_alpha;
	bool flip;
	bool linear_srgb;
	bool fb_srgb;
	bool timer;
	bool no_effect;
};

struct ar_object {
	uint32_t id;
};

struct ar_side {
	struct obs_source *source;
	struct ar_object effect;
	struct ar_object techs[AR_TECHS];
	struct ar_object params[AR_PARAMS];
	struct ar_object textures[AR_TEXTURES];
	struct ar_object texrenders[AR_TEXRENDERS];
	struct ar_object timer;
};

static THREAD_LOCAL struct ar_side ar_sides[2];
static THREAD_LOCAL struct oracle_ar_spec ar_spec;
static THREAD_LOCAL struct oracle_ar_log ar_log;
static THREAD_LOCAL struct ar_side *ar_watched;
static THREAD_LOCAL bool ar_linear_srgb;
static THREAD_LOCAL bool ar_fb_srgb;
static THREAD_LOCAL int32_t ar_matrix;
static THREAD_LOCAL int32_t ar_blend;
static THREAD_LOCAL int32_t ar_state;

static void ar_record(uint32_t kind, int64_t a, int64_t b, int64_t c, int64_t d)
{
	if (ar_log.events >= AR_EVENTS)
		return;
	struct oracle_ar_event *e = &ar_log.event[ar_log.events++];
	e->kind = kind;
	e->matrix = ar_matrix;
	e->blend = ar_blend;
	e->state = ar_state;
	e->a = a;
	e->b = b;
	e->c = c;
	e->d = d;
}

static int64_t ar_bits(float value)
{
	uint32_t bits;
	memcpy(&bits, &value, sizeof(bits));
	return (int64_t)bits;
}

/* The index of `p` in a table of the watched side, -1 for NULL. */
static int32_t ar_token(const void *p, const struct ar_object *table, size_t n)
{
	if (!p)
		return -1;
	if (!ar_watched)
		return AR_FOREIGN;
	const struct ar_object *o = p;
	if (o >= table && o < table + n)
		return (int32_t)(o - table);
	return AR_FOREIGN;
}

static int32_t ar_tex_token(const void *p)
{
	return ar_watched ? ar_token(p, ar_watched->textures, AR_TEXTURES) : (p ? AR_FOREIGN : -1);
}

static int32_t ar_texrender_token(const void *p)
{
	return ar_watched ? ar_token(p, ar_watched->texrenders, AR_TEXRENDERS) : (p ? AR_FOREIGN : -1);
}

static void *ar_tex_ptr(int32_t token)
{
	if (!ar_watched || token < 0 || token >= AR_TEXTURES)
		return NULL;
	return &ar_watched->textures[token];
}

static void *ar_texrender_ptr(int32_t token)
{
	if (!ar_watched || token < 0 || token >= AR_TEXRENDERS)
		return NULL;
	return &ar_watched->texrenders[token];
}

static void ar_set_space(obs_source_t *source, int32_t space_case)
{
	switch (space_case & 3) {
	case 0:
		source->async_format = VIDEO_FORMAT_BGRA;
		source->async_trc = VIDEO_TRC_DEFAULT;
		break;
	case 1:
		source->async_format = VIDEO_FORMAT_P010;
		source->async_trc = VIDEO_TRC_SRGB;
		break;
	case 2:
		source->async_format = VIDEO_FORMAT_P010;
		source->async_trc = VIDEO_TRC_PQ;
		break;
	default:
		source->async_format = VIDEO_FORMAT_P010;
		source->async_trc = VIDEO_TRC_HLG;
		break;
	}
}

static int32_t ar_space_case(const obs_source_t *source)
{
	if (source->async_format == VIDEO_FORMAT_BGRA && source->async_trc == VIDEO_TRC_DEFAULT)
		return 0;
	if (source->async_format != VIDEO_FORMAT_P010)
		return -1;
	switch (source->async_trc) {
	case VIDEO_TRC_SRGB:
		return 1;
	case VIDEO_TRC_PQ:
		return 2;
	case VIDEO_TRC_HLG:
		return 3;
	default:
		return -1;
	}
}

static uint64_t ar_begin(gs_timer_t **timer)
{
	ar_record(AR_BEGIN, timer && *timer == NULL ? 1 : 0, 0, 0, 0);
	ar_state |= 4;
	if (timer)
		*timer = ar_spec.timer && ar_watched ? (gs_timer_t *)&ar_watched->timer : NULL;
	if ((ar_spec.clobber & 1) && ar_watched) {
		obs_source_t *source = ar_watched->source;
		ar_set_space(source, ar_space_case(source) + 1);
		source->async_linear_alpha = !source->async_linear_alpha;
	}
	return ar_spec.start;
}

static void ar_end(obs_source_t *source, uint64_t start, gs_timer_t *timer)
{
	ar_state &= ~4;
	ar_record(AR_END, ar_watched && source == ar_watched->source ? 1 : 0, (int64_t)start,
		  ar_watched ? ar_token(timer, &ar_watched->timer, 1) : -1, 0);
}

static gs_effect_t *ar_base_effect(enum obs_base_effect effect)
{
	ar_record(AR_EFFECT, (int64_t)effect, 0, 0, 0);
	if (ar_spec.no_effect || !ar_watched)
		return NULL;
	return (gs_effect_t *)&ar_watched->effect;
}

static enum gs_color_space ar_color_space(void)
{
	ar_record(AR_COLOR_SPACE, 0, 0, 0, 0);
	return (enum gs_color_space)ar_spec.current_space;
}

static bool ar_get_linear_srgb(void)
{
	ar_record(AR_GET_LINEAR, ar_linear_srgb, 0, 0, 0);
	return ar_linear_srgb;
}

static bool ar_set_linear_srgb(bool linear_srgb)
{
	const bool previous = ar_linear_srgb;
	ar_record(AR_SET_LINEAR, linear_srgb, previous, 0, 0);
	ar_linear_srgb = linear_srgb;
	return previous;
}

static float ar_white(void)
{
	ar_record(AR_WHITE, 0, 0, 0, 0);
	return ar_spec.white;
}

static int32_t ar_effect_token(const gs_effect_t *effect)
{
	return ar_watched ? ar_token(effect, &ar_watched->effect, 1) : (effect ? AR_FOREIGN : -1);
}

static const char *const ar_tech_names[AR_TECHS - 1] = {
	"Draw",
	"DrawMultiply",
	"DrawTonemap",
	"DrawMultiplyTonemap",
	"DrawNonlinearAlpha",
	"DrawNonlinearAlphaMultiply",
};

static gs_technique_t *ar_get_technique(const gs_effect_t *effect, const char *name)
{
	int32_t index = AR_TECHS - 1;
	for (int32_t i = 0; i < AR_TECHS - 1; i++) {
		if (name && strcmp(name, ar_tech_names[i]) == 0)
			index = i;
	}
	ar_record(AR_TECHNIQUE, ar_effect_token(effect), index, 0, 0);
	if (!effect || !ar_watched || (index < 6 && (ar_spec.missing & (1u << index))))
		return NULL;
	return (gs_technique_t *)&ar_watched->techs[index];
}

static int32_t ar_tech_token(const gs_technique_t *tech)
{
	return ar_watched ? ar_token(tech, ar_watched->techs, AR_TECHS) : (tech ? AR_FOREIGN : -1);
}

static gs_eparam_t *ar_get_param(const gs_effect_t *effect, const char *name)
{
	int32_t index = 2;
	if (name && strcmp(name, "image") == 0)
		index = 0;
	else if (name && strcmp(name, "multiplier") == 0)
		index = 1;
	ar_record(AR_PARAM, ar_effect_token(effect), index, 0, 0);
	if (index == 0 && (ar_spec.clobber & 16) && ar_watched)
		ar_watched->source->async_flip = !ar_watched->source->async_flip;
	if (!effect || !ar_watched || (index == 0 && (ar_spec.missing & 64)) || (index == 1 && (ar_spec.missing & 128)))
		return NULL;
	return (gs_eparam_t *)&ar_watched->params[index];
}

static int32_t ar_param_token(const gs_eparam_t *param)
{
	return ar_watched ? ar_token(param, ar_watched->params, AR_PARAMS) : (param ? AR_FOREIGN : -1);
}

static void ar_set_float(gs_eparam_t *param, float value)
{
	ar_record(AR_SET_FLOAT, ar_param_token(param), ar_bits(value), 0, 0);
}

static size_t ar_tech_begin(gs_technique_t *tech)
{
	ar_record(AR_TECH_BEGIN, ar_tech_token(tech), 0, 0, 0);
	ar_state |= 1;
	if ((ar_spec.clobber & 8) && ar_watched) {
		obs_source_t *source = ar_watched->source;
		source->async_textures[0] = ar_tex_ptr(ar_spec.clob_tex);
		source->async_texrender = source->async_texrender ? NULL : ar_texrender_ptr(1);
	}
	return 1;
}

static bool ar_pass_begin(gs_technique_t *tech, size_t pass)
{
	ar_record(AR_PASS_BEGIN, ar_tech_token(tech), (int64_t)pass, 0, 0);
	ar_state |= 2;
	if ((ar_spec.clobber & 2) && ar_watched)
		ar_watched->source->async_rotation = (long)ar_spec.clob_rotation;
	return true;
}

static void ar_matrix_push(void)
{
	ar_matrix++;
	ar_record(AR_MATRIX_PUSH, 0, 0, 0, 0);
	if ((ar_spec.clobber & 4) && ar_watched) {
		ar_watched->source->async_width += 7;
		ar_watched->source->async_height += 11;
	}
}

static void ar_translate(float x, float y, float z)
{
	ar_record(AR_TRANSLATE, ar_bits(x), ar_bits(y), ar_bits(z), 0);
}

static void ar_rotate(float x, float y, float z, float angle)
{
	ar_record(AR_ROTATE, ar_bits(x), ar_bits(y), ar_bits(z), ar_bits(angle));
}

static void ar_blend_push(void)
{
	ar_blend++;
	ar_record(AR_BLEND_PUSH, 0, 0, 0, 0);
}

static void ar_blend_function(enum gs_blend_type src, enum gs_blend_type dest)
{
	ar_record(AR_BLEND_FUNCTION, (int64_t)src, (int64_t)dest, 0, 0);
}

static gs_texture_t *ar_texrender_texture(const gs_texrender_t *texrender)
{
	ar_record(AR_TEXRENDER_TEXTURE, ar_texrender_token(texrender), 0, 0, 0);
	return ar_tex_ptr(ar_spec.tr_tex);
}

static bool ar_fb_get(void)
{
	ar_record(AR_FB_GET, ar_fb_srgb, 0, 0, 0);
	if (ar_spec.clobber & 32)
		ar_linear_srgb = !ar_linear_srgb;
	return ar_fb_srgb;
}

static void ar_fb_set(bool enable)
{
	ar_record(AR_FB_SET, enable, 0, 0, 0);
	ar_fb_srgb = enable;
}

static void ar_set_texture_srgb(gs_eparam_t *param, gs_texture_t *tex)
{
	ar_record(AR_SET_TEXTURE_SRGB, ar_param_token(param), ar_tex_token(tex), 0, 0);
}

static void ar_set_texture(gs_eparam_t *param, gs_texture_t *tex)
{
	ar_record(AR_SET_TEXTURE, ar_param_token(param), ar_tex_token(tex), 0, 0);
}

static void ar_draw(gs_texture_t *tex, uint32_t flip, uint32_t width, uint32_t height)
{
	ar_record(AR_DRAW, ar_tex_token(tex), (int64_t)flip, (int64_t)width, (int64_t)height);
}

static void ar_blend_pop(void)
{
	ar_blend--;
	ar_record(AR_BLEND_POP, 0, 0, 0, 0);
}

static void ar_matrix_pop(void)
{
	ar_matrix--;
	ar_record(AR_MATRIX_POP, 0, 0, 0, 0);
}

static void ar_pass_end(gs_technique_t *tech)
{
	ar_state &= ~2;
	ar_record(AR_PASS_END, ar_tech_token(tech), 0, 0, 0);
}

static void ar_tech_end(gs_technique_t *tech)
{
	ar_state &= ~1;
	ar_record(AR_TECH_END, ar_tech_token(tech), 0, 0, 0);
}

#define source_profiler_source_render_begin ar_begin
#define source_profiler_source_render_end ar_end
#define obs_get_base_effect ar_base_effect
#define gs_get_color_space ar_color_space
#define gs_get_linear_srgb ar_get_linear_srgb
#define gs_set_linear_srgb ar_set_linear_srgb
#define obs_get_video_sdr_white_level ar_white
#define gs_effect_get_technique ar_get_technique
#define gs_effect_get_param_by_name ar_get_param
#define gs_effect_set_float ar_set_float
#define gs_technique_begin ar_tech_begin
#define gs_technique_begin_pass ar_pass_begin
#define gs_matrix_push ar_matrix_push
#define gs_matrix_translate3f ar_translate
#define gs_matrix_rotaa4f ar_rotate
#define gs_blend_state_push ar_blend_push
#define gs_blend_function ar_blend_function
#define gs_texrender_get_texture ar_texrender_texture
#define gs_framebuffer_srgb_enabled ar_fb_get
#define gs_enable_framebuffer_srgb ar_fb_set
#define gs_effect_set_texture_srgb ar_set_texture_srgb
#define gs_effect_set_texture ar_set_texture
#define gs_draw_sprite ar_draw
#define gs_blend_state_pop ar_blend_pop
#define gs_matrix_pop ar_matrix_pop
#define gs_technique_end_pass ar_pass_end
#define gs_technique_end ar_tech_end

#define obs_source_render_async_video oracle_obs_source_render_async_video
#define obs_source_draw_plan_rotation_x oracle_obs_source_draw_plan_rotation_x
#define obs_source_draw_plan_rotation_y oracle_obs_source_draw_plan_rotation_y
#define obs_source_draw_plan_async_linear_srgb oracle_obs_source_draw_plan_async_linear_srgb
#define obs_source_draw_plan_async_nonlinear_alpha oracle_obs_source_draw_plan_async_nonlinear_alpha
#define obs_source_draw_plan_technique oracle_obs_source_draw_plan_technique
#define obs_source_draw_plan_reads_white_level oracle_obs_source_draw_plan_reads_white_level
#define obs_source_draw_plan_multiplier oracle_obs_source_draw_plan_multiplier

float oracle_obs_source_draw_plan_rotation_x(long rotation, uint32_t width, uint32_t height);
float oracle_obs_source_draw_plan_rotation_y(long rotation, uint32_t width, uint32_t height);
bool oracle_obs_source_draw_plan_async_linear_srgb(int source_space, int current_space, bool gs_linear_srgb);
bool oracle_obs_source_draw_plan_async_nonlinear_alpha(int source_space, bool linear_srgb, bool linear_alpha);
enum obs_source_draw_technique oracle_obs_source_draw_plan_technique(int source_space, int current_space,
								     bool nonlinear_alpha);
bool oracle_obs_source_draw_plan_reads_white_level(int source_space, int current_space);
float oracle_obs_source_draw_plan_multiplier(int source_space, int current_space, float sdr_white_level);

#include "source-async-render.inc"

#undef obs_source_draw_plan_multiplier
#undef obs_source_draw_plan_reads_white_level
#undef obs_source_draw_plan_technique
#undef obs_source_draw_plan_async_nonlinear_alpha
#undef obs_source_draw_plan_async_linear_srgb
#undef obs_source_draw_plan_rotation_y
#undef obs_source_draw_plan_rotation_x
#undef obs_source_render_async_video

#include "source-async-render-fields.inc"

#undef gs_technique_end
#undef gs_technique_end_pass
#undef gs_matrix_pop
#undef gs_blend_state_pop
#undef gs_draw_sprite
#undef gs_effect_set_texture
#undef gs_effect_set_texture_srgb
#undef gs_enable_framebuffer_srgb
#undef gs_framebuffer_srgb_enabled
#undef gs_texrender_get_texture
#undef gs_blend_function
#undef gs_blend_state_push
#undef gs_matrix_rotaa4f
#undef gs_matrix_translate3f
#undef gs_matrix_push
#undef gs_technique_begin_pass
#undef gs_technique_begin
#undef gs_effect_set_float
#undef gs_effect_get_param_by_name
#undef gs_effect_get_technique
#undef obs_get_video_sdr_white_level
#undef gs_set_linear_srgb
#undef gs_get_linear_srgb
#undef gs_get_color_space
#undef obs_get_base_effect
#undef source_profiler_source_render_end
#undef source_profiler_source_render_begin

/* ------------------------------------------------------------------------ */
/* the fixtures */

/* Side `side`'s source, set to `spec` (which also becomes the stand-ins'
 * script and sets the graphics state). */
struct obs_source *oracle_ar_new(const struct oracle_ar_spec *spec, int side);
struct obs_source *oracle_ar_new(const struct oracle_ar_spec *spec, int side)
{
	struct ar_side *s = &ar_sides[side ? 1 : 0];
	struct obs_source *source = bzalloc(sizeof(struct obs_source));

	ar_spec = *spec;
	s->source = source;
	struct ar_side *watched = ar_watched;
	ar_watched = s;
	source->async_textures[0] = ar_tex_ptr(spec->tex);
	source->async_texrender = ar_texrender_ptr(spec->texrender);
	ar_watched = watched;
	ar_set_space(source, spec->space_case);
	source->async_rotation = (long)spec->rotation;
	source->async_flip = spec->flip;
	source->async_linear_alpha = spec->linear_alpha;
	source->async_active = spec->active;
	source->async_textures_stale = spec->stale;
	source->async_width = spec->width;
	source->async_height = spec->height;
	return source;
}

void oracle_ar_free(int side);
void oracle_ar_free(int side)
{
	struct ar_side *s = &ar_sides[side ? 1 : 0];
	if (!s->source)
		return;
	if (ar_watched == s)
		ar_watched = NULL;
	bfree(s->source);
	s->source = NULL;
}

/* Watch side `side` on this thread, clear the log and set the graphics
 * state to the spec's. */
void oracle_ar_watch(int side);
void oracle_ar_watch(int side)
{
	ar_watched = &ar_sides[side ? 1 : 0];
	ar_linear_srgb = ar_spec.linear_srgb;
	ar_fb_srgb = ar_spec.fb_srgb;
	ar_matrix = 0;
	ar_blend = 0;
	ar_state = 0;
	memset(&ar_log, 0, sizeof(ar_log));
}

void oracle_ar_log(struct oracle_ar_log *out);
void oracle_ar_log(struct oracle_ar_log *out)
{
	*out = ar_log;
}

/* What a side's source holds and the graphics state it left. */
struct oracle_ar_result {
	int64_t rotation;
	uint32_t width;
	uint32_t height;
	int32_t tex;
	int32_t texrender;
	int32_t space_case;
	int32_t matrix;
	int32_t blend;
	int32_t state;
	bool flip;
	bool linear_alpha;
	bool active;
	bool stale;
	bool linear_srgb;
	bool fb_srgb;
};

void oracle_ar_result(int side, struct oracle_ar_result *out);
void oracle_ar_result(int side, struct oracle_ar_result *out)
{
	struct ar_side *s = &ar_sides[side ? 1 : 0];
	const struct obs_source *source = s->source;
	struct ar_side *watched = ar_watched;

	memset(out, 0, sizeof(*out));
	ar_watched = s;
	out->rotation = (int64_t)source->async_rotation;
	out->width = source->async_width;
	out->height = source->async_height;
	out->tex = ar_tex_token(source->async_textures[0]);
	out->texrender = ar_texrender_token(source->async_texrender);
	out->space_case = ar_space_case(source);
	ar_watched = watched;
	out->matrix = ar_matrix;
	out->blend = ar_blend;
	out->state = ar_state;
	out->flip = source->async_flip;
	out->linear_alpha = source->async_linear_alpha;
	out->active = source->async_active;
	out->stale = source->async_textures_stale;
	out->linear_srgb = ar_linear_srgb;
	out->fb_srgb = ar_fb_srgb;
}

/* Whether the two sides' sources are byte for byte the same outside their
 * own tables: the texture and texrender pointers are taken from side 0 (the
 * parity test compares them by token). */
bool oracle_ar_same(void);
bool oracle_ar_same(void)
{
	struct obs_source *x = bmemdup(ar_sides[0].source, sizeof(struct obs_source));
	struct obs_source *y = bmemdup(ar_sides[1].source, sizeof(struct obs_source));
	y->async_textures[0] = x->async_textures[0];
	y->async_texrender = x->async_texrender;
	bool same = memcmp(x, y, sizeof(*x)) == 0;
	bfree(x);
	bfree(y);
	return same;
}

size_t oracle_ar_events(void);
size_t oracle_ar_events(void)
{
	return AR_EVENTS;
}

/* The original, as the C reference runs it, on side 0. */
void oracle_ar_run(void);
void oracle_ar_run(void)
{
	oracle_obs_source_render_async_video(ar_sides[0].source);
}
