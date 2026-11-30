/* Tier 3: the unchanged extracted source_render() and its hidden wrapper
 * (libobs/obs-source-convert-render.c.h), the wrapper renamed
 * oracle_obs_source_default_render_source_render, against the Rust export,
 * over the real source layout. The draw decisions it asks are the oracle's
 * original C (source_draw_plan.c).
 *
 * The production adapters the Rust export calls
 * (libobs/obs-source-convert-render-fields.c.h) are compiled here under
 * their real names, the one definition of each in the test binaries. Both
 * they and the original go through the same stand-ins: the profiler's begin
 * and end, the current colour space, the source's colour space, the format
 * of a space, the SDR white level, the texrender's format, destroy, create,
 * reset, begin, end and texture, the base size, blending, the clear, the
 * ortho, the source's video_render, the default effect (obs->video), the
 * technique and param lookups, the framebuffer sRGB flag, the texture and
 * float sets, the blend stack, the technique and pass calls and the sprite
 * log one event each, with the blend depth and the texrender, technique,
 * pass and profiler state at that moment. With the clobber bits set the
 * stand-ins also rewrite context.data, color_space_texrender and
 * info.video_render as they go, so a field read in another place than the
 * C's shows. The log is per thread.
 *
 * Each side of a case (0 the C, 1 the Rust) has its own source, data,
 * effects, techniques, params, textures, texrenders and timer, so the two
 * can be compared by token and byte for byte afterwards. */
#define _NO_CRT_STDIO_INLINE
#include <stddef.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"

#define CR_DATA 3
#define CR_TEXRENDERS 4
/* the texrender gs_texrender_create() gives */
#define CR_CREATED 3
#define CR_TECHS 7
#define CR_PARAMS 3
#define CR_EVENTS 64
/* the token of a pointer that is none of the side's */
#define CR_FOREIGN 99

enum cr_kind {
	CR_BEGIN = 1,
	CR_END,
	CR_COLOR_SPACE,
	CR_SOURCE_SPACE,
	CR_FORMAT,
	CR_WHITE,
	CR_TR_FORMAT,
	CR_TR_DESTROY,
	CR_TR_CREATE,
	CR_TR_RESET,
	CR_WIDTH,
	CR_HEIGHT,
	CR_TR_BEGIN,
	CR_BLENDING,
	CR_CLEAR,
	CR_ORTHO,
	CR_RENDER,
	CR_TR_END,
	CR_TECHNIQUE,
	CR_FB_GET,
	CR_FB_SET,
	CR_TR_TEXTURE,
	CR_PARAM,
	CR_SET_TEXTURE_SRGB,
	CR_SET_FLOAT,
	CR_BLEND_PUSH,
	CR_BLEND_FUNCTION,
	CR_TECH_BEGIN,
	CR_PASS_BEGIN,
	CR_DRAW,
	CR_PASS_END,
	CR_TECH_END,
	CR_BLEND_POP,
	CR_RENDER_B,
	CR_ORTHO_Z,
	CR_CLEAR_B,
};

struct oracle_cr_event {
	uint32_t kind;
	int32_t blend;
	/* bit 0: in a technique, bit 1: in a pass, bit 2: profiling, bit 3: in
	 * the texrender, bit 4: blending off */
	int32_t state;
	int32_t pad;
	int64_t a;
	int64_t b;
	int64_t c;
	int64_t d;
};

struct oracle_cr_log {
	uint32_t events;
	struct oracle_cr_event event[CR_EVENTS];
};

/* A case: the source's fields and the graphics state. A token of -1 is
 * NULL. Mirrored by the parity test. */
struct oracle_cr_spec {
	uint64_t start;
	float white;
	int32_t current_space;
	int32_t source_space;
	uint32_t width;
	uint32_t height;
	/* the texrender the source holds, and the format of each (0 to 2) */
	int32_t texrender;
	int32_t formats[CR_TEXRENDERS];
	/* the data the source holds */
	int32_t data;
	/* the effect the caller passes: 0 the side's, -1 NULL */
	int32_t effect;
	uint32_t passes;
	/* bit 0: the profiler's begin points context.data at data 1; bit 1:
	 * gs_get_color_space() points it at data 2; bit 2: the texrender's
	 * format query points color_space_texrender at texrender 1; bit 3:
	 * gs_texrender_reset() points it at texrender 2; bit 4: video_render
	 * points it at texrender 0; bit 5: gs_enable_blending(false) swaps
	 * info.video_render for the second stand-in; bit 6: gs_texrender_end()
	 * points it at texrender 1; bit 7: obs_source_get_color_space() clears
	 * it */
	uint32_t clobber;
	/* bit i < 6: the technique of value i is not found; bit 6: no "image";
	 * bit 7: no "multiplier" */
	uint32_t missing;
	bool timer;
	bool create_fails;
	bool begin_fails;
	bool no_texture;
	bool no_default_effect;
	bool fb_srgb;
};

struct cr_object {
	uint32_t id;
};

struct cr_side {
	struct obs_source *source;
	struct cr_object data[CR_DATA];
	struct cr_object effect;
	struct cr_object default_effect;
	struct cr_object techs[CR_TECHS];
	struct cr_object params[CR_PARAMS];
	struct cr_object textures[CR_TEXRENDERS];
	struct cr_object texrenders[CR_TEXRENDERS];
	struct cr_object timer;
	int32_t formats[CR_TEXRENDERS];
	uint32_t destroyed;
};

static THREAD_LOCAL struct cr_side cr_sides[2];
static THREAD_LOCAL struct oracle_cr_spec cr_spec;
static THREAD_LOCAL struct oracle_cr_log cr_log;
static THREAD_LOCAL struct cr_side *cr_watched;
static THREAD_LOCAL struct obs_core *cr_core;
static THREAD_LOCAL bool cr_fb_srgb;
static THREAD_LOCAL int32_t cr_blend;
static THREAD_LOCAL int32_t cr_state;

static void cr_record(uint32_t kind, int64_t a, int64_t b, int64_t c, int64_t d)
{
	if (cr_log.events >= CR_EVENTS)
		return;
	struct oracle_cr_event *e = &cr_log.event[cr_log.events++];
	e->kind = kind;
	e->blend = cr_blend;
	e->state = cr_state;
	e->a = a;
	e->b = b;
	e->c = c;
	e->d = d;
}

static int64_t cr_bits(float value)
{
	uint32_t bits;
	memcpy(&bits, &value, sizeof(bits));
	return (int64_t)bits;
}

/* The index of `p` in a table of the watched side, -1 for NULL. */
static int32_t cr_token(const void *p, const struct cr_object *table, size_t n)
{
	if (!p)
		return -1;
	if (!cr_watched)
		return CR_FOREIGN;
	const struct cr_object *o = p;
	if (o >= table && o < table + n)
		return (int32_t)(o - table);
	return CR_FOREIGN;
}

#define CR_TOKEN(p, field, n) (cr_watched ? cr_token((p), cr_watched->field, (n)) : ((p) ? CR_FOREIGN : -1))

static int32_t cr_texrender_token(const void *p)
{
	return CR_TOKEN(p, texrenders, CR_TEXRENDERS);
}

static void *cr_texrender_ptr(int32_t token)
{
	if (!cr_watched || token < 0 || token >= CR_TEXRENDERS)
		return NULL;
	return &cr_watched->texrenders[token];
}

static void *cr_data_ptr(int32_t token)
{
	if (!cr_watched || token < 0 || token >= CR_DATA)
		return NULL;
	return &cr_watched->data[token];
}

static uint64_t cr_begin(gs_timer_t **timer)
{
	cr_record(CR_BEGIN, timer && *timer == NULL ? 1 : 0, 0, 0, 0);
	cr_state |= 4;
	if (timer)
		*timer = cr_spec.timer && cr_watched ? (gs_timer_t *)&cr_watched->timer : NULL;
	if ((cr_spec.clobber & 1) && cr_watched)
		cr_watched->source->context.data = cr_data_ptr(1);
	return cr_spec.start;
}

static void cr_end(obs_source_t *source, uint64_t start, gs_timer_t *timer)
{
	cr_state &= ~4;
	cr_record(CR_END, cr_watched && source == cr_watched->source ? 1 : 0, (int64_t)start,
		  cr_watched ? cr_token(timer, &cr_watched->timer, 1) : -1, 0);
}

static enum gs_color_space cr_color_space(void)
{
	cr_record(CR_COLOR_SPACE, 0, 0, 0, 0);
	if ((cr_spec.clobber & 2) && cr_watched)
		cr_watched->source->context.data = cr_data_ptr(2);
	return (enum gs_color_space)cr_spec.current_space;
}

static enum gs_color_space cr_source_space(obs_source_t *source, size_t count,
					   const enum gs_color_space *preferred_spaces)
{
	cr_record(CR_SOURCE_SPACE, cr_watched && source == cr_watched->source ? 1 : 0, (int64_t)count,
		  preferred_spaces ? (int64_t)preferred_spaces[0] : -1, 0);
	if ((cr_spec.clobber & 128) && cr_watched)
		cr_watched->source->color_space_texrender = NULL;
	return (enum gs_color_space)cr_spec.source_space;
}

static enum gs_color_format cr_format(enum gs_color_space space)
{
	cr_record(CR_FORMAT, (int64_t)space, 0, 0, 0);
	/* the side's formats 0 to 2, by space */
	return (enum gs_color_format)((int)space & 3);
}

static float cr_white(void)
{
	cr_record(CR_WHITE, 0, 0, 0, 0);
	return cr_spec.white;
}

static enum gs_color_format cr_tr_format(const gs_texrender_t *texrender)
{
	const int32_t token = cr_texrender_token(texrender);
	cr_record(CR_TR_FORMAT, token, 0, 0, 0);
	if ((cr_spec.clobber & 4) && cr_watched)
		cr_watched->source->color_space_texrender = cr_texrender_ptr(1);
	if (token < 0 || token >= CR_TEXRENDERS || !cr_watched)
		return GS_UNKNOWN;
	return (enum gs_color_format)cr_watched->formats[token];
}

static void cr_tr_destroy(gs_texrender_t *texrender)
{
	const int32_t token = cr_texrender_token(texrender);
	cr_record(CR_TR_DESTROY, token, 0, 0, 0);
	if (cr_watched && token >= 0 && token < CR_TEXRENDERS)
		cr_watched->destroyed |= 1u << token;
}

static gs_texrender_t *cr_tr_create(enum gs_color_format format, enum gs_zstencil_format zsformat)
{
	cr_record(CR_TR_CREATE, (int64_t)format, (int64_t)zsformat, 0, 0);
	if (cr_spec.create_fails || !cr_watched)
		return NULL;
	cr_watched->formats[CR_CREATED] = (int32_t)format;
	cr_watched->destroyed &= ~(1u << CR_CREATED);
	return cr_texrender_ptr(CR_CREATED);
}

static void cr_tr_reset(gs_texrender_t *texrender)
{
	cr_record(CR_TR_RESET, cr_texrender_token(texrender), 0, 0, 0);
	if ((cr_spec.clobber & 8) && cr_watched)
		cr_watched->source->color_space_texrender = cr_texrender_ptr(2);
}

static uint32_t cr_width(const obs_source_t *source)
{
	cr_record(CR_WIDTH, cr_watched && source == cr_watched->source ? 1 : 0, 0, 0, 0);
	return cr_spec.width;
}

static uint32_t cr_height(const obs_source_t *source)
{
	cr_record(CR_HEIGHT, cr_watched && source == cr_watched->source ? 1 : 0, 0, 0, 0);
	return cr_spec.height;
}

static bool cr_tr_begin(gs_texrender_t *texrender, uint32_t cx, uint32_t cy, enum gs_color_space space)
{
	cr_record(CR_TR_BEGIN, cr_texrender_token(texrender), (int64_t)cx, (int64_t)cy, (int64_t)space);
	const bool ok = texrender && cx && cy && !cr_spec.begin_fails;
	if (ok)
		cr_state |= 8;
	return ok;
}

void cr_render_b(void *data, gs_effect_t *effect);

static void cr_blending(bool enable)
{
	cr_record(CR_BLENDING, enable, 0, 0, 0);
	if (enable)
		cr_state &= ~16;
	else
		cr_state |= 16;
	if (!enable && (cr_spec.clobber & 32) && cr_watched)
		cr_watched->source->info.video_render = cr_render_b;
}

static void cr_clear(uint32_t flags, const struct vec4 *color, float depth, uint8_t stencil)
{
	cr_record(CR_CLEAR, (int64_t)flags, color ? cr_bits(color->x) : -1, color ? cr_bits(color->y) : -1,
		  color ? cr_bits(color->z) : -1);
	cr_record(CR_CLEAR_B, color ? cr_bits(color->w) : -1, cr_bits(depth), (int64_t)stencil, 0);
}

static void cr_ortho(float left, float right, float top, float bottom, float znear, float zfar)
{
	cr_record(CR_ORTHO, cr_bits(left), cr_bits(right), cr_bits(top), cr_bits(bottom));
	cr_record(CR_ORTHO_Z, cr_bits(znear), cr_bits(zfar), 0, 0);
}

static int32_t cr_effect_token(const void *effect)
{
	if (!effect)
		return -1;
	if (!cr_watched)
		return CR_FOREIGN;
	if (effect == &cr_watched->effect)
		return 0;
	if (effect == &cr_watched->default_effect)
		return 1;
	return CR_FOREIGN;
}

static void cr_render_common(uint32_t kind, void *data, gs_effect_t *effect)
{
	cr_record(kind, CR_TOKEN(data, data, CR_DATA), cr_effect_token(effect), 0, 0);
	if ((cr_spec.clobber & 16) && cr_watched)
		cr_watched->source->color_space_texrender = cr_texrender_ptr(0);
}

static void cr_render(void *data, gs_effect_t *effect)
{
	cr_render_common(CR_RENDER, data, effect);
}

void cr_render_b(void *data, gs_effect_t *effect)
{
	cr_render_common(CR_RENDER_B, data, effect);
}

static void cr_tr_end(gs_texrender_t *texrender)
{
	cr_state &= ~8;
	cr_record(CR_TR_END, cr_texrender_token(texrender), 0, 0, 0);
	if ((cr_spec.clobber & 64) && cr_watched)
		cr_watched->source->color_space_texrender = cr_texrender_ptr(1);
}

static const char *const cr_tech_names[CR_TECHS - 1] = {
	"Draw",
	"DrawMultiply",
	"DrawTonemap",
	"DrawMultiplyTonemap",
	"DrawNonlinearAlpha",
	"DrawNonlinearAlphaMultiply",
};

static gs_technique_t *cr_get_technique(const gs_effect_t *effect, const char *name)
{
	int32_t index = CR_TECHS - 1;
	for (int32_t i = 0; i < CR_TECHS - 1; i++) {
		if (name && strcmp(name, cr_tech_names[i]) == 0)
			index = i;
	}
	cr_record(CR_TECHNIQUE, cr_effect_token(effect), index, 0, 0);
	if (!effect || !cr_watched || (index < 6 && (cr_spec.missing & (1u << index))))
		return NULL;
	return (gs_technique_t *)&cr_watched->techs[index];
}

static int32_t cr_tech_token(const gs_technique_t *tech)
{
	return CR_TOKEN(tech, techs, CR_TECHS);
}

static bool cr_fb_get(void)
{
	cr_record(CR_FB_GET, cr_fb_srgb, 0, 0, 0);
	return cr_fb_srgb;
}

static void cr_fb_set(bool enable)
{
	cr_record(CR_FB_SET, enable, 0, 0, 0);
	cr_fb_srgb = enable;
}

static gs_texture_t *cr_tr_texture(const gs_texrender_t *texrender)
{
	const int32_t token = cr_texrender_token(texrender);
	cr_record(CR_TR_TEXTURE, token, 0, 0, 0);
	if (cr_spec.no_texture || !cr_watched || token < 0 || token >= CR_TEXRENDERS)
		return NULL;
	return (gs_texture_t *)&cr_watched->textures[token];
}

static int32_t cr_tex_token(const void *tex)
{
	return CR_TOKEN(tex, textures, CR_TEXRENDERS);
}

static gs_eparam_t *cr_get_param(const gs_effect_t *effect, const char *name)
{
	int32_t index = 2;
	if (name && strcmp(name, "image") == 0)
		index = 0;
	else if (name && strcmp(name, "multiplier") == 0)
		index = 1;
	cr_record(CR_PARAM, cr_effect_token(effect), index, 0, 0);
	if (!effect || !cr_watched || (index == 0 && (cr_spec.missing & 64)) || (index == 1 && (cr_spec.missing & 128)))
		return NULL;
	return (gs_eparam_t *)&cr_watched->params[index];
}

static int32_t cr_param_token(const gs_eparam_t *param)
{
	return CR_TOKEN(param, params, CR_PARAMS);
}

static void cr_set_texture_srgb(gs_eparam_t *param, gs_texture_t *tex)
{
	cr_record(CR_SET_TEXTURE_SRGB, cr_param_token(param), cr_tex_token(tex), 0, 0);
}

static void cr_set_float(gs_eparam_t *param, float value)
{
	cr_record(CR_SET_FLOAT, cr_param_token(param), cr_bits(value), 0, 0);
}

static void cr_blend_push(void)
{
	cr_blend++;
	cr_record(CR_BLEND_PUSH, 0, 0, 0, 0);
}

static void cr_blend_function(enum gs_blend_type src, enum gs_blend_type dest)
{
	cr_record(CR_BLEND_FUNCTION, (int64_t)src, (int64_t)dest, 0, 0);
}

static size_t cr_tech_begin(gs_technique_t *tech)
{
	cr_record(CR_TECH_BEGIN, cr_tech_token(tech), 0, 0, 0);
	if (!tech)
		return 0;
	cr_state |= 1;
	return cr_spec.passes;
}

static bool cr_pass_begin(gs_technique_t *tech, size_t pass)
{
	cr_record(CR_PASS_BEGIN, cr_tech_token(tech), (int64_t)pass, 0, 0);
	cr_state |= 2;
	return true;
}

static void cr_draw(gs_texture_t *tex, uint32_t flip, uint32_t width, uint32_t height)
{
	cr_record(CR_DRAW, cr_tex_token(tex), (int64_t)flip, (int64_t)width, (int64_t)height);
}

static void cr_pass_end(gs_technique_t *tech)
{
	cr_state &= ~2;
	cr_record(CR_PASS_END, cr_tech_token(tech), 0, 0, 0);
}

static void cr_tech_end(gs_technique_t *tech)
{
	cr_state &= ~1;
	cr_record(CR_TECH_END, cr_tech_token(tech), 0, 0, 0);
}

static void cr_blend_pop(void)
{
	cr_blend--;
	cr_record(CR_BLEND_POP, 0, 0, 0, 0);
}

#define obs cr_core
#define source_profiler_source_render_begin cr_begin
#define source_profiler_source_render_end cr_end
#define gs_get_color_space cr_color_space
#define obs_source_get_color_space cr_source_space
#define gs_get_format_from_space cr_format
#define obs_get_video_sdr_white_level cr_white
#define gs_texrender_get_format cr_tr_format
#define gs_texrender_destroy cr_tr_destroy
#define gs_texrender_create cr_tr_create
#define gs_texrender_reset cr_tr_reset
#define obs_source_base_width cr_width
#define obs_source_base_height cr_height
#define gs_texrender_begin_with_color_space cr_tr_begin
#define gs_enable_blending cr_blending
#define gs_clear cr_clear
#define gs_ortho cr_ortho
#define gs_texrender_end cr_tr_end
#define gs_effect_get_technique cr_get_technique
#define gs_framebuffer_srgb_enabled cr_fb_get
#define gs_enable_framebuffer_srgb cr_fb_set
#define gs_texrender_get_texture cr_tr_texture
#define gs_effect_get_param_by_name cr_get_param
#define gs_effect_set_texture_srgb cr_set_texture_srgb
#define gs_effect_set_float cr_set_float
#define gs_blend_state_push cr_blend_push
#define gs_blend_function cr_blend_function
#define gs_technique_begin cr_tech_begin
#define gs_technique_begin_pass cr_pass_begin
#define gs_draw_sprite cr_draw
#define gs_technique_end_pass cr_pass_end
#define gs_technique_end cr_tech_end
#define gs_blend_state_pop cr_blend_pop

#define obs_source_default_render_source_render oracle_obs_source_default_render_source_render
#define obs_source_draw_plan_convert oracle_obs_source_draw_plan_convert
#define obs_source_draw_plan_technique oracle_obs_source_draw_plan_technique
#define obs_source_draw_plan_reads_white_level oracle_obs_source_draw_plan_reads_white_level
#define obs_source_draw_plan_multiplier oracle_obs_source_draw_plan_multiplier

bool oracle_obs_source_draw_plan_convert(int source_space, int current_space);
enum obs_source_draw_technique oracle_obs_source_draw_plan_technique(int source_space, int current_space,
								     bool nonlinear_alpha);
bool oracle_obs_source_draw_plan_reads_white_level(int source_space, int current_space);
float oracle_obs_source_draw_plan_multiplier(int source_space, int current_space, float sdr_white_level);

#include "source-convert-render.inc"

#undef obs_source_draw_plan_multiplier
#undef obs_source_draw_plan_reads_white_level
#undef obs_source_draw_plan_technique
#undef obs_source_draw_plan_convert
#undef obs_source_default_render_source_render

#include "source-convert-render-fields.inc"

#undef gs_blend_state_pop
#undef gs_technique_end
#undef gs_technique_end_pass
#undef gs_draw_sprite
#undef gs_technique_begin_pass
#undef gs_technique_begin
#undef gs_blend_function
#undef gs_blend_state_push
#undef gs_effect_set_float
#undef gs_effect_set_texture_srgb
#undef gs_effect_get_param_by_name
#undef gs_texrender_get_texture
#undef gs_enable_framebuffer_srgb
#undef gs_framebuffer_srgb_enabled
#undef gs_effect_get_technique
#undef gs_texrender_end
#undef gs_ortho
#undef gs_clear
#undef gs_enable_blending
#undef gs_texrender_begin_with_color_space
#undef obs_source_base_height
#undef obs_source_base_width
#undef gs_texrender_reset
#undef gs_texrender_create
#undef gs_texrender_destroy
#undef gs_texrender_get_format
#undef obs_get_video_sdr_white_level
#undef gs_get_format_from_space
#undef obs_source_get_color_space
#undef gs_get_color_space
#undef source_profiler_source_render_end
#undef source_profiler_source_render_begin
#undef obs

/* ------------------------------------------------------------------------ */
/* the fixtures */

/* Side `side`'s source, set to `spec` (which also becomes the stand-ins'
 * script). */
struct obs_source *oracle_cr_new(const struct oracle_cr_spec *spec, int side);
struct obs_source *oracle_cr_new(const struct oracle_cr_spec *spec, int side)
{
	struct cr_side *s = &cr_sides[side ? 1 : 0];
	struct obs_source *source = bzalloc(sizeof(struct obs_source));

	cr_spec = *spec;
	s->source = source;
	s->destroyed = 0;
	for (int i = 0; i < CR_TEXRENDERS; i++)
		s->formats[i] = spec->formats[i];
	struct cr_side *watched = cr_watched;
	cr_watched = s;
	source->context.data = cr_data_ptr(spec->data);
	source->color_space_texrender = cr_texrender_ptr(spec->texrender);
	cr_watched = watched;
	source->info.video_render = cr_render;
	return source;
}

void oracle_cr_free(int side);
void oracle_cr_free(int side)
{
	struct cr_side *s = &cr_sides[side ? 1 : 0];
	if (!s->source)
		return;
	if (cr_watched == s)
		cr_watched = NULL;
	bfree(s->source);
	s->source = NULL;
}

/* Watch side `side` on this thread, clear the log and set the graphics
 * state and obs->video.default_effect to the spec's. */
void oracle_cr_watch(int side);
void oracle_cr_watch(int side)
{
	cr_watched = &cr_sides[side ? 1 : 0];
	if (!cr_core)
		cr_core = bzalloc(sizeof(struct obs_core));
	cr_core->video.default_effect = cr_spec.no_default_effect ? NULL : (gs_effect_t *)&cr_watched->default_effect;
	cr_fb_srgb = cr_spec.fb_srgb;
	cr_blend = 0;
	cr_state = 0;
	memset(&cr_log, 0, sizeof(cr_log));
}

void oracle_cr_log(struct oracle_cr_log *out);
void oracle_cr_log(struct oracle_cr_log *out)
{
	*out = cr_log;
}

/* The caller's effect of the watched side, NULL for -1. */
void *oracle_cr_effect(void);
void *oracle_cr_effect(void)
{
	if (!cr_watched || cr_spec.effect < 0)
		return NULL;
	return &cr_watched->effect;
}

/* What a side's source holds and the graphics state it left. */
struct oracle_cr_result {
	int32_t texrender;
	int32_t data;
	int32_t blend;
	int32_t state;
	uint32_t destroyed;
	int32_t created_format;
	bool fb_srgb;
	/* 0: the first stand-in, 1: the second, 2: another */
	uint8_t render;
};

void oracle_cr_result(int side, struct oracle_cr_result *out);
void oracle_cr_result(int side, struct oracle_cr_result *out)
{
	struct cr_side *s = &cr_sides[side ? 1 : 0];
	const struct obs_source *source = s->source;
	struct cr_side *watched = cr_watched;

	memset(out, 0, sizeof(*out));
	cr_watched = s;
	out->texrender = cr_texrender_token(source->color_space_texrender);
	out->data = CR_TOKEN(source->context.data, data, CR_DATA);
	cr_watched = watched;
	out->blend = cr_blend;
	out->state = cr_state;
	out->destroyed = s->destroyed;
	out->created_format = s->formats[CR_CREATED];
	out->fb_srgb = cr_fb_srgb;
	out->render = source->info.video_render == cr_render ? 0 : source->info.video_render == cr_render_b ? 1 : 2;
}

/* Whether the two sides' sources are byte for byte the same outside their
 * own tables: the data, texrender and video_render pointers are taken from
 * side 0 (the parity test compares them by token). */
bool oracle_cr_same(void);
bool oracle_cr_same(void)
{
	struct obs_source *x = bmemdup(cr_sides[0].source, sizeof(struct obs_source));
	struct obs_source *y = bmemdup(cr_sides[1].source, sizeof(struct obs_source));
	y->context.data = x->context.data;
	y->color_space_texrender = x->color_space_texrender;
	y->info.video_render = x->info.video_render;
	bool same = memcmp(x, y, sizeof(*x)) == 0;
	bfree(x);
	bfree(y);
	return same;
}

size_t oracle_cr_events(void);
size_t oracle_cr_events(void)
{
	return CR_EVENTS;
}

/* The original, as the C reference runs it, on side 0. */
void oracle_cr_run(void *effect);
void oracle_cr_run(void *effect)
{
	oracle_obs_source_default_render_source_render(cr_sides[0].source, effect);
}
