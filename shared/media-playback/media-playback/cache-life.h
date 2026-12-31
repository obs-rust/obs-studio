/*
 * Copyright (c) 2023 Lain Bailey <lain@obsproject.com>
 *
 * Permission to use, copy, modify, and distribute this software for any
 * purpose with or without fee is hereby granted, provided that the above
 * copyright notice and this permission notice appear in all copies.
 *
 * THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
 * WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
 * MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
 * ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
 * WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
 * ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
 * OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.
 */

/* The public lifecycle and the send glue of the preload cache (cache.c),
 * #7691 step 6c: what mp_cache_init() gives the inner media and the order in
 * which it sets the cache up and starts its thread, the order in which
 * mp_cache_free() stops the thread and releases the cache, the requests of
 * mp_cache_play(), mp_cache_play_pause(), mp_cache_preload_frame(),
 * mp_cache_stop() and mp_cache_seek(), the getters
 * mp_cache_get_current_time(), mp_cache_get_frames() and
 * mp_cache_get_duration(), the dispatch of the next cached video and audio
 * frame to its callback, the warning of an invalid seek, and the plane layout
 * of a cached audio segment. They call the cache only through
 * struct mp_cache_life_host: pthread, os_sem, os_event, the inner media,
 * the frame copies and frees, the requests to the cache thread, the cursor,
 * the callbacks and the log stay in cache.c. The hybrid build links the Rust
 * port (rust/obs-media-playback); the C backend compiles cache-life.c. */

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include "cursor.h"
#include "media-life.h"

#ifdef __cplusplus
extern "C" {
#endif

/* What the inner media is given in place of the caller's info. */
struct mp_cache_inner {
	/* the cache's own fill callbacks, with the cache as their opaque */
	bool fill_callbacks;
	/* the caller's preload, seek and stop callbacks */
	bool keep_preload_cb;
	bool keep_seek_cb;
	bool keep_stop_cb;
	bool full_decode;
};

/* What the cache reads of the opened inner media, and keeps of it: the
 * header's duration (MP_CLOCK_NO_PTS without one) in, the cache's duration
 * out. */
struct mp_cache_media {
	int64_t duration;
	bool has_video;
	bool has_audio;
};

/* What mp_cache_get_current_time() reads under the mutex. */
struct mp_cache_position {
	int64_t base_pts;
	int speed;
};

/* The most planes a cached audio segment has (MAX_AV_PLANES). */
#define MP_CACHE_AUDIO_PLANES 8

/* Where each plane of a cached audio segment is copied in its one
 * allocation, and how many bytes. */
struct mp_cache_audio_layout {
	/* the planes copied */
	size_t planes;
	size_t offset[MP_CACHE_AUDIO_PLANES];
	size_t size[MP_CACHE_AUDIO_PLANES];
};

struct mp_cache_life_host {
	void *opaque;

	/* mp_cache_life_init() */
	/* pthread_mutex_init_value(), so a free after a failed init can lock. */
	void (*init_mutex_value)(void *opaque);
	/* mp_media_init() of the inner media with the caller's info, changed as
	 * inner says; false when it failed. */
	bool (*init_media)(void *opaque, struct mp_cache_inner inner);
	/* mp_media_init2(): opens the inner media; false when it failed. */
	bool (*open_media)(void *opaque);
	/* Keeps the callbacks and the options of the caller's info. */
	void (*keep_callbacks)(void *opaque);
	/* The opened inner media. */
	struct mp_cache_media (*media)(void *opaque);
	void (*keep_media)(void *opaque, struct mp_cache_media media);
	/* Sets the clock base of every cache, once. */
	void (*start_clock)(void *opaque);
	/* pthread_mutex_init(), os_sem_init() and os_event_init(); false when
	 * they failed. */
	bool (*init_mutex)(void *opaque);
	bool (*init_sem)(void *opaque);
	bool (*init_wake)(void *opaque);
	/* The warning for MP_LIFE_NO_MUTEX .. MP_LIFE_NO_THREAD. */
	void (*log_failed)(void *opaque, int failure);
	/* Copies the path and the format name. */
	void (*copy_source)(void *opaque);
	/* pthread_create() of the cache thread; false when it failed. */
	bool (*create_thread)(void *opaque);
	void (*set_thread_valid)(void *opaque);

	/* the requests */
	void (*lock)(void *opaque);
	void (*unlock)(void *opaque);
	/* Wakes the cache thread. */
	void (*wake)(void *opaque);
	/* The mp_control_*() of the request, with the mutex held. */
	void (*control)(void *opaque, struct mp_life_command command);
	struct mp_life_preload (*preload)(void *opaque);

	/* mp_cache_life_free() */
	bool (*thread_valid)(void *opaque);
	/* pthread_join() of the cache thread. */
	void (*join)(void *opaque);
	/* mp_media_free() of the inner media. */
	void (*free_media)(void *opaque);
	size_t (*video_count)(void *opaque);
	/* obs_source_frame_free() of cached video frame index. */
	void (*free_video_frame)(void *opaque, size_t index);
	size_t (*audio_count)(void *opaque);
	/* bfree() of the data of cached audio segment index. */
	void (*free_audio_segment)(void *opaque, size_t index);
	/* da_free() of both arrays. */
	void (*free_arrays)(void *opaque);
	/* Frees the path and the format name. */
	void (*free_strings)(void *opaque);
	void (*destroy_mutex)(void *opaque);
	void (*destroy_sem)(void *opaque);
	bool (*has_wake)(void *opaque);
	void (*destroy_wake)(void *opaque);
	/* Clears the cache. */
	void (*clear)(void *opaque);

	/* the getters, with the mutex held */
	struct mp_cache_position (*position)(void *opaque);
	int64_t (*frames)(void *opaque);
	int64_t (*duration)(void *opaque);

	/* the sends of the cache thread */
	/* mp_cache_cursor_next_video() and mp_cache_cursor_next_audio(). */
	struct mp_cache_next (*next_video)(void *opaque, bool preload);
	struct mp_cache_next (*next_audio)(void *opaque);
	bool (*has_video_cb)(void *opaque);
	bool (*has_audio_cb)(void *opaque);
	/* A copy of cached frame next.index with next.timestamp to the
	 * callback of next.send: the video, the seek or the preload callback. */
	void (*send_video)(void *opaque, struct mp_cache_next next);
	/* A copy of cached segment next.index with next.timestamp to the audio
	 * callback. */
	void (*send_audio)(void *opaque, struct mp_cache_next next);
	/* mp_cache_cursor_video_sent() and mp_cache_cursor_audio_sent(), with
	 * the mutex held. */
	void (*video_sent)(void *opaque);
	void (*audio_sent)(void *opaque);
	/* mp_cache_cursor_seek() to pos, with the mutex held; false past the
	 * end. */
	bool (*seek)(void *opaque, int64_t pos);
	void (*log_invalid_seek)(void *opaque);
};

/* mp_cache_init(): opens the inner media, sets the cache up and starts its
 * thread; on a failure releases it again (mp_cache_life_free()) and gives
 * false. */
bool mp_cache_life_init(const struct mp_cache_life_host *host);

/* mp_cache_free(): stops and ends the cache thread, then releases the inner
 * media, the cached frames and the cache. */
void mp_cache_life_free(const struct mp_cache_life_host *host);

/* mp_cache_play(), mp_cache_play_pause(), mp_cache_stop() and
 * mp_cache_seek(): the request under the mutex, then the wake. */
void mp_cache_life_command(const struct mp_cache_life_host *host, struct mp_life_command command);

/* mp_cache_preload_frame(): the request only with a preload request, a
 * thread and a preload callback. */
void mp_cache_life_preload_frame(const struct mp_cache_life_host *host);

/* mp_cache_get_current_time(), in milliseconds of the media. */
int64_t mp_cache_life_current_time(const struct mp_cache_life_host *host);

/* mp_cache_get_frames(). */
int64_t mp_cache_life_frames(const struct mp_cache_life_host *host);

/* mp_cache_get_duration(). */
int64_t mp_cache_life_duration(const struct mp_cache_life_host *host);

/* The cache thread's next video frame (preload: only a preload frame) to
 * its callback. */
void mp_cache_life_send_video(const struct mp_cache_life_host *host, bool preload);

/* The cache thread's next audio segment to the audio callback. */
void mp_cache_life_send_audio(const struct mp_cache_life_host *host);

/* The cache thread's seek to pos, and its warning past the end. */
void mp_cache_life_seek_to(const struct mp_cache_life_host *host, int64_t pos);

/* fill_audio(): where the planes of a segment of frames frames go in one
 * allocation of total bytes; planar audio back to back, else all of it in
 * one copy. */
struct mp_cache_audio_layout mp_cache_life_audio_layout(size_t planes, size_t total, size_t bytes_per_channel,
							uint32_t frames);

#ifdef __cplusplus
}
#endif
