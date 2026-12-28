/* Tier 3: the unchanged extracted obs_source_update_async_video()
 * (libobs/obs-source-async-update.c.h: with check_to_swap_bgrx_bgra() and
 * recreate_async_texture()), renamed oracle_obs_source_update_async_video,
 * against the Rust export, over the real source and frame layout. The swap
 * and re-anchor decisions it asks are the oracle's original C
 * (source_async_upload.c).
 *
 * The production adapters the Rust export calls
 * (libobs/obs-source-async-update-fields.c.h) are compiled here under their
 * real names, the one definition of each in the test binaries. Both they
 * and the original go through the same stand-ins: audio_buf_mutex's lock
 * and unlock, the canvas frame time, obs_source_get_frame(),
 * obs_source_release_frame(), update_async_textures() and the texture
 * calls (gs_texture_get_color_format(), _get_width(), _get_height(),
 * _destroy(), _create()) log one event each, with this thread's hold of
 * the watched source's audio_buf_mutex at that moment. With the clobber
 * bits set they also rewrite fields as they go, so a field read or written
 * in another place than the C's shows. The log is per thread.
 *
 * Each side of a case (0 the C, 1 the Rust) has its own source, frames and
 * textures, so the two can be compared byte for byte afterwards. */
#define _NO_CRT_STDIO_INLINE
#include <stddef.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"
#include "source_async_frames.h"
#include "source_audio_buffers.h"

#define AU_FRAMES 4
#define AU_TEXTURES 8
#define AU_EVENTS 64

enum au_kind {
	AU_LOCK = 1,
	AU_UNLOCK,
	AU_OTHER_MUTEX,
	AU_FRAME_TIME,
	AU_GET_FRAME,
	AU_RELEASE_FRAME,
	AU_TEX_FORMAT,
	AU_TEX_WIDTH,
	AU_TEX_HEIGHT,
	AU_TEX_DESTROY,
	AU_TEX_CREATE,
	AU_UPLOAD,
	AU_FIT,
	AU_ASYNC_LOCK,
	AU_ASYNC_UNLOCK,
};

struct oracle_au_event {
	uint32_t kind;
	int32_t depth;
	int64_t a;
	int64_t b;
	int64_t c;
};

struct oracle_au_log {
	uint32_t events;
	struct oracle_au_event event[AU_EVENTS];
};

/* A case: the source's fields, its frames (token k is frame k) and
 * textures (token k is texture k; the first `textures` exist), and the
 * stand-ins' script. A token of -1 is NULL. Mirrored by the parity test. */
struct oracle_au_spec {
	uint64_t frame_time;
	uint64_t timing_adjust;
	uint64_t last_rendered_ts;
	uint64_t ts[AU_FRAMES];
	int32_t refs[AU_FRAMES];
	int32_t format[AU_FRAMES];
	int32_t tex_format[AU_TEXTURES];
	uint32_t tex_cx[AU_TEXTURES];
	uint32_t tex_cy[AU_TEXTURES];
	int32_t cur;
	int32_t tex;
	/* bit 0: obs_source_get_frame() flips async_decoupled,
	 * async_unbuffered and async_update_texture; bit 1:
	 * update_async_textures() moves the frame's timestamp on by 7 and sets
	 * async_rendered false; bit 2: gs_texture_get_width() points
	 * async_textures[0] at texture clob_tex; bit 3: locking
	 * audio_buf_mutex flips async_update_texture and moves the frame's
	 * timestamp on by 3; bit 4: unlocking async_mutex sets
	 * async_update_texture */
	uint32_t clobber;
	int32_t clob_tex;
	bool rendered;
	bool decoupled;
	bool unbuffered;
	bool update_texture;
	bool stale;
	bool timing_set;
	bool upload_result;
	/* what set_async_texture_size() returns */
	bool fit_result;
};

struct au_texture {
	int32_t format;
	uint32_t cx;
	uint32_t cy;
	bool alive;
};

struct au_side {
	struct obs_source *source;
	struct obs_source_frame frames[AU_FRAMES];
	struct au_texture textures[AU_TEXTURES];
	uint32_t created;
};

static THREAD_LOCAL struct au_side au_sides[2];
static THREAD_LOCAL struct oracle_au_spec au_spec;
static THREAD_LOCAL struct oracle_au_log au_log;
static THREAD_LOCAL struct au_side *au_watched;
static THREAD_LOCAL int32_t au_depth;
static THREAD_LOCAL int32_t au_async_depth;

static void au_record(uint32_t kind, int64_t a, int64_t b, int64_t c)
{
	if (au_log.events >= AU_EVENTS)
		return;
	struct oracle_au_event *e = &au_log.event[au_log.events++];
	e->kind = kind;
	e->depth = au_depth;
	e->a = a;
	e->b = b;
	e->c = c;
}

static int32_t au_frame_token(const struct obs_source_frame *frame)
{
	if (!frame)
		return -1;
	for (int s = 0; s < 2; s++) {
		const struct obs_source_frame *base = au_sides[s].frames;
		if (frame >= base && frame < base + AU_FRAMES)
			return (int32_t)(frame - base);
	}
	return AU_FRAMES;
}

/* A texture is the address of its slot in the side's table. */
static int32_t au_tex_token(const gs_texture_t *tex)
{
	if (!tex)
		return -1;
	for (int s = 0; s < 2; s++) {
		const struct au_texture *base = au_sides[s].textures;
		const struct au_texture *t = (const struct au_texture *)tex;
		if (t >= base && t < base + AU_TEXTURES)
			return (int32_t)(t - base);
	}
	return AU_TEXTURES;
}

static struct au_texture *au_tex(const gs_texture_t *tex)
{
	const int32_t token = au_tex_token(tex);
	if (!au_watched || token < 0 || token >= AU_TEXTURES)
		return NULL;
	return &au_watched->textures[token];
}

static gs_texture_t *au_tex_ptr(int32_t token)
{
	if (!au_watched || token < 0 || token >= AU_TEXTURES)
		return NULL;
	return (gs_texture_t *)&au_watched->textures[token];
}

static bool au_mine(pthread_mutex_t *mutex)
{
	return au_watched && au_watched->source && mutex == &au_watched->source->audio_buf_mutex;
}

static bool au_async(pthread_mutex_t *mutex)
{
	return au_watched && au_watched->source && mutex == &au_watched->source->async_mutex;
}

static int au_mutex_lock(pthread_mutex_t *mutex)
{
	int ret = pthread_mutex_lock(mutex);
	const bool mine = au_mine(mutex);
	if (au_async(mutex)) {
		au_async_depth++;
		au_record(AU_ASYNC_LOCK, au_async_depth, au_watched->source->async_update_texture, 0);
		return ret;
	}
	if (mine)
		au_depth++;
	au_record(mine ? AU_LOCK : AU_OTHER_MUTEX, 0, 0, 0);
	if (mine && (au_spec.clobber & 8)) {
		obs_source_t *source = au_watched->source;
		source->async_update_texture = !source->async_update_texture;
		for (size_t i = 0; i < AU_FRAMES; i++)
			au_watched->frames[i].timestamp += 3;
	}
	return ret;
}

static int au_mutex_unlock(pthread_mutex_t *mutex)
{
	const bool mine = au_mine(mutex);
	if (au_async(mutex)) {
		au_async_depth--;
		au_record(AU_ASYNC_UNLOCK, au_async_depth, au_watched->source->async_update_texture, 0);
		int ret = pthread_mutex_unlock(mutex);
		/* bit 4: async_tick() on another thread brings the next frame
		 * as soon as the lock is free, with a flag of its own */
		if (au_spec.clobber & 16)
			au_watched->source->async_update_texture = true;
		return ret;
	}
	if (mine)
		au_depth--;
	au_record(mine ? AU_UNLOCK : AU_OTHER_MUTEX, 0, 0, 0);
	return pthread_mutex_unlock(mutex);
}

static uint64_t au_frame_time(void)
{
	au_record(AU_FRAME_TIME, 0, 0, 0);
	return au_spec.frame_time;
}

/* obs_source_get_frame() as libobs runs it: the current frame taken, with
 * one more reference. */
static struct obs_source_frame *au_get_frame(obs_source_t *source)
{
	struct obs_source_frame *frame = source->cur_async_frame;
	source->cur_async_frame = NULL;
	if (frame)
		os_atomic_inc_long(&frame->refs);
	au_record(AU_GET_FRAME, au_frame_token(frame), frame ? (int64_t)frame->refs : -1, au_async_depth);
	if (au_spec.clobber & 1) {
		source->async_decoupled = !source->async_decoupled;
		source->async_unbuffered = !source->async_unbuffered;
		source->async_update_texture = !source->async_update_texture;
	}
	return frame;
}

static void au_release_frame(obs_source_t *source, struct obs_source_frame *frame)
{
	UNUSED_PARAMETER(source);
	if (frame)
		os_atomic_dec_long(&frame->refs);
	au_record(AU_RELEASE_FRAME, au_frame_token(frame), frame ? (int64_t)frame->refs : -1, 0);
}

static enum gs_color_format au_tex_format(const gs_texture_t *tex)
{
	const struct au_texture *t = au_tex(tex);
	au_record(AU_TEX_FORMAT, au_tex_token(tex), 0, 0);
	return t && t->alive ? (enum gs_color_format)t->format : GS_UNKNOWN;
}

static uint32_t au_tex_width(const gs_texture_t *tex)
{
	const struct au_texture *t = au_tex(tex);
	au_record(AU_TEX_WIDTH, au_tex_token(tex), 0, 0);
	if ((au_spec.clobber & 4) && au_watched)
		au_watched->source->async_textures[0] = au_tex_ptr(au_spec.clob_tex);
	return t && t->alive ? t->cx : 0;
}

static uint32_t au_tex_height(const gs_texture_t *tex)
{
	const struct au_texture *t = au_tex(tex);
	au_record(AU_TEX_HEIGHT, au_tex_token(tex), 0, 0);
	return t && t->alive ? t->cy : 0;
}

static void au_tex_destroy(gs_texture_t *tex)
{
	struct au_texture *t = au_tex(tex);
	au_record(AU_TEX_DESTROY, au_tex_token(tex), 0, 0);
	if (t)
		t->alive = false;
}

static gs_texture_t *au_tex_create(uint32_t cx, uint32_t cy, enum gs_color_format format, uint32_t levels,
				   const uint8_t **data, uint32_t flags)
{
	au_record(AU_TEX_CREATE, (int64_t)cx, (int64_t)cy,
		  ((int64_t)format << 32) | ((int64_t)levels << 16) | ((data ? 1 : 0) << 8) | (int64_t)flags);
	if (!au_watched || au_watched->created >= AU_TEXTURES)
		return NULL;
	/* the new textures go from the end of the table */
	const int32_t token = AU_TEXTURES - 1 - (int32_t)au_watched->created++;
	struct au_texture *t = &au_watched->textures[token];
	t->format = (int32_t)format;
	t->cx = cx;
	t->cy = cy;
	t->alive = true;
	return (gs_texture_t *)t;
}

static bool au_upload(struct obs_source *source, const struct obs_source_frame *frame, gs_texture_t *tex[MAX_AV_PLANES],
		      gs_texrender_t *texrender)
{
	au_record(AU_UPLOAD, au_frame_token(frame), au_tex_token(tex[0]),
		  (tex == source->async_textures ? 1 : 0) | (texrender == source->async_texrender ? 2 : 0));
	if (au_spec.clobber & 2) {
		for (size_t i = 0; i < AU_FRAMES; i++)
			au_watched->frames[i].timestamp += 7;
		source->async_rendered = false;
	}
	return au_spec.upload_result;
}

/* set_async_texture_size() before the upload (#7435): the frame it fits
 * the textures to. */
static bool au_fit(struct obs_source *source, const struct obs_source_frame *frame)
{
	UNUSED_PARAMETER(source);
	au_record(AU_FIT, au_frame_token(frame), 0, 0);
	return au_spec.fit_result;
}

#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock au_mutex_lock
#define pthread_mutex_unlock au_mutex_unlock
#define obs_video_stats_frame_time(stats) au_frame_time()
#define obs_source_get_frame au_get_frame
#define obs_source_release_frame au_release_frame
#define gs_texture_get_color_format au_tex_format
#define gs_texture_get_width au_tex_width
#define gs_texture_get_height au_tex_height
#define gs_texture_destroy au_tex_destroy
#define gs_texture_create au_tex_create
#define update_async_textures au_upload
#define set_async_texture_size au_fit

#define obs_source_update_async_video oracle_obs_source_update_async_video
#define obs_source_async_upload_bgr_swap oracle_obs_source_async_upload_bgr_swap
#define obs_source_async_upload_reanchor_reads_unbuffered oracle_obs_source_async_upload_reanchor_reads_unbuffered
#define obs_source_async_upload_reanchor oracle_obs_source_async_upload_reanchor

int oracle_obs_source_async_upload_bgr_swap(int texture_format, int frame_format);
bool oracle_obs_source_async_upload_reanchor_reads_unbuffered(bool decoupled);
bool oracle_obs_source_async_upload_reanchor(bool decoupled, bool unbuffered);

#include "source-async-update.inc"

#undef obs_source_async_upload_reanchor
#undef obs_source_async_upload_reanchor_reads_unbuffered
#undef obs_source_async_upload_bgr_swap
#undef obs_source_update_async_video

#include "source-async-update-fields.inc"

#undef set_async_texture_size
#undef update_async_textures
#undef gs_texture_create
#undef gs_texture_destroy
#undef gs_texture_get_height
#undef gs_texture_get_width
#undef gs_texture_get_color_format
#undef obs_source_release_frame
#undef obs_source_get_frame
#undef obs_video_stats_frame_time
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

/* The same stand-ins behind the Rust export's owner of async_mutex. */
static const struct oracle_async_frames_hooks au_hooks = {
	.lock = au_mutex_lock,
	.unlock = au_mutex_unlock,
};

/* ------------------------------------------------------------------------ */
/* the fixtures */

/* Side `side`'s source, frames and textures, set to `spec` (which also
 * becomes the stand-ins' script). */
struct obs_source *oracle_au_new(const struct oracle_au_spec *spec, int side);
struct obs_source *oracle_au_new(const struct oracle_au_spec *spec, int side)
{
	struct au_side *s = &au_sides[side ? 1 : 0];
	struct obs_source *source = bzalloc(sizeof(struct obs_source));

	au_spec = *spec;
	memset(s->frames, 0, sizeof(s->frames));
	memset(s->textures, 0, sizeof(s->textures));
	s->created = 0;
	for (size_t i = 0; i < AU_FRAMES; i++) {
		s->frames[i].timestamp = spec->ts[i];
		s->frames[i].refs = spec->refs[i];
		s->frames[i].width = 4;
		s->frames[i].height = 4;
		s->frames[i].format = (enum video_format)spec->format[i];
	}
	for (size_t i = 0; i < AU_TEXTURES; i++) {
		s->textures[i].format = spec->tex_format[i];
		s->textures[i].cx = spec->tex_cx[i];
		s->textures[i].cy = spec->tex_cy[i];
		s->textures[i].alive = true;
	}
	s->source = source;
	pthread_mutex_init(&source->audio_buf_mutex, NULL);
	pthread_mutex_init_recursive(&source->async_mutex);
	struct au_side *watched = au_watched;
	au_watched = s;
	source->cur_async_frame = spec->cur >= 0 && spec->cur < AU_FRAMES ? &s->frames[spec->cur] : NULL;
	source->async_textures[0] = au_tex_ptr(spec->tex);
	/* a texrender the upload is handed as it is (never dereferenced) */
	source->async_texrender = (gs_texrender_t *)&s->textures[AU_TEXTURES - 1];
	au_watched = watched;
	source->async_rendered = spec->rendered;
	source->async_decoupled = spec->decoupled;
	source->async_unbuffered = spec->unbuffered;
	source->async_update_texture = spec->update_texture;
	source->async_textures_stale = spec->stale;
	source->timing_set = spec->timing_set;
	source->timing_adjust = spec->timing_adjust;
	source->async_last_rendered_ts = spec->last_rendered_ts;
	return source;
}

void oracle_au_free(int side);
void oracle_au_free(int side)
{
	struct au_side *s = &au_sides[side ? 1 : 0];
	if (!s->source)
		return;
	if (au_watched == s)
		au_watched = NULL;
	oracle_async_frames_set_hooks(NULL);
	oracle_audio_buffers_set_hooks(NULL);
	pthread_mutex_destroy(&s->source->audio_buf_mutex);
	pthread_mutex_destroy(&s->source->async_mutex);
	bfree(s->source);
	s->source = NULL;
}

static const struct oracle_audio_buffers_hooks au_audio_hooks = {
	.lock = au_mutex_lock,
	.unlock = au_mutex_unlock,
};

/* Watch side `side` on this thread and clear the log. */
void oracle_au_watch(int side);
void oracle_au_watch(int side)
{
	oracle_audio_buffers_set_hooks(&au_audio_hooks);
	au_watched = &au_sides[side ? 1 : 0];
	oracle_async_frames_set_hooks(&au_hooks);
	au_depth = 0;
	au_async_depth = 0;
	memset(&au_log, 0, sizeof(au_log));
}

void oracle_au_log(struct oracle_au_log *out);
void oracle_au_log(struct oracle_au_log *out)
{
	*out = au_log;
}

/* What a side's source holds, by token, its frames and its textures. */
struct oracle_au_result {
	uint64_t timing_adjust;
	uint64_t last_rendered_ts;
	uint64_t ts[AU_FRAMES];
	int32_t refs[AU_FRAMES];
	int32_t cur;
	int32_t tex;
	int32_t tex_format[AU_TEXTURES];
	uint32_t tex_cx[AU_TEXTURES];
	uint32_t tex_cy[AU_TEXTURES];
	bool tex_alive[AU_TEXTURES];
	bool rendered;
	bool decoupled;
	bool unbuffered;
	bool update_texture;
	bool stale;
	bool timing_set;
};

void oracle_au_result(int side, struct oracle_au_result *out);
void oracle_au_result(int side, struct oracle_au_result *out)
{
	const struct au_side *s = &au_sides[side ? 1 : 0];
	const struct obs_source *source = s->source;

	memset(out, 0, sizeof(*out));
	out->timing_adjust = source->timing_adjust;
	out->last_rendered_ts = source->async_last_rendered_ts;
	for (size_t i = 0; i < AU_FRAMES; i++) {
		out->ts[i] = s->frames[i].timestamp;
		out->refs[i] = (int32_t)s->frames[i].refs;
	}
	out->cur = au_frame_token(source->cur_async_frame);
	out->tex = au_tex_token(source->async_textures[0]);
	for (size_t i = 0; i < AU_TEXTURES; i++) {
		out->tex_format[i] = s->textures[i].format;
		out->tex_cx[i] = s->textures[i].cx;
		out->tex_cy[i] = s->textures[i].cy;
		out->tex_alive[i] = s->textures[i].alive;
	}
	out->rendered = source->async_rendered;
	out->decoupled = source->async_decoupled;
	out->unbuffered = source->async_unbuffered;
	out->update_texture = source->async_update_texture;
	out->stale = source->async_textures_stale;
	out->timing_set = source->timing_set;
}

/* Whether the two sides' sources and frames are byte for byte the same
 * outside their own allocations: the frame and texture pointers, the
 * texrender and the two mutexes are taken from side 0 (the parity test
 * compares the pointers by token). A mutex is a pointer of its own on
 * Windows. */
bool oracle_au_same(void);
bool oracle_au_same(void)
{
	struct obs_source *x = bmemdup(au_sides[0].source, sizeof(struct obs_source));
	struct obs_source *y = bmemdup(au_sides[1].source, sizeof(struct obs_source));
	y->cur_async_frame = x->cur_async_frame;
	y->async_textures[0] = x->async_textures[0];
	y->async_texrender = x->async_texrender;
	memcpy(&y->audio_buf_mutex, &x->audio_buf_mutex, sizeof(x->audio_buf_mutex));
	memcpy(&y->async_mutex, &x->async_mutex, sizeof(x->async_mutex));
	bool same = memcmp(x, y, sizeof(*x)) == 0;
	same = same && memcmp(au_sides[0].frames, au_sides[1].frames, sizeof(au_sides[0].frames)) == 0;
	same = same && memcmp(au_sides[0].textures, au_sides[1].textures, sizeof(au_sides[0].textures)) == 0;
	bfree(x);
	bfree(y);
	return same;
}

size_t oracle_au_frames(void);
size_t oracle_au_frames(void)
{
	return AU_FRAMES;
}

size_t oracle_au_textures(void);
size_t oracle_au_textures(void)
{
	return AU_TEXTURES;
}

/* The original, as the C reference runs it, on side 0. */
void oracle_au_run(void);
void oracle_au_run(void)
{
	oracle_obs_source_update_async_video(au_sides[0].source);
}
