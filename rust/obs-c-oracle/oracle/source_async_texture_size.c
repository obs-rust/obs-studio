/* Tier 3: the unchanged extracted set_async_texture_size()
 * (libobs/obs-source-async-texture-size.c.h, with init_gpu_conversion()
 * and get_convert_type()), renamed oracle_set_async_texture_size, against
 * the Rust export, over the real source and frame layouts. The upload
 * decisions and the conversion plan it asks are the oracle's original C
 * (source_async_upload.c, source_conversion_plan.c).
 *
 * The production adapters the Rust export calls
 * (libobs/obs-source-async-texture-size-fields.c.h) are compiled here under
 * their real names, the one definition of each in the test binaries. Both
 * they and the original go through the same stand-ins: the graphics
 * context's enter and leave, the texture and texrender destroys and creates
 * and the deinterlace texture size log one event each, with whether the
 * context is entered at that moment. obs is a per-thread stand-in core
 * holding the graphics. With the clobber bits set the stand-ins also
 * rewrite the source's fields and the frame as they go, so a value read in
 * another place than the C's shows. The log is per thread.
 *
 * Each side of a case (0 the C, 1 the Rust) has its own source, frame,
 * graphics, textures and texrenders, so the two can be compared by token
 * and byte for byte afterwards. */
#define _NO_CRT_STDIO_INLINE
#include <stddef.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"

/* old textures 0-7, old previous textures 8-15, created ones from 16 */
#define ATS_TEXTURES 48
#define ATS_CREATED 16
/* old texrender 0, old previous 1, created ones from 2 */
#define ATS_TEXRENDERS 6
#define ATS_TEXRENDER_CREATED 2
#define ATS_EVENTS 96
/* the token of a pointer that is none of the side's */
#define ATS_FOREIGN 99

enum ats_kind {
	ATS_ENTER = 1,
	ATS_LEAVE,
	ATS_TEX_DESTROY,
	ATS_TR_DESTROY,
	ATS_TR_CREATE,
	ATS_TEX_CREATE,
	ATS_DEINTERLACE,
};

struct oracle_ats_event {
	uint32_t kind;
	/* bit 0: in the graphics context */
	int32_t state;
	int64_t a;
	int64_t b;
	int64_t c;
	int64_t d;
};

struct oracle_ats_log {
	uint32_t events;
	struct oracle_ats_event event[ATS_EVENTS];
};

/* A case: the source's fields and the frame. A token of -1 is NULL.
 * Mirrored by the parity test. */
struct oracle_ats_spec {
	uint32_t frame_width;
	uint32_t frame_height;
	int32_t frame_format;
	/* the format clobber bit 0 switches the frame to */
	int32_t format2;
	uint32_t width;
	uint32_t height;
	int32_t format;
	int32_t tex[MAX_AV_PLANES];
	int32_t prev[MAX_AV_PLANES];
	int32_t texrender;
	int32_t prev_texrender;
	uint32_t convert_width[MAX_AV_PLANES];
	uint32_t convert_height[MAX_AV_PLANES];
	int32_t texture_formats[MAX_AV_PLANES];
	int32_t channel_count;
	int32_t deinterlace_mode;
	/* bit n: the n-th texture create gives NULL */
	uint32_t fail_tex;
	/* bit 0: each gs_enter_context() switches the frame's format between
	 * frame_format and format2; bit 1: each gs_texture_destroy() grows the
	 * frame by 3 x 5; bit 2: each gs_texrender_destroy() moves the frame's
	 * trc on by one and flips its full_range; bit 3: gs_texrender_create()
	 * adds 7 to every converted width and height, moves every texture
	 * format on by one and lowers the channel count by one (not below 0);
	 * bit 4: each gs_texture_create() toggles the deinterlace mode between
	 * the spec's and OBS_DEINTERLACE_MODE_DISABLE and moves the next
	 * channel's converted width on by 11; bit 5: gs_leave_context() swaps
	 * the first texture with the second; bit 6: the deinterlace texture
	 * size sets the first texture NULL */
	uint32_t clobber;
	uint8_t frame_trc;
	uint8_t trc;
	bool frame_full_range;
	bool full_range;
	bool gpu_conversion;
	bool fail_texrender;
};

struct ats_object {
	uint32_t id;
};

struct ats_side {
	struct obs_source *source;
	struct obs_source_frame *frame;
	struct ats_object graphics;
	struct ats_object textures[ATS_TEXTURES];
	struct ats_object texrenders[ATS_TEXRENDERS];
	uint32_t creates;
	uint32_t texrender_creates;
};

static THREAD_LOCAL struct ats_side ats_sides[2];
static THREAD_LOCAL struct oracle_ats_spec ats_spec;
static THREAD_LOCAL struct oracle_ats_log ats_log;
static THREAD_LOCAL struct ats_side *ats_watched;
static THREAD_LOCAL struct obs_core *ats_core;
static THREAD_LOCAL int32_t ats_state;

static void ats_record(uint32_t kind, int64_t a, int64_t b, int64_t c, int64_t d)
{
	if (ats_log.events >= ATS_EVENTS)
		return;
	struct oracle_ats_event *e = &ats_log.event[ats_log.events++];
	e->kind = kind;
	e->state = ats_state;
	e->a = a;
	e->b = b;
	e->c = c;
	e->d = d;
}

/* The index of `p` in a table of the watched side, -1 for NULL. */
static int32_t ats_token(const void *p, const void *table, size_t size, size_t n)
{
	if (!p)
		return -1;
	if (!ats_watched)
		return ATS_FOREIGN;
	const uint8_t *b = table;
	const uint8_t *q = p;
	if (q >= b && q < b + size * n && (size_t)(q - b) % size == 0)
		return (int32_t)((size_t)(q - b) / size);
	return ATS_FOREIGN;
}

static int32_t ats_side_tex_token(struct ats_side *s, const void *p)
{
	if (!p)
		return -1;
	const uint8_t *b = (const uint8_t *)s->textures;
	const uint8_t *q = p;
	const size_t size = sizeof(struct ats_object);
	if (q >= b && q < b + size * ATS_TEXTURES && (size_t)(q - b) % size == 0)
		return (int32_t)((size_t)(q - b) / size);
	return ATS_FOREIGN;
}

static int32_t ats_side_texrender_token(struct ats_side *s, const void *p)
{
	if (!p)
		return -1;
	const uint8_t *b = (const uint8_t *)s->texrenders;
	const uint8_t *q = p;
	const size_t size = sizeof(struct ats_object);
	if (q >= b && q < b + size * ATS_TEXRENDERS && (size_t)(q - b) % size == 0)
		return (int32_t)((size_t)(q - b) / size);
	return ATS_FOREIGN;
}

static int32_t ats_tex_token(const void *p)
{
	return ats_watched ? ats_side_tex_token(ats_watched, p) : (p ? ATS_FOREIGN : -1);
}

static int32_t ats_texrender_token(const void *p)
{
	return ats_watched ? ats_side_texrender_token(ats_watched, p) : (p ? ATS_FOREIGN : -1);
}

static int32_t ats_graphics_token(const void *p)
{
	return ats_token(p, ats_watched ? &ats_watched->graphics : NULL, sizeof(struct ats_object), 1);
}

static gs_texture_t *ats_tex_ptr(struct ats_side *s, int32_t token)
{
	if (token < 0 || token >= ATS_TEXTURES)
		return NULL;
	return (gs_texture_t *)&s->textures[token];
}

static gs_texrender_t *ats_texrender_ptr(struct ats_side *s, int32_t token)
{
	if (token < 0 || token >= ATS_TEXRENDERS)
		return NULL;
	return (gs_texrender_t *)&s->texrenders[token];
}

static void ats_enter(graphics_t *graphics)
{
	ats_record(ATS_ENTER, ats_graphics_token(graphics), 0, 0, 0);
	ats_state |= 1;
	if ((ats_spec.clobber & 1) && ats_watched) {
		struct obs_source_frame *frame = ats_watched->frame;
		frame->format = (enum video_format)(
			(int32_t)frame->format == ats_spec.frame_format ? ats_spec.format2 : ats_spec.frame_format);
	}
}

static void ats_leave(void)
{
	ats_state &= ~1;
	ats_record(ATS_LEAVE, 0, 0, 0, 0);
	if ((ats_spec.clobber & 32) && ats_watched) {
		obs_source_t *source = ats_watched->source;
		gs_texture_t *first = source->async_textures[0];
		source->async_textures[0] = source->async_textures[1];
		source->async_textures[1] = first;
	}
}

static void ats_tex_destroy(gs_texture_t *tex)
{
	ats_record(ATS_TEX_DESTROY, ats_tex_token(tex), 0, 0, 0);
	if ((ats_spec.clobber & 2) && ats_watched) {
		ats_watched->frame->width += 3;
		ats_watched->frame->height += 5;
	}
}

static void ats_tr_destroy(gs_texrender_t *texrender)
{
	ats_record(ATS_TR_DESTROY, ats_texrender_token(texrender), 0, 0, 0);
	if ((ats_spec.clobber & 4) && ats_watched) {
		struct obs_source_frame *frame = ats_watched->frame;
		frame->trc = (uint8_t)((frame->trc + 1) % 4);
		frame->full_range = !frame->full_range;
	}
}

static gs_texrender_t *ats_tr_create(enum gs_color_format format, enum gs_zstencil_format zsformat)
{
	ats_record(ATS_TR_CREATE, (int64_t)format, (int64_t)zsformat, 0, 0);
	if ((ats_spec.clobber & 8) && ats_watched) {
		obs_source_t *source = ats_watched->source;
		for (size_t c = 0; c < MAX_AV_PLANES; c++) {
			source->async_convert_width[c] += 7;
			source->async_convert_height[c] += 7;
			source->async_texture_formats[c] =
				(enum gs_color_format)((int)source->async_texture_formats[c] + 1);
		}
		if (source->async_channel_count > 0)
			source->async_channel_count--;
	}
	if (!ats_watched || ats_spec.fail_texrender)
		return NULL;
	uint32_t k = ats_watched->texrender_creates++;
	return ats_texrender_ptr(ats_watched, (int32_t)(ATS_TEXRENDER_CREATED + k));
}

static gs_texture_t *ats_tex_create(uint32_t width, uint32_t height, enum gs_color_format format, uint32_t levels,
				    const uint8_t **data, uint32_t flags)
{
	ats_record(ATS_TEX_CREATE, ((int64_t)width << 32) | (int64_t)height, (int64_t)format, (int64_t)levels,
		   ((int64_t)flags << 1) | (data != NULL));
	if (!ats_watched)
		return NULL;
	uint32_t k = ats_watched->creates++;
	if ((ats_spec.clobber & 16)) {
		obs_source_t *source = ats_watched->source;
		source->deinterlace_mode = source->deinterlace_mode == OBS_DEINTERLACE_MODE_DISABLE
						   ? (enum obs_deinterlace_mode)ats_spec.deinterlace_mode
						   : OBS_DEINTERLACE_MODE_DISABLE;
		if (k + 1 < MAX_AV_PLANES)
			source->async_convert_width[k + 1] += 11;
	}
	if (k < 32 && (ats_spec.fail_tex & (1u << k)))
		return NULL;
	if (ATS_CREATED + k >= ATS_TEXTURES)
		return NULL;
	return ats_tex_ptr(ats_watched, (int32_t)(ATS_CREATED + k));
}

static void ats_deinterlace(obs_source_t *source)
{
	ats_record(ATS_DEINTERLACE, ats_watched && source == ats_watched->source ? 0 : ATS_FOREIGN, 0, 0, 0);
	if ((ats_spec.clobber & 64) && ats_watched)
		ats_watched->source->async_textures[0] = NULL;
}

#define obs ats_core
#define gs_enter_context ats_enter
#define gs_leave_context ats_leave
#define gs_texture_destroy ats_tex_destroy
#define gs_texrender_destroy ats_tr_destroy
#define gs_texrender_create ats_tr_create
#define gs_texture_create ats_tex_create
#define set_deinterlace_texture_size ats_deinterlace

#define set_async_texture_size oracle_set_async_texture_size
#define obs_source_conversion_plan_fill oracle_obs_source_conversion_plan_fill
#define obs_source_async_upload_texture_changed oracle_obs_source_async_upload_texture_changed
#define obs_source_async_upload_tries_gpu oracle_obs_source_async_upload_tries_gpu

bool oracle_set_async_texture_size(struct obs_source *source, const struct obs_source_frame *frame);
void oracle_obs_source_conversion_plan_fill(int format, bool full_range, int trc, uint32_t width, uint32_t height,
					    struct obs_source_conversion_plan *plan);
bool oracle_obs_source_async_upload_texture_changed(struct obs_source_async_upload_format cur,
						    struct obs_source_async_upload_format frame);
bool oracle_obs_source_async_upload_tries_gpu(int convert_type);

/* The original as the release builds compile it (NDEBUG): its assert (a
 * convert type none frame reaching init_gpu_conversion()) is compiled out,
 * as the Rust leaves it. */
#ifndef NDEBUG
#define ATS_RESTORE_ASSERT
#define NDEBUG
#include <assert.h>
#endif

#include "source-async-texture-size.inc"

#ifdef ATS_RESTORE_ASSERT
#undef NDEBUG
#include <assert.h>
#undef ATS_RESTORE_ASSERT
#endif

#undef obs_source_async_upload_tries_gpu
#undef obs_source_async_upload_texture_changed
#undef obs_source_conversion_plan_fill
#undef set_async_texture_size

#include "source-async-texture-size-fields.inc"

#undef set_deinterlace_texture_size
#undef gs_texture_create
#undef gs_texrender_create
#undef gs_texrender_destroy
#undef gs_texture_destroy
#undef gs_leave_context
#undef gs_enter_context
#undef obs

/* ------------------------------------------------------------------------ */
/* the fixtures */

/* Side `side`'s source and frame, set to `spec` (which also becomes the
 * stand-ins' script). */
struct obs_source *oracle_ats_new(const struct oracle_ats_spec *spec, int side);
struct obs_source *oracle_ats_new(const struct oracle_ats_spec *spec, int side)
{
	struct ats_side *s = &ats_sides[side ? 1 : 0];
	struct obs_source *source = bzalloc(sizeof(struct obs_source));
	struct obs_source_frame *frame = bzalloc(sizeof(struct obs_source_frame));

	ats_spec = *spec;
	s->source = source;
	s->frame = frame;
	s->creates = 0;
	s->texrender_creates = 0;
	for (size_t c = 0; c < MAX_AV_PLANES; c++) {
		source->async_textures[c] = ats_tex_ptr(s, spec->tex[c]);
		source->async_prev_textures[c] = ats_tex_ptr(s, spec->prev[c]);
		source->async_convert_width[c] = spec->convert_width[c];
		source->async_convert_height[c] = spec->convert_height[c];
		source->async_texture_formats[c] = (enum gs_color_format)spec->texture_formats[c];
	}
	source->async_texrender = ats_texrender_ptr(s, spec->texrender);
	source->async_prev_texrender = ats_texrender_ptr(s, spec->prev_texrender);
	source->async_width = spec->width;
	source->async_height = spec->height;
	source->async_format = (enum video_format)spec->format;
	source->async_full_range = spec->full_range;
	source->async_trc = spec->trc;
	source->async_channel_count = spec->channel_count;
	source->async_gpu_conversion = spec->gpu_conversion;
	source->deinterlace_mode = (enum obs_deinterlace_mode)spec->deinterlace_mode;
	frame->width = spec->frame_width;
	frame->height = spec->frame_height;
	frame->format = (enum video_format)spec->frame_format;
	frame->full_range = spec->frame_full_range;
	frame->trc = spec->frame_trc;
	return source;
}

void oracle_ats_free(int side);
void oracle_ats_free(int side)
{
	struct ats_side *s = &ats_sides[side ? 1 : 0];
	if (ats_watched == s)
		ats_watched = NULL;
	bfree(s->source);
	bfree(s->frame);
	s->source = NULL;
	s->frame = NULL;
	if (!ats_sides[0].source && !ats_sides[1].source) {
		bfree(ats_core);
		ats_core = NULL;
	}
}

/* Watch side `side` on this thread, clear the log and point the stand-in
 * core's graphics at the side's. */
void oracle_ats_watch(int side);
void oracle_ats_watch(int side)
{
	ats_watched = &ats_sides[side ? 1 : 0];
	if (!ats_core)
		ats_core = bzalloc(sizeof(struct obs_core));
	ats_core->video.graphics = (graphics_t *)&ats_watched->graphics;
	ats_state = 0;
	memset(&ats_log, 0, sizeof(ats_log));
}

void oracle_ats_log(struct oracle_ats_log *out);
void oracle_ats_log(struct oracle_ats_log *out)
{
	*out = ats_log;
}

const struct obs_source_frame *oracle_ats_frame(int side);
const struct obs_source_frame *oracle_ats_frame(int side)
{
	return ats_sides[side ? 1 : 0].frame;
}

/* What a side's source and frame hold. */
struct oracle_ats_result {
	int32_t tex[MAX_AV_PLANES];
	int32_t prev[MAX_AV_PLANES];
	int32_t texrender;
	int32_t prev_texrender;
	uint32_t convert_width[MAX_AV_PLANES];
	uint32_t convert_height[MAX_AV_PLANES];
	int32_t texture_formats[MAX_AV_PLANES];
	int32_t channel_count;
	uint32_t width;
	uint32_t height;
	int32_t format;
	int32_t deinterlace_mode;
	int32_t state;
	uint32_t frame_width;
	uint32_t frame_height;
	int32_t frame_format;
	uint8_t trc;
	uint8_t frame_trc;
	bool full_range;
	bool frame_full_range;
	bool gpu_conversion;
};

void oracle_ats_result(int side, struct oracle_ats_result *out);
void oracle_ats_result(int side, struct oracle_ats_result *out)
{
	struct ats_side *s = &ats_sides[side ? 1 : 0];
	const struct obs_source *source = s->source;
	const struct obs_source_frame *frame = s->frame;

	memset(out, 0, sizeof(*out));
	for (size_t c = 0; c < MAX_AV_PLANES; c++) {
		out->tex[c] = ats_side_tex_token(s, source->async_textures[c]);
		out->prev[c] = ats_side_tex_token(s, source->async_prev_textures[c]);
		out->convert_width[c] = source->async_convert_width[c];
		out->convert_height[c] = source->async_convert_height[c];
		out->texture_formats[c] = (int32_t)source->async_texture_formats[c];
	}
	out->texrender = ats_side_texrender_token(s, source->async_texrender);
	out->prev_texrender = ats_side_texrender_token(s, source->async_prev_texrender);
	out->channel_count = source->async_channel_count;
	out->width = source->async_width;
	out->height = source->async_height;
	out->format = (int32_t)source->async_format;
	out->deinterlace_mode = (int32_t)source->deinterlace_mode;
	out->state = ats_state;
	out->frame_width = frame->width;
	out->frame_height = frame->height;
	out->frame_format = (int32_t)frame->format;
	out->trc = source->async_trc;
	out->frame_trc = frame->trc;
	out->full_range = source->async_full_range;
	out->frame_full_range = frame->full_range;
	out->gpu_conversion = source->async_gpu_conversion;
}

/* Whether the two sides' sources and frames are byte for byte the same
 * outside their own tables: the texture and texrender pointers are taken
 * from side 0 (the parity test compares them by token). */
bool oracle_ats_same(void);
bool oracle_ats_same(void)
{
	struct obs_source *x = bmemdup(ats_sides[0].source, sizeof(struct obs_source));
	struct obs_source *y = bmemdup(ats_sides[1].source, sizeof(struct obs_source));
	struct obs_source_frame *fx = bmemdup(ats_sides[0].frame, sizeof(struct obs_source_frame));
	struct obs_source_frame *fy = bmemdup(ats_sides[1].frame, sizeof(struct obs_source_frame));
	for (size_t c = 0; c < MAX_AV_PLANES; c++) {
		y->async_textures[c] = x->async_textures[c];
		y->async_prev_textures[c] = x->async_prev_textures[c];
	}
	y->async_texrender = x->async_texrender;
	y->async_prev_texrender = x->async_prev_texrender;
	bool same = memcmp(x, y, sizeof(*x)) == 0 && memcmp(fx, fy, sizeof(*fx)) == 0;
	bfree(x);
	bfree(y);
	bfree(fx);
	bfree(fy);
	return same;
}

size_t oracle_ats_events(void);
size_t oracle_ats_events(void)
{
	return ATS_EVENTS;
}

/* The original, as the C reference runs it, on side 0. */
bool oracle_ats_run(void);
bool oracle_ats_run(void)
{
	struct ats_side *s = &ats_sides[0];
	return oracle_set_async_texture_size(s->source, s->frame);
}
