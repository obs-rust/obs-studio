/* Tier 3: the unchanged extracted filter_async_video() and
 * filter_async_audio() (libobs/obs-source-async-filter.c.h), renamed
 * oracle_*, against the Rust exports, over the real source layout.
 *
 * The production adapters the Rust exports call
 * (libobs/obs-source-async-filter-fields.c.h) are compiled here under their
 * real names, the one definition of each in the test binaries. Both they
 * and the original lock filter_mutex through a recording
 * pthread_mutex_lock() and pthread_mutex_unlock(), and the filters'
 * callbacks are recording stand-ins, so one log per thread holds every
 * lock, unlock and call in order: which filter, what it got and how deep
 * this thread held the watched source's filter_mutex at that moment. */
#define _NO_CRT_STDIO_INLINE
#include <stddef.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"

#define AF_EVENTS 128
#define AF_TOKENS 8

/* kind 1 a lock and 2 an unlock of the watched source's filter_mutex, 3
 * either on another mutex, 4 a video callback, 5 an audio callback. For a
 * callback, filter is the filter's id (-1 without data) and token what it
 * got: the stand-in's index, -1 for NULL, AF_TOKENS for anything else.
 * depth is this thread's hold of the watched mutex after the event. */
struct oracle_af_log {
	uint32_t events;
	uint32_t kind[AF_EVENTS];
	int32_t filter[AF_EVENTS];
	int32_t token[AF_EVENTS];
	int32_t depth[AF_EVENTS];
};

/* One filter, in array order: what its callbacks return (-1 what they
 * got, -2 NULL, k the stand-in k), and which fields it has. */
struct oracle_af_spec {
	int32_t ret;
	bool enabled;
	bool data;
	bool video;
	bool audio;
};

/* A filter's data. */
struct oracle_af_filter {
	int32_t id;
	int32_t ret;
};

/* A filter and its data, in one allocation. */
struct oracle_af_filter_source {
	struct obs_source source;
	struct oracle_af_filter data;
};

static THREAD_LOCAL struct obs_source *af_watched;
static THREAD_LOCAL struct oracle_af_log af_log;
static THREAD_LOCAL int32_t af_depth;
static THREAD_LOCAL struct obs_source_frame af_frames[AF_TOKENS];
static THREAD_LOCAL struct obs_audio_data af_audio[AF_TOKENS];

static void af_record(uint32_t kind, int32_t filter, int32_t token)
{
	if (af_log.events >= AF_EVENTS)
		return;
	af_log.kind[af_log.events] = kind;
	af_log.filter[af_log.events] = filter;
	af_log.token[af_log.events] = token;
	af_log.depth[af_log.events] = af_depth;
	af_log.events++;
}

static bool af_mine(pthread_mutex_t *mutex)
{
	return af_watched && mutex == &af_watched->filter_mutex;
}

static int af_mutex_lock(pthread_mutex_t *mutex)
{
	int ret = pthread_mutex_lock(mutex);
	if (af_mine(mutex))
		af_depth++;
	af_record(af_mine(mutex) ? 1 : 3, -1, -1);
	return ret;
}

static int af_mutex_unlock(pthread_mutex_t *mutex)
{
	if (af_mine(mutex))
		af_depth--;
	af_record(af_mine(mutex) ? 2 : 3, -1, -1);
	return pthread_mutex_unlock(mutex);
}

/* winpthreads defines these as macros. */
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock af_mutex_lock
#define pthread_mutex_unlock af_mutex_unlock

#define filter_async_video oracle_filter_async_video
#define filter_async_audio oracle_filter_async_audio

struct obs_source_frame *oracle_filter_async_video(obs_source_t *source, struct obs_source_frame *in);
struct obs_audio_data *oracle_filter_async_audio(obs_source_t *source, struct obs_audio_data *in);

#include "source-async-filter.inc"

#undef filter_async_audio
#undef filter_async_video

#include "source-async-filter-fields.inc"

#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

static int32_t af_frame_token(const struct obs_source_frame *frame)
{
	if (!frame)
		return -1;
	for (int32_t i = 0; i < AF_TOKENS; i++)
		if (frame == &af_frames[i])
			return i;
	return AF_TOKENS;
}

static int32_t af_audio_token(const struct obs_audio_data *audio)
{
	if (!audio)
		return -1;
	for (int32_t i = 0; i < AF_TOKENS; i++)
		if (audio == &af_audio[i])
			return i;
	return AF_TOKENS;
}

static struct obs_source_frame *af_frame(int32_t token)
{
	return token >= 0 && token < AF_TOKENS ? &af_frames[token] : NULL;
}

static struct obs_audio_data *af_audio_data(int32_t token)
{
	return token >= 0 && token < AF_TOKENS ? &af_audio[token] : NULL;
}

static struct obs_source_frame *af_video_callback(void *data, struct obs_source_frame *in)
{
	const struct oracle_af_filter *f = data;
	af_record(4, f ? f->id : -1, af_frame_token(in));
	if (!f || f->ret == -1)
		return in;
	return af_frame(f->ret);
}

static struct obs_audio_data *af_audio_callback(void *data, struct obs_audio_data *in)
{
	const struct oracle_af_filter *f = data;
	af_record(5, f ? f->id : -1, af_audio_token(in));
	if (!f || f->ret == -1)
		return in;
	return af_audio_data(f->ret);
}

/* A zeroed source of the real layout with its (recursive) filter_mutex and
 * these filters, in array order, each a zeroed source with its data. */
struct obs_source *oracle_af_source_new(const struct oracle_af_spec *specs, size_t num);
struct obs_source *oracle_af_source_new(const struct oracle_af_spec *specs, size_t num)
{
	struct obs_source *source = bzalloc(sizeof(struct obs_source));
	pthread_mutex_init_recursive(&source->filter_mutex);
	for (size_t i = 0; i < num; i++) {
		struct oracle_af_filter_source *fs = bzalloc(sizeof(*fs));
		struct obs_source *filter = &fs->source;
		struct oracle_af_filter *f = &fs->data;
		f->id = (int32_t)i;
		f->ret = specs[i].ret;
		filter->enabled = specs[i].enabled;
		filter->context.data = specs[i].data ? f : NULL;
		filter->info.filter_video = specs[i].video ? af_video_callback : NULL;
		filter->info.filter_audio = specs[i].audio ? af_audio_callback : NULL;
		da_push_back(source->filters, &filter);
	}
	return source;
}

void oracle_af_source_free(struct obs_source *source);
void oracle_af_source_free(struct obs_source *source)
{
	for (size_t i = 0; i < source->filters.num; i++)
		bfree(source->filters.array[i]);
	da_free(source->filters);
	pthread_mutex_destroy(&source->filter_mutex);
	bfree(source);
}

/* Starts a new log for this source. */
void oracle_af_watch(struct obs_source *source);
void oracle_af_watch(struct obs_source *source)
{
	af_watched = source;
	af_depth = 0;
	memset(&af_log, 0, sizeof(af_log));
}

void oracle_af_log(struct oracle_af_log *out);
void oracle_af_log(struct oracle_af_log *out)
{
	*out = af_log;
}

/* The stand-in frame and packet `token` (NULL for -1), and back. */
struct obs_source_frame *oracle_af_frame(int32_t token);
struct obs_source_frame *oracle_af_frame(int32_t token)
{
	return af_frame(token);
}

struct obs_audio_data *oracle_af_audio(int32_t token);
struct obs_audio_data *oracle_af_audio(int32_t token)
{
	return af_audio_data(token);
}

int32_t oracle_af_frame_token(const struct obs_source_frame *frame);
int32_t oracle_af_frame_token(const struct obs_source_frame *frame)
{
	return af_frame_token(frame);
}

int32_t oracle_af_audio_token(const struct obs_audio_data *audio);
int32_t oracle_af_audio_token(const struct obs_audio_data *audio)
{
	return af_audio_token(audio);
}

/* The original walks. */
struct obs_source_frame *oracle_af_video(struct obs_source *source, struct obs_source_frame *in);
struct obs_source_frame *oracle_af_video(struct obs_source *source, struct obs_source_frame *in)
{
	return oracle_filter_async_video(source, in);
}

struct obs_audio_data *oracle_af_audio_walk(struct obs_source *source, struct obs_audio_data *in);
struct obs_audio_data *oracle_af_audio_walk(struct obs_source *source, struct obs_audio_data *in)
{
	return oracle_filter_async_audio(source, in);
}
