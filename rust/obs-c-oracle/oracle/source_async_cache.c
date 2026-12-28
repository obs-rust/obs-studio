/* Tier 3: the unchanged extracted cache_video() and free_async_cache()
 * (libobs/obs-source-async-cache.c.h, with clean_cache() and the key
 * helpers), renamed oracle_cache_video and oracle_free_async_cache, against
 * the Rust exports, over the real source and frame layout. The cache step,
 * the ageing and the convert type it asks are the oracle's original C
 * (source_frame_copy.c, source_conversion_plan.c).
 *
 * The Rust exports reach the source through the owner of its async frames
 * (#7690), whose production adapters are in source_async_frames.c. Both they
 * and the original go through the same stand-ins: async_mutex's lock and
 * unlock, obs_source_frame_create(), obs_source_frame_destroy() and
 * obs_source_frame_copy() log one event each, with this thread's hold of
 * the watched source's async_mutex at that moment. Frames come from a pool
 * per side: the case's frames below AC_MADE, the created ones from it on.
 * With the clobber bits set each destroy also rewrites the cache's key or
 * the output frame's fields, so a field read or written in another place
 * than the C's shows. The log is per thread.
 *
 * Each side of a case (0 the C, 1 the Rust) has its own source and frames,
 * so the two can be compared byte for byte afterwards. */
#define _NO_CRT_STDIO_INLINE
#include <stddef.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"
#include "source_async_frames.h"

#define AC_FRAMES 64
#define AC_MADE 48
#define AC_INPUT 100
#define AC_EVENTS 512

enum ac_kind {
	AC_LOCK = 1,
	AC_UNLOCK,
	AC_OTHER_MUTEX,
	AC_CREATE,
	AC_DESTROY,
	AC_COPY,
};

struct oracle_ac_event {
	uint32_t kind;
	int32_t depth;
	int64_t a;
	int64_t b;
	int64_t c;
};

struct oracle_ac_log {
	uint32_t events;
	struct oracle_ac_event event[AC_EVENTS];
};

/* A case: the frames (token k is frame k), the cache's entries and the
 * queue by token, the slots (-1 NULL), the cache's key, the frame output
 * and the clobber bits. Mirrored by the parity test. */
struct oracle_ac_spec {
	int32_t refs[AC_MADE];
	int32_t format[AC_MADE];
	int32_t entry_frame[AC_MADE];
	int32_t entry_count[AC_MADE];
	int32_t queue[AC_MADE];
	uint32_t entries;
	uint32_t queued;
	int32_t cur;
	int32_t prev;
	uint32_t cache_width;
	uint32_t cache_height;
	int32_t cache_format;
	uint32_t width;
	uint32_t height;
	int32_t frame_format;
	/* bit 0: each destroy rewrites the cache's key fields; bit 1: each
	 * destroy rewrites the output frame's size, format, range and trc */
	uint32_t clobber;
	uint8_t cache_trc;
	uint8_t trc;
	bool cache_full_range;
	bool full_range;
	bool entry_used[AC_MADE];
	bool prev_frame[AC_MADE];
};

struct ac_side {
	struct obs_source *source;
	struct obs_source_frame frames[AC_FRAMES];
	struct obs_source_frame input;
	bool destroyed[AC_FRAMES];
	int32_t next_made;
};

static THREAD_LOCAL struct ac_side ac_sides[2];
static THREAD_LOCAL struct oracle_ac_spec ac_spec;
static THREAD_LOCAL struct oracle_ac_log ac_log;
static THREAD_LOCAL struct ac_side *ac_watched;
static THREAD_LOCAL int32_t ac_depth;

static void ac_record(uint32_t kind, int64_t a, int64_t b, int64_t c)
{
	if (ac_log.events >= AC_EVENTS)
		return;
	struct oracle_ac_event *e = &ac_log.event[ac_log.events++];
	e->kind = kind;
	e->depth = ac_depth;
	e->a = a;
	e->b = b;
	e->c = c;
}

int32_t oracle_ac_token(const struct obs_source_frame *frame);
int32_t oracle_ac_token(const struct obs_source_frame *frame)
{
	if (!frame)
		return -1;
	for (int s = 0; s < 2; s++) {
		const struct obs_source_frame *base = ac_sides[s].frames;
		if (frame >= base && frame < base + AC_FRAMES)
			return (int32_t)(frame - base);
		if (frame == &ac_sides[s].input)
			return AC_INPUT;
	}
	return AC_FRAMES;
}

static struct obs_source_frame *ac_frame(struct ac_side *s, int32_t token)
{
	if (token < 0 || token >= AC_FRAMES)
		return NULL;
	return &s->frames[token];
}

static bool ac_mine(pthread_mutex_t *mutex)
{
	return ac_watched && ac_watched->source && mutex == &ac_watched->source->async_mutex;
}

static int ac_mutex_lock(pthread_mutex_t *mutex)
{
	int ret = pthread_mutex_lock(mutex);
	if (ac_mine(mutex))
		ac_depth++;
	ac_record(ac_mine(mutex) ? AC_LOCK : AC_OTHER_MUTEX, 0, 0, 0);
	return ret;
}

static int ac_mutex_unlock(pthread_mutex_t *mutex)
{
	if (ac_mine(mutex))
		ac_depth--;
	ac_record(ac_mine(mutex) ? AC_UNLOCK : AC_OTHER_MUTEX, 0, 0, 0);
	return pthread_mutex_unlock(mutex);
}

static struct obs_source_frame *ac_create(enum video_format format, uint32_t width, uint32_t height)
{
	ac_record(AC_CREATE, (int64_t)format, (int64_t)width, (int64_t)height);
	struct ac_side *s = ac_watched;
	if (!s || s->next_made >= AC_FRAMES)
		return NULL;
	struct obs_source_frame *frame = &s->frames[s->next_made++];
	memset(frame, 0, sizeof(*frame));
	frame->format = format;
	frame->width = width;
	frame->height = height;
	return frame;
}

static void ac_destroy(struct obs_source_frame *frame)
{
	const int32_t token = oracle_ac_token(frame);
	ac_record(AC_DESTROY, token, 0, 0);
	struct ac_side *s = ac_watched;
	if (!s)
		return;
	if (token >= 0 && token < AC_FRAMES)
		s->destroyed[token] = true;
	if (ac_spec.clobber & 1) {
		struct obs_source *source = s->source;
		source->async_cache_width += 1;
		source->async_cache_height += 2;
		source->async_cache_format = (enum video_format)((int)source->async_cache_format ^ 1);
		source->async_cache_full_range = !source->async_cache_full_range;
		source->async_cache_trc ^= 2;
	}
	if (ac_spec.clobber & 2) {
		s->input.width += 3;
		s->input.height += 5;
		s->input.format = (enum video_format)((int)s->input.format ^ 3);
		s->input.full_range = !s->input.full_range;
		s->input.trc ^= 1;
	}
}

static void ac_copy(struct obs_source_frame *dst, const struct obs_source_frame *src)
{
	ac_record(AC_COPY, oracle_ac_token(dst), oracle_ac_token(src), 0);
	/* the metadata obs_source_frame_copy() copies; the format and the size
	 * stay the cache's */
	dst->full_range = src->full_range;
	dst->trc = src->trc;
	dst->timestamp = src->timestamp;
}

#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock ac_mutex_lock
#define pthread_mutex_unlock ac_mutex_unlock
#define obs_source_frame_create ac_create
#define obs_source_frame_destroy ac_destroy
#define obs_source_frame_copy ac_copy

#define cache_video oracle_cache_video
#define free_async_cache oracle_free_async_cache
#define obs_source_frame_copy_cache_step oracle_obs_source_frame_copy_cache_step
#define obs_source_frame_copy_cache_clean oracle_obs_source_frame_copy_cache_clean
#define obs_source_conversion_plan_fill oracle_obs_source_conversion_plan_fill

struct obs_source_frame *oracle_cache_video(struct obs_source *source, const struct obs_source_frame *frame);
void oracle_free_async_cache(struct obs_source *source);
enum obs_source_frame_cache_step oracle_obs_source_frame_copy_cache_step(size_t queued,
									 struct obs_source_frame_copy_key cache,
									 struct obs_source_frame_copy_key frame);
struct obs_source_frame_cache_age oracle_obs_source_frame_copy_cache_clean(bool used, long unused_count);
void oracle_obs_source_conversion_plan_fill(int format, bool full_range, int trc, uint32_t width, uint32_t height,
					    struct obs_source_conversion_plan *plan);

#include "source-async-cache.inc"

#undef obs_source_conversion_plan_fill
#undef obs_source_frame_copy_cache_clean
#undef obs_source_frame_copy_cache_step
#undef free_async_cache
#undef cache_video

#undef obs_source_frame_copy
#undef obs_source_frame_destroy
#undef obs_source_frame_create
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

/* The same stand-ins behind the Rust exports. */
static const struct oracle_async_frames_hooks ac_hooks = {
	.lock = ac_mutex_lock,
	.unlock = ac_mutex_unlock,
	.create = ac_create,
	.destroy = ac_destroy,
	.copy = ac_copy,
};

/* ------------------------------------------------------------------------ */
/* the fixtures */

/* Side `side`'s source and frames, set to `spec` (which also becomes the
 * stand-ins' script). */
struct obs_source *oracle_ac_new(const struct oracle_ac_spec *spec, int side);
struct obs_source *oracle_ac_new(const struct oracle_ac_spec *spec, int side)
{
	struct ac_side *s = &ac_sides[side ? 1 : 0];
	struct obs_source *source = bzalloc(sizeof(struct obs_source));

	ac_spec = *spec;
	memset(s->frames, 0, sizeof(s->frames));
	memset(s->destroyed, 0, sizeof(s->destroyed));
	memset(&s->input, 0, sizeof(s->input));
	s->next_made = AC_MADE;
	for (size_t i = 0; i < AC_MADE; i++) {
		s->frames[i].refs = spec->refs[i];
		s->frames[i].format = (enum video_format)spec->format[i];
		s->frames[i].prev_frame = spec->prev_frame[i];
		s->frames[i].width = spec->cache_width;
		s->frames[i].height = spec->cache_height;
		s->frames[i].timestamp = i;
	}
	s->source = source;
	pthread_mutex_init_recursive(&source->async_mutex);
	for (uint32_t i = 0; i < spec->entries && i < AC_MADE; i++) {
		struct async_frame af = {
			.frame = ac_frame(s, spec->entry_frame[i]),
			.unused_count = spec->entry_count[i],
			.used = spec->entry_used[i],
		};
		da_push_back(source->async_cache, &af);
	}
	for (uint32_t i = 0; i < spec->queued && i < AC_MADE; i++) {
		struct obs_source_frame *frame = ac_frame(s, spec->queue[i]);
		da_push_back(source->async_frames, &frame);
	}
	source->cur_async_frame = ac_frame(s, spec->cur);
	source->prev_async_frame = ac_frame(s, spec->prev);
	source->async_cache_width = spec->cache_width;
	source->async_cache_height = spec->cache_height;
	source->async_cache_format = (enum video_format)spec->cache_format;
	source->async_cache_full_range = spec->cache_full_range;
	source->async_cache_trc = spec->cache_trc;
	s->input.width = spec->width;
	s->input.height = spec->height;
	s->input.format = (enum video_format)spec->frame_format;
	s->input.full_range = spec->full_range;
	s->input.trc = spec->trc;
	s->input.timestamp = 777;
	s->input.refs = 9;
	return source;
}

void oracle_ac_free(int side);
void oracle_ac_free(int side)
{
	struct ac_side *s = &ac_sides[side ? 1 : 0];
	if (!s->source)
		return;
	if (ac_watched == s)
		ac_watched = NULL;
	oracle_async_frames_set_hooks(NULL);
	da_free(s->source->async_cache);
	da_free(s->source->async_frames);
	pthread_mutex_destroy(&s->source->async_mutex);
	bfree(s->source);
	s->source = NULL;
}

/* Watch side `side` on this thread and clear the log. */
void oracle_ac_watch(int side);
void oracle_ac_watch(int side)
{
	ac_watched = &ac_sides[side ? 1 : 0];
	oracle_async_frames_set_hooks(&ac_hooks);
	ac_depth = 0;
	memset(&ac_log, 0, sizeof(ac_log));
}

void oracle_ac_log(struct oracle_ac_log *out);
void oracle_ac_log(struct oracle_ac_log *out)
{
	*out = ac_log;
}

/* What a side's source holds, by token, and each frame's fields. */
struct oracle_ac_result {
	int32_t entry_frame[AC_FRAMES];
	int32_t entry_count[AC_FRAMES];
	int32_t queue[AC_MADE];
	int32_t refs[AC_FRAMES];
	int32_t format[AC_FRAMES];
	uint32_t width[AC_FRAMES];
	uint32_t height[AC_FRAMES];
	uint32_t entries;
	uint32_t queued;
	int32_t cur;
	int32_t prev;
	uint32_t cache_width;
	uint32_t cache_height;
	int32_t cache_format;
	int32_t input_format;
	uint32_t input_width;
	uint32_t input_height;
	int32_t made;
	uint8_t cache_trc;
	bool cache_full_range;
	bool entry_used[AC_FRAMES];
	bool prev_frame[AC_FRAMES];
	bool destroyed[AC_FRAMES];
};

void oracle_ac_result(int side, struct oracle_ac_result *out);
void oracle_ac_result(int side, struct oracle_ac_result *out)
{
	const struct ac_side *s = &ac_sides[side ? 1 : 0];
	const struct obs_source *source = s->source;

	memset(out, 0, sizeof(*out));
	out->entries = (uint32_t)source->async_cache.num;
	for (size_t i = 0; i < source->async_cache.num && i < AC_FRAMES; i++) {
		out->entry_frame[i] = oracle_ac_token(source->async_cache.array[i].frame);
		out->entry_count[i] = (int32_t)source->async_cache.array[i].unused_count;
		out->entry_used[i] = source->async_cache.array[i].used;
	}
	out->queued = (uint32_t)source->async_frames.num;
	for (size_t i = 0; i < source->async_frames.num && i < AC_MADE; i++)
		out->queue[i] = oracle_ac_token(source->async_frames.array[i]);
	for (size_t i = 0; i < AC_FRAMES; i++) {
		out->refs[i] = (int32_t)s->frames[i].refs;
		out->format[i] = (int32_t)s->frames[i].format;
		out->width[i] = s->frames[i].width;
		out->height[i] = s->frames[i].height;
		out->prev_frame[i] = s->frames[i].prev_frame;
		out->destroyed[i] = s->destroyed[i];
	}
	out->cur = oracle_ac_token(source->cur_async_frame);
	out->prev = oracle_ac_token(source->prev_async_frame);
	out->cache_width = source->async_cache_width;
	out->cache_height = source->async_cache_height;
	out->cache_format = (int32_t)source->async_cache_format;
	out->cache_full_range = source->async_cache_full_range;
	out->cache_trc = source->async_cache_trc;
	out->input_format = (int32_t)s->input.format;
	out->input_width = s->input.width;
	out->input_height = s->input.height;
}

/* Whether the two sides' sources and frames are byte for byte the same
 * outside their own allocations: the frame pointers, the cache's and the
 * queue's arrays and the mutex are taken from side 0 (the parity test
 * compares them by token). */
bool oracle_ac_same(void);
bool oracle_ac_same(void)
{
	struct obs_source *x = bmemdup(ac_sides[0].source, sizeof(struct obs_source));
	struct obs_source *y = bmemdup(ac_sides[1].source, sizeof(struct obs_source));
	y->cur_async_frame = x->cur_async_frame;
	y->prev_async_frame = x->prev_async_frame;
	memcpy(&y->async_cache, &x->async_cache, sizeof(x->async_cache));
	memcpy(&y->async_frames, &x->async_frames, sizeof(x->async_frames));
	memcpy(&y->async_mutex, &x->async_mutex, sizeof(x->async_mutex));
	bool same = memcmp(x, y, sizeof(*x)) == 0;
	same = same && memcmp(ac_sides[0].frames, ac_sides[1].frames, sizeof(ac_sides[0].frames)) == 0;
	same = same && memcmp(&ac_sides[0].input, &ac_sides[1].input, sizeof(ac_sides[0].input)) == 0;
	bfree(x);
	bfree(y);
	return same;
}

size_t oracle_ac_frames(void);
size_t oracle_ac_frames(void)
{
	return AC_FRAMES * 1000 + AC_MADE;
}

struct obs_source *oracle_ac_source(int side);
struct obs_source *oracle_ac_source(int side)
{
	return ac_sides[side ? 1 : 0].source;
}

const struct obs_source_frame *oracle_ac_input(int side);
const struct obs_source_frame *oracle_ac_input(int side)
{
	return &ac_sides[side ? 1 : 0].input;
}

/* The originals, as the C reference runs them, on side 0. */
struct obs_source_frame *oracle_ac_run_cache(void);
struct obs_source_frame *oracle_ac_run_cache(void)
{
	return oracle_cache_video(ac_sides[0].source, &ac_sides[0].input);
}

void oracle_ac_run_free(void);
void oracle_ac_run_free(void)
{
	oracle_free_async_cache(ac_sides[0].source);
}
