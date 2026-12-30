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

/* The loop of the preload cache's thread (cache.c), #7691 step 5b: the order
 * of its steps, what each turn does, the restart, the end of playback and
 * the hold of the last frame. It runs on the thread cache.c starts and calls
 * the cache only through struct mp_cache_host: the steps that read or write
 * the cache under its mutex, its semaphore and wake event, the decode, the
 * cursor (cursor.h) and the callbacks. The hybrid build links the Rust port
 * (rust/obs-media-playback); the C backend compiles cache-thread.c. */

#pragma once

#include <stdbool.h>
#include <stdint.h>

#include "control.h"

#ifdef __cplusplus
extern "C" {
#endif

/* What the loop's choices read of the cache; fixed once the decode is done. */
struct mp_cache_facts {
	bool has_video;
	bool has_audio;
	/* a frame was decoded: a preload request sends the first one */
	bool has_video_frames;
	bool has_seek_cb;
	bool has_preload_cb;
	bool has_stop_cb;
};

/* The requests that decide how the thread waits, read under the mutex. */
struct mp_cache_state {
	bool active;
	bool pause;
};

/* The steps of the cache that the loop calls, each with opaque. */
struct mp_cache_host {
	void *opaque;
	/* Decodes the whole file into the cache; false ends the thread. */
	bool (*decode)(void *opaque);
	/* Read once, after the decode. */
	struct mp_cache_facts (*facts)(void *opaque);
	struct mp_cache_state (*state)(void *opaque);
	/* Waits for a request; false when the semaphore failed. */
	bool (*wait)(void *opaque);
	/* Sleeps until the next frame is due or a request wakes the thread;
	 * true when the clock ran past its wait (mp_clock_wait()). */
	bool (*sleep)(void *opaque);
	/* mp_control_take() under the mutex. */
	struct mp_control_turn (*take)(void *opaque);
	/* The clock's restart after a pause (mp_cache_cursor_reset_ts()). */
	void (*reset_ts)(void *opaque);
	/* The seek of the cursor to pos (mp_cache_cursor_seek()). */
	void (*seek_to)(void *opaque, int64_t pos);
	/* A seek turn, before its seek_to(): the next frames are the seek's. */
	void (*seek_next_ts)(void *opaque);
	/* A seek turn, after its seek_to(): the seek frame is due now (#6564). */
	void (*due_now)(void *opaque);
	/* Sends the next cached video frame to the video callback, or with
	 * preload to the seek or preload callback, if it is due. */
	void (*next_video)(void *opaque, bool preload);
	void (*next_audio)(void *opaque);
	/* Sends the first cached video frame to the preload callback. */
	void (*send_preload_frame)(void *opaque);
	/* mp_cache_cursor_reach_end(). */
	bool (*reach_end)(void *opaque);
	/* The play request's loop flag, under the mutex. */
	bool (*looping)(void *opaque);
	/* mp_cache_cursor_hold() for one frame interval of libobs. */
	void (*hold)(void *opaque);
	/* mp_cache_cursor_ended(). */
	bool (*ended)(void *opaque);
	/* mp_control_end() under the mutex. */
	void (*end)(void *opaque);
	/* The two halves of a restart around its seek_to(0):
	 * mp_cache_cursor_begin_restart(), then mp_control_begin_reset() and
	 * mp_cache_cursor_restart() under the mutex. */
	int64_t (*begin_restart)(void *opaque);
	struct mp_control_reset (*restart)(void *opaque, int64_t offset);
	/* A restart ends the pause. */
	void (*clear_pause)(void *opaque);
	/* mp_control_stop_superseded() under the mutex. */
	bool (*stop_superseded)(void *opaque);
	/* Calls the stop callback. */
	void (*report_stop)(void *opaque);
	/* mp_cache_cursor_advance(): the clock's step after a turn. */
	void (*advance)(void *opaque);
};

/* The thread's loop until a kill. False when the decode or a wait failed:
 * cache.c then reports the stop. */
bool mp_cache_thread_run(const struct mp_cache_host *host);

#ifdef __cplusplus
}
#endif
