/* Tier 3: the unchanged extracted update_async_textures() and
 * update_async_texture() (libobs/obs-source-async-textures.c.h: with
 * update_async_texrender(), upload_raw_frame(),
 * select_conversion_technique(), need_linear_output() and set_eparam()),
 * renamed oracle_update_async_textures and oracle_update_async_texture,
 * against the Rust exports, over the real source and frame layouts. The
 * upload decisions and the conversion plan it asks are the oracle's
 * original C (source_async_upload.c, source_conversion_plan.c).
 *
 * The production adapters the Rust exports call
 * (libobs/obs-source-async-textures-fields.c.h) are compiled here under
 * their real names, the one definition of each in the test binaries. Both
 * they and the original go through the same stand-ins: the image upload,
 * the debug marker, the texrender reset, begin and end, the technique and
 * param lookups, the framebuffer sRGB flag, blending, the technique and
 * pass calls, the texture, float, vec4 and value sets, the SDR white
 * level, the HDR peak level getter and the draw log one event each, with
 * the technique, pass, texrender, marker, blending and framebuffer state at
 * that moment. obs is a per-thread stand-in core holding the conversion
 * effect and hdr_nominal_peak_level. With the clobber bits set the
 * stand-ins also rewrite the source's fields, its texture array and the
 * frame as they go, so a value read in another place than the C's shows.
 * The log is per thread.
 *
 * Each side of a case (0 the C, 1 the Rust) has its own source, frame,
 * effect, technique, params, textures, texrenders and plane buffers, so the
 * two can be compared by token and byte for byte afterwards. */
#define _NO_CRT_STDIO_INLINE
#include <stddef.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"

#define AT_TEXTURES 8
#define AT_TEXRENDERS 2
#define AT_PARAMS 20
#define AT_EVENTS 160
/* the token of a pointer that is none of the side's */
#define AT_FOREIGN 99

enum at_kind {
	AT_SET_IMAGE = 1,
	AT_MARKER_BEGIN,
	AT_MARKER_END,
	AT_RESET,
	AT_TECHNIQUE,
	AT_BEGIN,
	AT_FB_GET,
	AT_FB_SET,
	AT_BLENDING,
	AT_TECH_BEGIN,
	AT_PASS_BEGIN,
	AT_PARAM,
	AT_SET_TEXTURE,
	AT_SET_FLOAT,
	AT_WHITE,
	AT_PEAK_LEVEL,
	AT_SET_VEC4,
	AT_SET_VAL,
	AT_DRAW,
	AT_PASS_END,
	AT_TECH_END,
	AT_END,
};

struct oracle_atex_event {
	uint32_t kind;
	/* bit 0: in a technique, bit 1: in a pass, bit 2: in the texrender,
	 * bit 3: in the debug marker, bit 4: blending off, bit 5: framebuffer
	 * sRGB on */
	int32_t state;
	int64_t a;
	int64_t b;
	int64_t c;
	int64_t d;
};

struct oracle_atex_log {
	uint32_t events;
	struct oracle_atex_event event[AT_EVENTS];
};

/* A case: the source's fields, the frame and the graphics state. A token
 * of -1 is NULL. Mirrored by the parity test. */
struct oracle_atex_spec {
	float matrix[16];
	float range_min[3];
	float range_max[3];
	/* obs->video.hdr_nominal_peak_level */
	float peak;
	float white;
	int32_t format;
	/* the format clobber bit 1 toggles the frame to */
	int32_t format2;
	uint32_t width;
	uint32_t height;
	uint32_t linesize[MAX_AV_PLANES];
	int32_t tex[MAX_AV_PLANES];
	int32_t texrender;
	/* bit 0: each gs_texture_set_image() grows async_width by 3 and
	 * async_height by 5; bit 1: gs_effect_get_technique() toggles the
	 * frame's format between format and format2; bit 2:
	 * gs_texrender_begin() moves the frame's trc on by one and flips its
	 * full_range; bit 3: gs_enable_blending(false) toggles textures 1 to 3
	 * of the source's array between NULL and textures 5 to 7; bit 4: each
	 * gs_effect_set_float() adds 1 to the frame's max_luminance and to
	 * every colour matrix entry; bit 5: each gs_effect_set_vec4() flips the
	 * frame's full_range; bit 6: obs_get_video_sdr_white_level() adds 500
	 * to hdr_nominal_peak_level; bit 7: gs_texrender_reset() flips
	 * async_gpu_conversion, the frame's flip and its linear alpha flag */
	uint32_t clobber;
	/* bit 0: no conversion effect; bit 1: the technique is not found;
	 * bit 2: no param is found */
	uint32_t missing;
	uint16_t max_luminance;
	uint8_t trc;
	uint8_t flags;
	bool full_range;
	bool flip;
	bool gpu_conversion;
	bool begins;
	bool fb_srgb;
	bool single;
};

struct at_object {
	uint32_t id;
};

static const char *const at_param_names[AT_PARAMS - 1] = {
	"image",
	"image1",
	"image2",
	"image3",
	"width",
	"height",
	"width_d2",
	"height_d2",
	"width_x2_i",
	"height_x2_i",
	"maximum_over_sdr_white_nits",
	"hlg_exponent",
	"hdr_lw",
	"hdr_lmax",
	"color_vec0",
	"color_vec1",
	"color_vec2",
	"color_range_min",
	"color_range_max",
};

struct at_side {
	struct obs_source *source;
	struct obs_source_frame *frame;
	struct at_object effect;
	struct at_object tech;
	struct at_object params[AT_PARAMS];
	struct at_object textures[AT_TEXTURES];
	struct at_object texrenders[AT_TEXRENDERS];
	uint8_t planes[MAX_AV_PLANES];
};

static THREAD_LOCAL struct at_side at_sides[2];
static THREAD_LOCAL struct oracle_atex_spec at_spec;
static THREAD_LOCAL struct oracle_atex_log at_log;
static THREAD_LOCAL struct at_side *at_watched;
static THREAD_LOCAL struct obs_core *at_core;
static THREAD_LOCAL bool at_fb_srgb;
static THREAD_LOCAL int32_t at_state;

static void at_record(uint32_t kind, int64_t a, int64_t b, int64_t c, int64_t d)
{
	if (at_log.events >= AT_EVENTS)
		return;
	struct oracle_atex_event *e = &at_log.event[at_log.events++];
	e->kind = kind;
	e->state = at_state | (at_fb_srgb ? 32 : 0);
	e->a = a;
	e->b = b;
	e->c = c;
	e->d = d;
}

static int64_t at_bits(float value)
{
	uint32_t bits;
	memcpy(&bits, &value, sizeof(bits));
	return (int64_t)bits;
}

/* Two floats in one field. */
static int64_t at_bits2(float lo, float hi)
{
	return (int64_t)((uint64_t)at_bits(lo) | ((uint64_t)at_bits(hi) << 32));
}

/* FNV-1a of a name, -1 for NULL. */
static int64_t at_name(const char *name)
{
	if (!name)
		return -1;
	uint64_t h = 0xcbf29ce484222325ULL;
	for (const char *p = name; *p; p++) {
		h ^= (uint8_t)*p;
		h *= 0x100000001b3ULL;
	}
	return (int64_t)(h >> 1);
}

/* The index of `p` in a table of the watched side, -1 for NULL. */
static int32_t at_token(const void *p, const void *table, size_t size, size_t n)
{
	if (!p)
		return -1;
	if (!at_watched)
		return AT_FOREIGN;
	const uint8_t *b = table;
	const uint8_t *q = p;
	if (q >= b && q < b + size * n && (size_t)(q - b) % size == 0)
		return (int32_t)((size_t)(q - b) / size);
	return AT_FOREIGN;
}

static int32_t at_tex_token(const void *p)
{
	return at_token(p, at_watched ? at_watched->textures : NULL, sizeof(struct at_object), AT_TEXTURES);
}

static int32_t at_texrender_token(const void *p)
{
	return at_token(p, at_watched ? at_watched->texrenders : NULL, sizeof(struct at_object), AT_TEXRENDERS);
}

static int32_t at_effect_token(const void *p)
{
	return at_token(p, at_watched ? &at_watched->effect : NULL, sizeof(struct at_object), 1);
}

static int32_t at_tech_token(const void *p)
{
	return at_token(p, at_watched ? &at_watched->tech : NULL, sizeof(struct at_object), 1);
}

static int32_t at_param_token(const void *p)
{
	return at_token(p, at_watched ? at_watched->params : NULL, sizeof(struct at_object), AT_PARAMS);
}

static int32_t at_plane_token(const void *p)
{
	return at_token(p, at_watched ? at_watched->planes : NULL, 1, MAX_AV_PLANES);
}

static gs_texture_t *at_tex_ptr(struct at_side *s, int32_t token)
{
	if (token < 0 || token >= AT_TEXTURES)
		return NULL;
	return (gs_texture_t *)&s->textures[token];
}

static gs_texrender_t *at_texrender_ptr(struct at_side *s, int32_t token)
{
	if (token < 0 || token >= AT_TEXRENDERS)
		return NULL;
	return (gs_texrender_t *)&s->texrenders[token];
}

static void at_set_image(gs_texture_t *tex, const uint8_t *data, uint32_t linesize, bool flip)
{
	at_record(AT_SET_IMAGE, at_tex_token(tex), at_plane_token(data), (int64_t)linesize, flip);
	if ((at_spec.clobber & 1) && at_watched) {
		at_watched->source->async_width += 3;
		at_watched->source->async_height += 5;
	}
}

/* The colour is graphics.h's GS_DEBUG_COLOR_CONVERT_FORMAT, which exists
 * only with GS_USE_DEBUG_MARKERS (0 there): the name is logged. */
static void at_marker_begin(const char *name)
{
	at_record(AT_MARKER_BEGIN, at_name(name), 0, 0, 0);
	at_state |= 8;
}

static void at_marker_end(void)
{
	at_state &= ~8;
	at_record(AT_MARKER_END, 0, 0, 0, 0);
}

static void at_reset(gs_texrender_t *texrender)
{
	at_record(AT_RESET, at_texrender_token(texrender), 0, 0, 0);
	if ((at_spec.clobber & 128) && at_watched) {
		obs_source_t *source = at_watched->source;
		struct obs_source_frame *frame = at_watched->frame;
		source->async_gpu_conversion = !source->async_gpu_conversion;
		frame->flip = !frame->flip;
		frame->flags ^= OBS_SOURCE_FRAME_LINEAR_ALPHA;
	}
}

static gs_technique_t *at_get_technique(const gs_effect_t *effect, const char *name)
{
	at_record(AT_TECHNIQUE, at_effect_token(effect), at_name(name), 0, 0);
	if ((at_spec.clobber & 2) && at_watched) {
		struct obs_source_frame *frame = at_watched->frame;
		frame->format = (enum video_format)((int32_t)frame->format == at_spec.format ? at_spec.format2
											     : at_spec.format);
	}
	if (!effect || !at_watched || (at_spec.missing & 2))
		return NULL;
	return (gs_technique_t *)&at_watched->tech;
}

static bool at_begin(gs_texrender_t *texrender, uint32_t cx, uint32_t cy)
{
	at_record(AT_BEGIN, at_texrender_token(texrender), (int64_t)cx, (int64_t)cy, 0);
	if ((at_spec.clobber & 4) && at_watched) {
		struct obs_source_frame *frame = at_watched->frame;
		frame->trc = (uint8_t)((frame->trc + 1) % 4);
		frame->full_range = !frame->full_range;
	}
	if (at_spec.begins)
		at_state |= 4;
	return at_spec.begins;
}

static bool at_fb_get(void)
{
	at_record(AT_FB_GET, at_fb_srgb, 0, 0, 0);
	return at_fb_srgb;
}

static void at_fb_set(bool enable)
{
	at_record(AT_FB_SET, enable, 0, 0, 0);
	at_fb_srgb = enable;
}

static void at_blending(bool enable)
{
	at_record(AT_BLENDING, enable, 0, 0, 0);
	if (enable)
		at_state &= ~16;
	else
		at_state |= 16;
	if (!enable && (at_spec.clobber & 8) && at_watched) {
		obs_source_t *source = at_watched->source;
		for (int c = 1; c < 4; c++)
			source->async_textures[c] = source->async_textures[c] ? NULL : at_tex_ptr(at_watched, c + 4);
	}
}

static size_t at_tech_begin(gs_technique_t *tech)
{
	at_record(AT_TECH_BEGIN, at_tech_token(tech), 0, 0, 0);
	at_state |= 1;
	return 1;
}

static bool at_pass_begin(gs_technique_t *tech, size_t pass)
{
	at_record(AT_PASS_BEGIN, at_tech_token(tech), (int64_t)pass, 0, 0);
	at_state |= 2;
	return true;
}

static gs_eparam_t *at_get_param(const gs_effect_t *effect, const char *name)
{
	int32_t index = AT_PARAMS - 1;
	for (int32_t i = 0; i < AT_PARAMS - 1; i++) {
		if (name && strcmp(name, at_param_names[i]) == 0)
			index = i;
	}
	at_record(AT_PARAM, at_effect_token(effect), index, 0, 0);
	if (!effect || !at_watched || (at_spec.missing & 4))
		return NULL;
	return (gs_eparam_t *)&at_watched->params[index];
}

static void at_set_texture(gs_eparam_t *param, gs_texture_t *tex)
{
	at_record(AT_SET_TEXTURE, at_param_token(param), at_tex_token(tex), 0, 0);
}

static void at_set_float(gs_eparam_t *param, float value)
{
	at_record(AT_SET_FLOAT, at_param_token(param), at_bits(value), 0, 0);
	if ((at_spec.clobber & 16) && at_watched) {
		struct obs_source_frame *frame = at_watched->frame;
		frame->max_luminance++;
		for (int i = 0; i < 16; i++)
			frame->color_matrix[i] += 1.0f;
	}
}

static float at_white(void)
{
	at_record(AT_WHITE, 0, 0, 0, 0);
	if ((at_spec.clobber & 64) && at_core)
		at_core->video.hdr_nominal_peak_level += 500.0f;
	return at_spec.white;
}

static float at_peak_level(void)
{
	at_record(AT_PEAK_LEVEL, 0, 0, 0, 0);
	return at_core ? at_core->video.hdr_nominal_peak_level : 0.0f;
}

static void at_set_vec4(gs_eparam_t *param, const struct vec4 *val)
{
	float v[4];
	memcpy(v, val->ptr, sizeof(v));
	at_record(AT_SET_VEC4, at_param_token(param), at_bits2(v[0], v[1]), at_bits2(v[2], v[3]), 0);
	if ((at_spec.clobber & 32) && at_watched)
		at_watched->frame->full_range = !at_watched->frame->full_range;
}

static void at_set_val(gs_eparam_t *param, const void *val, size_t size)
{
	int64_t which = AT_FOREIGN;
	float v[3] = {0};
	if (at_watched && val == at_watched->frame->color_range_min)
		which = 0;
	else if (at_watched && val == at_watched->frame->color_range_max)
		which = 1;
	if (val && size >= sizeof(v))
		memcpy(v, val, sizeof(v));
	at_record(AT_SET_VAL, at_param_token(param), which, (int64_t)size, at_bits2(v[0], v[1]) ^ at_bits(v[2]));
}

static void at_draw(enum gs_draw_mode mode, uint32_t start, uint32_t count)
{
	at_record(AT_DRAW, (int64_t)mode, (int64_t)start, (int64_t)count, 0);
}

static void at_pass_end(gs_technique_t *tech)
{
	at_state &= ~2;
	at_record(AT_PASS_END, at_tech_token(tech), 0, 0, 0);
}

static void at_tech_end(gs_technique_t *tech)
{
	at_state &= ~1;
	at_record(AT_TECH_END, at_tech_token(tech), 0, 0, 0);
}

static void at_end(gs_texrender_t *texrender)
{
	at_state &= ~4;
	at_record(AT_END, at_texrender_token(texrender), 0, 0, 0);
}

#pragma push_macro("GS_DEBUG_MARKER_BEGIN")
#pragma push_macro("GS_DEBUG_MARKER_END")
#undef GS_DEBUG_MARKER_BEGIN
#undef GS_DEBUG_MARKER_END
#define GS_DEBUG_MARKER_BEGIN(color, name) at_marker_begin(name)
#define GS_DEBUG_MARKER_END() at_marker_end()
#define obs at_core
#define gs_texture_set_image at_set_image
#define gs_texrender_reset at_reset
#define gs_effect_get_technique at_get_technique
#define gs_texrender_begin at_begin
#define gs_framebuffer_srgb_enabled at_fb_get
#define gs_enable_framebuffer_srgb at_fb_set
#define gs_enable_blending at_blending
#define gs_technique_begin at_tech_begin
#define gs_technique_begin_pass at_pass_begin
#define gs_effect_get_param_by_name at_get_param
#define gs_effect_set_texture at_set_texture
#define gs_effect_set_float at_set_float
#define obs_get_video_sdr_white_level at_white
#define obs_get_video_hdr_nominal_peak_level at_peak_level
#define gs_effect_set_vec4 at_set_vec4
#define gs_effect_set_val at_set_val
#define gs_draw at_draw
#define gs_technique_end_pass at_pass_end
#define gs_technique_end at_tech_end
#define gs_texrender_end at_end

#define update_async_textures oracle_update_async_textures
#define update_async_texture oracle_update_async_texture
#define obs_source_conversion_plan_fill oracle_obs_source_conversion_plan_fill
#define obs_source_async_upload_size_uniforms oracle_obs_source_async_upload_size_uniforms
#define obs_source_async_upload_hlg_peak oracle_obs_source_async_upload_hlg_peak
#define obs_source_async_upload_maximum_nits oracle_obs_source_async_upload_maximum_nits
#define obs_source_async_upload_over_sdr_white oracle_obs_source_async_upload_over_sdr_white
#define obs_source_async_upload_hdr_lw oracle_obs_source_async_upload_hdr_lw
#define obs_source_async_upload_sets_range oracle_obs_source_async_upload_sets_range
#define obs_source_async_upload_linear_alpha oracle_obs_source_async_upload_linear_alpha
#define obs_source_async_upload_uses_texrender oracle_obs_source_async_upload_uses_texrender
#define obs_source_async_upload_plain oracle_obs_source_async_upload_plain

bool oracle_update_async_textures(struct obs_source *source, const struct obs_source_frame *frame,
				  gs_texture_t *tex[MAX_AV_PLANES], gs_texrender_t *texrender);
bool oracle_update_async_texture(struct obs_source *source, const struct obs_source_frame *frame, gs_texture_t *tex,
				 gs_texrender_t *texrender);
void oracle_obs_source_conversion_plan_fill(int format, bool full_range, int trc, uint32_t width, uint32_t height,
					    struct obs_source_conversion_plan *plan);
struct obs_source_async_upload_size oracle_obs_source_async_upload_size_uniforms(uint32_t cx, uint32_t cy);
float oracle_obs_source_async_upload_hlg_peak(float hdr_nominal_peak_level);
float oracle_obs_source_async_upload_maximum_nits(uint8_t trc, float hlg_peak_level);
float oracle_obs_source_async_upload_over_sdr_white(float maximum_nits, float sdr_white_level);
float oracle_obs_source_async_upload_hdr_lw(uint16_t max_luminance);
bool oracle_obs_source_async_upload_sets_range(bool full_range);
bool oracle_obs_source_async_upload_linear_alpha(uint8_t flags);
bool oracle_obs_source_async_upload_uses_texrender(bool gpu_conversion, bool has_texrender);
bool oracle_obs_source_async_upload_plain(int convert_type);

/* The original as the release builds compile it (NDEBUG): its two asserts
 * (a convert type none frame reaching the texrender upload, a full-range
 * RGB frame asking for a technique) are compiled out, as the Rust leaves
 * them. */
#ifndef NDEBUG
#define AT_RESTORE_ASSERT
#define NDEBUG
#include <assert.h>
#endif

#include "source-async-textures.inc"

#ifdef AT_RESTORE_ASSERT
#undef NDEBUG
#include <assert.h>
#undef AT_RESTORE_ASSERT
#endif

#undef obs_source_async_upload_plain
#undef obs_source_async_upload_uses_texrender
#undef obs_source_async_upload_linear_alpha
#undef obs_source_async_upload_sets_range
#undef obs_source_async_upload_hdr_lw
#undef obs_source_async_upload_over_sdr_white
#undef obs_source_async_upload_maximum_nits
#undef obs_source_async_upload_hlg_peak
#undef obs_source_async_upload_size_uniforms
#undef obs_source_conversion_plan_fill
#undef update_async_texture
#undef update_async_textures

#include "source-async-textures-fields.inc"

#undef gs_texrender_end
#undef gs_technique_end
#undef gs_technique_end_pass
#undef gs_draw
#undef gs_effect_set_val
#undef gs_effect_set_vec4
#undef obs_get_video_hdr_nominal_peak_level
#undef obs_get_video_sdr_white_level
#undef gs_effect_set_float
#undef gs_effect_set_texture
#undef gs_effect_get_param_by_name
#undef gs_technique_begin_pass
#undef gs_technique_begin
#undef gs_enable_blending
#undef gs_enable_framebuffer_srgb
#undef gs_framebuffer_srgb_enabled
#undef gs_texrender_begin
#undef gs_effect_get_technique
#undef gs_texrender_reset
#undef gs_texture_set_image
#undef obs
#pragma pop_macro("GS_DEBUG_MARKER_END")
#pragma pop_macro("GS_DEBUG_MARKER_BEGIN")

/* ------------------------------------------------------------------------ */
/* the fixtures */

/* Side `side`'s source and frame, set to `spec` (which also becomes the
 * stand-ins' script). */
struct obs_source *oracle_atex_new(const struct oracle_atex_spec *spec, int side);
struct obs_source *oracle_atex_new(const struct oracle_atex_spec *spec, int side)
{
	struct at_side *s = &at_sides[side ? 1 : 0];
	struct obs_source *source = bzalloc(sizeof(struct obs_source));
	struct obs_source_frame *frame = bzalloc(sizeof(struct obs_source_frame));

	at_spec = *spec;
	s->source = source;
	s->frame = frame;
	for (size_t c = 0; c < MAX_AV_PLANES; c++) {
		source->async_textures[c] = at_tex_ptr(s, spec->tex[c]);
		frame->data[c] = &s->planes[c];
		frame->linesize[c] = spec->linesize[c];
	}
	source->async_width = spec->width;
	source->async_height = spec->height;
	source->async_gpu_conversion = spec->gpu_conversion;
	frame->width = spec->width;
	frame->height = spec->height;
	frame->format = (enum video_format)spec->format;
	frame->full_range = spec->full_range;
	frame->trc = spec->trc;
	frame->flags = spec->flags;
	frame->flip = spec->flip;
	frame->max_luminance = spec->max_luminance;
	memcpy(frame->color_matrix, spec->matrix, sizeof(frame->color_matrix));
	memcpy(frame->color_range_min, spec->range_min, sizeof(frame->color_range_min));
	memcpy(frame->color_range_max, spec->range_max, sizeof(frame->color_range_max));
	return source;
}

void oracle_atex_free(int side);
void oracle_atex_free(int side)
{
	struct at_side *s = &at_sides[side ? 1 : 0];
	if (at_watched == s)
		at_watched = NULL;
	bfree(s->source);
	bfree(s->frame);
	s->source = NULL;
	s->frame = NULL;
	if (!at_sides[0].source && !at_sides[1].source) {
		bfree(at_core);
		at_core = NULL;
	}
}

/* Watch side `side` on this thread, clear the log and set the graphics
 * state and the stand-in core to the spec's. */
void oracle_atex_watch(int side);
void oracle_atex_watch(int side)
{
	at_watched = &at_sides[side ? 1 : 0];
	if (!at_core)
		at_core = bzalloc(sizeof(struct obs_core));
	at_core->video.conversion_effect = (at_spec.missing & 1) ? NULL : (gs_effect_t *)&at_watched->effect;
	at_core->video.hdr_nominal_peak_level = at_spec.peak;
	at_fb_srgb = at_spec.fb_srgb;
	at_state = 0;
	memset(&at_log, 0, sizeof(at_log));
}

void oracle_atex_log(struct oracle_atex_log *out);
void oracle_atex_log(struct oracle_atex_log *out)
{
	*out = at_log;
}

/* Side `side`'s frame, its source's texture array and its texrender of the
 * spec's token (NULL for -1). */
const struct obs_source_frame *oracle_atex_frame(int side);
const struct obs_source_frame *oracle_atex_frame(int side)
{
	return at_sides[side ? 1 : 0].frame;
}

gs_texture_t **oracle_atex_textures(int side);
gs_texture_t **oracle_atex_textures(int side)
{
	return at_sides[side ? 1 : 0].source->async_textures;
}

gs_texrender_t *oracle_atex_texrender(int side);
gs_texrender_t *oracle_atex_texrender(int side)
{
	return at_texrender_ptr(&at_sides[side ? 1 : 0], at_spec.texrender);
}

/* What a side's source and frame hold and the graphics state it left. */
struct oracle_atex_result {
	int32_t tex[MAX_AV_PLANES];
	uint32_t width;
	uint32_t height;
	int32_t format;
	int32_t state;
	float peak;
	uint16_t max_luminance;
	uint8_t trc;
	uint8_t flags;
	bool async_flip;
	bool linear_alpha;
	bool gpu_conversion;
	bool fb_srgb;
	bool frame_flip;
	bool full_range;
};

void oracle_atex_result(int side, struct oracle_atex_result *out);
void oracle_atex_result(int side, struct oracle_atex_result *out)
{
	struct at_side *s = &at_sides[side ? 1 : 0];
	const struct obs_source *source = s->source;
	const struct obs_source_frame *frame = s->frame;
	struct at_side *watched = at_watched;

	memset(out, 0, sizeof(*out));
	at_watched = s;
	for (size_t c = 0; c < MAX_AV_PLANES; c++)
		out->tex[c] = at_tex_token(source->async_textures[c]);
	at_watched = watched;
	out->width = source->async_width;
	out->height = source->async_height;
	out->format = (int32_t)frame->format;
	out->state = at_state;
	out->peak = at_core ? at_core->video.hdr_nominal_peak_level : 0.0f;
	out->max_luminance = frame->max_luminance;
	out->trc = frame->trc;
	out->flags = frame->flags;
	out->async_flip = source->async_flip;
	out->linear_alpha = source->async_linear_alpha;
	out->gpu_conversion = source->async_gpu_conversion;
	out->fb_srgb = at_fb_srgb;
	out->frame_flip = frame->flip;
	out->full_range = frame->full_range;
}

/* Whether the two sides' sources and frames are byte for byte the same
 * outside their own tables: the texture and plane pointers are taken from
 * side 0 (the parity test compares them by token). */
bool oracle_atex_same(void);
bool oracle_atex_same(void)
{
	struct obs_source *x = bmemdup(at_sides[0].source, sizeof(struct obs_source));
	struct obs_source *y = bmemdup(at_sides[1].source, sizeof(struct obs_source));
	struct obs_source_frame *fx = bmemdup(at_sides[0].frame, sizeof(struct obs_source_frame));
	struct obs_source_frame *fy = bmemdup(at_sides[1].frame, sizeof(struct obs_source_frame));
	for (size_t c = 0; c < MAX_AV_PLANES; c++) {
		y->async_textures[c] = x->async_textures[c];
		fy->data[c] = fx->data[c];
	}
	bool same = memcmp(x, y, sizeof(*x)) == 0 && memcmp(fx, fy, sizeof(*fx)) == 0;
	bfree(x);
	bfree(y);
	bfree(fx);
	bfree(fy);
	return same;
}

size_t oracle_atex_events(void);
size_t oracle_atex_events(void)
{
	return AT_EVENTS;
}

/* The original, as the C reference runs it, on side 0: the array or the
 * single-texture wrapper, as the spec says. */
bool oracle_atex_run(void);
bool oracle_atex_run(void)
{
	struct at_side *s = &at_sides[0];
	gs_texrender_t *texrender = at_texrender_ptr(s, at_spec.texrender);
	if (at_spec.single)
		return oracle_update_async_texture(s->source, s->frame, s->source->async_textures[0], texrender);
	return oracle_update_async_textures(s->source, s->frame, s->source->async_textures, texrender);
}
