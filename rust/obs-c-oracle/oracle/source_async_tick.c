/* Tier 3: the unchanged extracted async_tick() (libobs/obs-source-async-tick.c.h:
 * with filter_frame() and get_closest_frame()), renamed oracle_async_tick,
 * against the Rust export, over the real source and frame layout. The
 * route and the pacing it asks are the oracle's original C
 * (source_video_tick.c, source_async_pacing.c).
 *
 * The production adapters the Rust export calls
 * (libobs/obs-source-async-tick-fields.c.h) are compiled here under their
 * real names, the one definition of each in the test binaries. Both they
 * and the original go through the same stand-ins: async_mutex's lock and
 * unlock, the canvas frame time, deinterlace_process_last_frame(),
 * remove_async_frame(), filter_async_video(), the graphics context's enter
 * and leave and set_async_texture_size()
 * log one event each, with this thread's hold of the watched source's
 * async_mutex at that moment, and follow the case's script. With the
 * clobber bits set they also rewrite fields as they go, so a field read or
 * written in another place than the C's shows. The log is per thread.
 *
 * Each side of a case (0 the C, 1 the Rust) has its own source and frames,
 * so the two can be compared byte for byte afterwards. */
#define _NO_CRT_STDIO_INLINE
#include <stddef.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"
#include "source_async_frames.h"

#define AT_FRAMES 72
#define AT_EVENTS 512

enum at_kind {
	AT_LOCK = 1,
	AT_UNLOCK,
	AT_OTHER_MUTEX,
	AT_FRAME_TIME,
	AT_DEINTERLACE,
	AT_REMOVE,
	AT_FILTER,
	AT_TEXTURE,
	AT_ENTER,
	AT_LEAVE,
};

struct oracle_at_event {
	uint32_t kind;
	int32_t depth;
	int64_t a;
	int64_t b;
};

struct oracle_at_log {
	uint32_t events;
	struct oracle_at_event event[AT_EVENTS];
};

/* A case: the source's fields, its frames (token k is frame k; the first
 * `queued` are queued in order), and the stand-ins' script. A token of -1
 * is NULL. Mirrored by the parity test. */
struct oracle_at_spec {
	uint64_t frame_time;
	uint64_t last_sys_timestamp;
	uint64_t last_frame_ts;
	uint64_t ts[AT_FRAMES];
	int32_t refs[AT_FRAMES];
	/* what the filters return for each token: -1 it, -2 NULL, k frame k */
	int32_t chain[AT_FRAMES];
	int32_t cur;
	int32_t prev;
	uint32_t queued;
	/* what deinterlace_process_last_frame() leaves in the slots (-2 as it
	 * found them) and the mode (-1 as it was, 0 disabled, 1 enabled) */
	int32_t dl_prev;
	int32_t dl_cur;
	int32_t dl_mode;
	/* bit 0: remove_async_frame() flips the deinterlace mode; bit 1: it
	 * writes last_frame_ts and flips async_unbuffered; bit 2: the filter
	 * of the previous frame stores clob_cur in cur_async_frame; bit 3: each
	 * filter call writes last_sys_timestamp; bit 4: entering graphics
	 * takes the current frame, as a draw on another thread that came
	 * first does */
	uint32_t clobber;
	int32_t clob_cur;
	bool unbuffered;
	bool deinterlacing;
	bool update_texture;
	bool texture_size;
	/* which of the five values of the textures' format differ from
	 * the frames' (bit 0 the width, ... bit 4 the transfer) */
	uint8_t texture_differs;
};

struct at_side {
	struct obs_source *source;
	struct obs_source_frame frames[AT_FRAMES];
};

static THREAD_LOCAL struct at_side at_sides[2];
static THREAD_LOCAL struct oracle_at_spec at_spec;
static THREAD_LOCAL struct oracle_at_log at_log;
static THREAD_LOCAL struct at_side *at_watched;
static THREAD_LOCAL int32_t at_depth;

static void at_record(uint32_t kind, int64_t a, int64_t b)
{
	if (at_log.events >= AT_EVENTS)
		return;
	struct oracle_at_event *e = &at_log.event[at_log.events++];
	e->kind = kind;
	e->depth = at_depth;
	e->a = a;
	e->b = b;
}

static int32_t at_token(const struct obs_source_frame *frame)
{
	if (!frame)
		return -1;
	for (int s = 0; s < 2; s++) {
		const struct obs_source_frame *base = at_sides[s].frames;
		if (frame >= base && frame < base + AT_FRAMES)
			return (int32_t)(frame - base);
	}
	return AT_FRAMES;
}

static struct obs_source_frame *at_frame(int32_t token)
{
	if (!at_watched || token < 0 || token >= AT_FRAMES)
		return NULL;
	return &at_watched->frames[token];
}

static bool at_mine(pthread_mutex_t *mutex)
{
	return at_watched && at_watched->source && mutex == &at_watched->source->async_mutex;
}

static int at_mutex_lock(pthread_mutex_t *mutex)
{
	int ret = pthread_mutex_lock(mutex);
	if (at_mine(mutex))
		at_depth++;
	at_record(at_mine(mutex) ? AT_LOCK : AT_OTHER_MUTEX, 0, 0);
	return ret;
}

static int at_mutex_unlock(pthread_mutex_t *mutex)
{
	if (at_mine(mutex))
		at_depth--;
	at_record(at_mine(mutex) ? AT_UNLOCK : AT_OTHER_MUTEX, 0, 0);
	return pthread_mutex_unlock(mutex);
}

static uint64_t at_frame_time(void)
{
	at_record(AT_FRAME_TIME, 0, 0);
	return at_spec.frame_time;
}

static void at_deinterlace(obs_source_t *source, uint64_t sys_time)
{
	at_record(AT_DEINTERLACE, (int64_t)sys_time, 0);
	if (at_spec.dl_prev != -2)
		source->prev_async_frame = at_frame(at_spec.dl_prev);
	if (at_spec.dl_cur != -2)
		source->cur_async_frame = at_frame(at_spec.dl_cur);
	if (at_spec.dl_mode >= 0)
		source->deinterlace_mode = at_spec.dl_mode ? OBS_DEINTERLACE_MODE_BLEND : OBS_DEINTERLACE_MODE_DISABLE;
}

static void at_remove(obs_source_t *source, struct obs_source_frame *frame)
{
	at_record(AT_REMOVE, at_token(frame), (int64_t)source->async_frames.num);
	if (at_spec.clobber & 1)
		source->deinterlace_mode = source->deinterlace_mode == OBS_DEINTERLACE_MODE_DISABLE
						   ? OBS_DEINTERLACE_MODE_BLEND
						   : OBS_DEINTERLACE_MODE_DISABLE;
	if (at_spec.clobber & 2) {
		source->last_frame_ts ^= 0x5a5a5a5a5aULL;
		source->async_unbuffered = !source->async_unbuffered;
	}
}

static struct obs_source_frame *at_filter(obs_source_t *source, struct obs_source_frame *frame)
{
	const int32_t token = at_token(frame);
	at_record(AT_FILTER, token, frame ? (int64_t)os_atomic_load_long(&frame->refs) : -1);
	if ((at_spec.clobber & 4) && frame == source->prev_async_frame)
		source->cur_async_frame = at_frame(at_spec.clob_cur);
	if (at_spec.clobber & 8)
		source->last_sys_timestamp ^= 0x1234;
	if (token < 0 || token >= AT_FRAMES || at_spec.chain[token] == -1)
		return frame;
	if (at_spec.chain[token] == -2)
		return NULL;
	return at_frame(at_spec.chain[token]);
}

static bool at_texture(obs_source_t *source, const struct obs_source_frame *frame)
{
	at_record(AT_TEXTURE, ((int64_t)frame->width << 32) | frame->height,
		  ((int64_t)at_token(source->cur_async_frame) << 32) | ((int64_t)frame->format << 16) |
			  ((int64_t)frame->full_range << 8) | frame->trc);
	return at_spec.texture_size;
}

static void at_enter(void)
{
	at_record(AT_ENTER, at_watched ? at_token(at_watched->source->cur_async_frame) : -1,
		  at_watched ? at_watched->source->async_update_texture : 0);
	if (at_watched && (at_spec.clobber & 16)) {
		at_watched->source->cur_async_frame = NULL;
		at_watched->source->async_update_texture = false;
	}
}

static void at_leave(void)
{
	at_record(AT_LEAVE, at_watched ? at_watched->source->async_update_texture : 0, 0);
}

#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock at_mutex_lock
#define pthread_mutex_unlock at_mutex_unlock
#define obs_video_stats_frame_time(stats) at_frame_time()
#define deinterlace_process_last_frame at_deinterlace
#define remove_async_frame at_remove
#define filter_async_video at_filter
#define set_async_texture_size at_texture
#define gs_enter_context(graphics) at_enter()
#define gs_leave_context at_leave

#define async_tick oracle_async_tick
#define obs_source_async_pacing oracle_obs_source_async_pacing
#define obs_source_video_tick_async_route oracle_obs_source_video_tick_async_route
#define obs_source_async_upload_texture_changed oracle_obs_source_async_upload_texture_changed

void oracle_async_tick(obs_source_t *source);
struct obs_source_async_pacing_result oracle_obs_source_async_pacing(const uint64_t *timestamps, size_t count,
								     uint64_t sys_time, uint64_t last_frame_ts,
								     uint64_t last_sys_timestamp,
								     bool async_unbuffered);
/* The route as its enum's underlying int: the rename in source_video_tick.c
 * also renames the enum's tag. */
unsigned oracle_obs_source_video_tick_async_route(bool deinterlacing);
bool oracle_obs_source_async_upload_texture_changed(struct obs_source_async_upload_format cur,
						    struct obs_source_async_upload_format frame);

#include "source-async-tick.inc"

#undef obs_source_async_upload_texture_changed
#undef obs_source_video_tick_async_route
#undef obs_source_async_pacing
#undef async_tick

#include "source-async-tick-fields.inc"

#undef gs_leave_context
#undef gs_enter_context
#undef set_async_texture_size
#undef filter_async_video
#undef remove_async_frame
#undef deinterlace_process_last_frame
#undef obs_video_stats_frame_time
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

/* The same mutex stand-ins behind the Rust export's owner of the frames. */
static const struct oracle_async_frames_hooks at_hooks = {
	.lock = at_mutex_lock,
	.unlock = at_mutex_unlock,
};

/* ------------------------------------------------------------------------ */
/* the fixtures */

/* Side `side`'s source and frames, set to `spec` (which also becomes the
 * stand-ins' script). */
struct obs_source *oracle_at_new(const struct oracle_at_spec *spec, int side);
struct obs_source *oracle_at_new(const struct oracle_at_spec *spec, int side)
{
	struct at_side *s = &at_sides[side ? 1 : 0];
	struct obs_source *source = bzalloc(sizeof(struct obs_source));

	at_spec = *spec;
	memset(s->frames, 0, sizeof(s->frames));
	for (size_t i = 0; i < AT_FRAMES; i++) {
		s->frames[i].timestamp = spec->ts[i];
		s->frames[i].refs = spec->refs[i];
		s->frames[i].width = 4;
		s->frames[i].height = 6;
		s->frames[i].format = VIDEO_FORMAT_BGRA;
		s->frames[i].full_range = true;
		s->frames[i].trc = 2;
	}
	s->source = source;
	pthread_mutex_init_recursive(&source->async_mutex);
	for (uint32_t i = 0; i < spec->queued && i < AT_FRAMES; i++) {
		struct obs_source_frame *frame = &s->frames[i];
		da_push_back(source->async_frames, &frame);
	}
	struct at_side *watched = at_watched;
	at_watched = s;
	source->cur_async_frame = at_frame(spec->cur);
	source->prev_async_frame = at_frame(spec->prev);
	at_watched = watched;
	source->last_sys_timestamp = spec->last_sys_timestamp;
	source->last_frame_ts = spec->last_frame_ts;
	source->async_unbuffered = spec->unbuffered;
	source->async_update_texture = spec->update_texture;
	source->async_width = spec->texture_differs & 1 ? 5 : 4;
	source->async_height = spec->texture_differs & 2 ? 5 : 6;
	source->async_format = spec->texture_differs & 4 ? VIDEO_FORMAT_NV12 : VIDEO_FORMAT_BGRA;
	source->async_full_range = !(spec->texture_differs & 8);
	source->async_trc = spec->texture_differs & 16 ? 1 : 2;
	source->deinterlace_mode = spec->deinterlacing ? OBS_DEINTERLACE_MODE_BLEND : OBS_DEINTERLACE_MODE_DISABLE;
	return source;
}

void oracle_at_free(int side);
void oracle_at_free(int side)
{
	struct at_side *s = &at_sides[side ? 1 : 0];
	if (!s->source)
		return;
	if (at_watched == s)
		at_watched = NULL;
	oracle_async_frames_set_hooks(NULL);
	da_free(s->source->async_frames);
	pthread_mutex_destroy(&s->source->async_mutex);
	bfree(s->source);
	s->source = NULL;
}

/* Watch side `side` on this thread and clear the log. */
void oracle_at_watch(int side);
void oracle_at_watch(int side)
{
	at_watched = &at_sides[side ? 1 : 0];
	oracle_async_frames_set_hooks(&at_hooks);
	at_depth = 0;
	memset(&at_log, 0, sizeof(at_log));
}

void oracle_at_log(struct oracle_at_log *out);
void oracle_at_log(struct oracle_at_log *out)
{
	*out = at_log;
}

/* What a side's source holds, by token, and each frame's refs and flag. */
struct oracle_at_result {
	uint64_t last_sys_timestamp;
	uint64_t last_frame_ts;
	int32_t cur;
	int32_t prev;
	int32_t queue[AT_FRAMES];
	int32_t refs[AT_FRAMES];
	uint32_t queued;
	uint32_t deinterlace_mode;
	bool unbuffered;
	bool update_texture;
	bool prev_frame[AT_FRAMES];
};

void oracle_at_result(int side, struct oracle_at_result *out);
void oracle_at_result(int side, struct oracle_at_result *out)
{
	const struct at_side *s = &at_sides[side ? 1 : 0];
	const struct obs_source *source = s->source;

	memset(out, 0, sizeof(*out));
	out->last_sys_timestamp = source->last_sys_timestamp;
	out->last_frame_ts = source->last_frame_ts;
	out->cur = at_token(source->cur_async_frame);
	out->prev = at_token(source->prev_async_frame);
	out->queued = (uint32_t)source->async_frames.num;
	for (size_t i = 0; i < source->async_frames.num && i < AT_FRAMES; i++)
		out->queue[i] = at_token(source->async_frames.array[i]);
	for (size_t i = 0; i < AT_FRAMES; i++) {
		out->refs[i] = (int32_t)s->frames[i].refs;
		out->prev_frame[i] = s->frames[i].prev_frame;
	}
	out->deinterlace_mode = (uint32_t)source->deinterlace_mode;
	out->unbuffered = source->async_unbuffered;
	out->update_texture = source->async_update_texture;
}

/* Whether the two sides' sources and frames are byte for byte the same
 * outside their own allocations: the frame pointers, the queue's array and
 * the mutex are taken from side 0 (the parity test compares them by token),
 * and so are the frames' own addresses. */
bool oracle_at_same(void);
bool oracle_at_same(void)
{
	struct obs_source *x = bmemdup(at_sides[0].source, sizeof(struct obs_source));
	struct obs_source *y = bmemdup(at_sides[1].source, sizeof(struct obs_source));
	y->cur_async_frame = x->cur_async_frame;
	y->prev_async_frame = x->prev_async_frame;
	memcpy(&y->async_frames, &x->async_frames, sizeof(x->async_frames));
	memcpy(&y->async_mutex, &x->async_mutex, sizeof(x->async_mutex));
	bool same = memcmp(x, y, sizeof(*x)) == 0;
	same = same && memcmp(at_sides[0].frames, at_sides[1].frames, sizeof(at_sides[0].frames)) == 0;
	bfree(x);
	bfree(y);
	return same;
}

size_t oracle_at_frames(void);
size_t oracle_at_frames(void)
{
	return AT_FRAMES;
}

/* The original, as the C reference runs it, on side 0. */
void oracle_at_run(void);
void oracle_at_run(void)
{
	oracle_async_tick(at_sides[0].source);
}

struct obs_source *oracle_at_source(int side);
struct obs_source *oracle_at_source(int side)
{
	return at_sides[side ? 1 : 0].source;
}
