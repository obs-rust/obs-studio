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

/* The loop of the media thread (media.c), #7691 step 5c: the order of its
 * steps, what each turn does, the reset, the end of playback and the hold of
 * the last frame. It runs on the thread media.c starts, after the open
 * (mp_media_init2()), and calls the media only through struct mp_media_host:
 * the steps that read or write it under its mutex, its semaphore and wake
 * event, the FFmpeg seek, the frame building (mp_media_prepare_frames(),
 * mp_media_next_video(), mp_media_next_audio()), the clock steps (clock.h)
 * and the callbacks. The preload cache's decode (cache.c) uses the reset and
 * the end of playback through mp_media_reset() and mp_media_eof(). The
 * hybrid build links the Rust port (rust/obs-media-playback); the C backend
 * compiles media-thread.c. */

#pragma once

#include <stdbool.h>
#include <stdint.h>

#include "control.h"

#ifdef __cplusplus
extern "C" {
#endif

/* What the loop's choices read of the media; fixed once it is open. */
struct mp_media_facts {
	bool has_video;
	bool has_audio;
	bool is_local_file;
	bool has_preload_cb;
	bool has_stop_cb;
	/* in microseconds: the demuxer's timestamps count from it */
	int64_t start_time;
};

/* The requests that decide how the thread waits, read under the mutex. */
struct mp_media_state {
	bool active;
	bool pause;
};

/* The steps of the media that the loop calls, each with opaque. */
struct mp_media_host {
	void *opaque;
	struct mp_media_facts (*facts)(void *opaque);
	struct mp_media_state (*state)(void *opaque);
	/* Waits for a request; false when the semaphore failed. */
	bool (*wait)(void *opaque);
	/* Sleeps until the next frames are due or a request wakes the thread;
	 * true when the clock ran past its wait (mp_clock_wait()). */
	bool (*sleep)(void *opaque);
	/* mp_control_take() under the mutex. */
	struct mp_control_turn (*take)(void *opaque);
	/* The clock's restart from now, after a pause or a reset-time turn. */
	void (*reset_ts)(void *opaque);
	/* The FFmpeg seek to pos, a timestamp of the demuxer; exact plays from
	 * pos, not from the keyframe before it. */
	void (*seek_to)(void *opaque, int64_t pos, bool exact);
	/* A seek turn, before its seek_to(): the next frames are the seek's. */
	void (*seek_next_ts)(void *opaque);
	/* A seek turn, after its seek_to(): the seek frame is due now (#6564). */
	void (*due_now)(void *opaque);
	/* A video frame was built: a preload request sends it. */
	bool (*preload_ready)(void *opaque);
	/* Sends the last built video frame to the preload callback. */
	void (*send_preload_frame)(void *opaque);
	/* mp_media_next_video() and mp_media_next_audio(). */
	void (*next_video)(void *opaque, bool preload);
	void (*next_audio)(void *opaque);
	/* mp_media_prepare_frames(); false ends the thread. */
	bool (*prepare)(void *opaque);
	/* mp_clock_ended(): no stream has a frame left. */
	bool (*ended)(void *opaque);
	/* Whether the last frame was held since the end was reached. */
	bool (*held)(void *opaque);
	void (*set_held)(void *opaque, bool held);
	/* The play request's loop flag, under the mutex. */
	bool (*looping)(void *opaque);
	/* Holds the last frame (mp_clock_hold()); false when there is nothing
	 * to hold. */
	bool (*hold)(void *opaque);
	/* mp_control_end() under the mutex. */
	void (*end)(void *opaque);
	/* The reset's clock steps before its seek: the offset of the next
	 * frame from the clock, the loop's base (mp_clock_loop_base()), and the
	 * end of the file and the seek's next frames forgotten. */
	int64_t (*begin_reset)(void *opaque);
	/* mp_control_begin_reset() under the mutex. */
	struct mp_control_reset (*take_reset)(void *opaque);
	/* The reset's clock steps after its first frames are prepared: playing
	 * shifts the clock by offset (mp_clock_shift()), stopped starts it from
	 * now. */
	void (*restart_clock)(void *opaque, bool active, int64_t offset);
	/* A reset ends the pause. */
	void (*clear_pause)(void *opaque);
	/* mp_control_stop_superseded() under the mutex. */
	bool (*stop_superseded)(void *opaque);
	/* Calls the stop callback. */
	void (*report_stop)(void *opaque);
	/* The clock's step after a turn (mp_clock_advance()). */
	void (*advance)(void *opaque);
};

/* The reset to the start of the media, then the thread's loop until a kill.
 * False when a wait or a frame failed: media.c then reports the stop. */
bool mp_media_thread_run(const struct mp_media_host *host);

/* The reset to the start of the media: the seek, the first frames, the
 * clock, the preload frame while stopped and a pending stop (#7000). False
 * when the first frames failed. */
bool mp_media_thread_reset(const struct mp_media_host *host);

/* The end of playback: when no stream has a frame left, the play request
 * ends and the media resets; true then. */
bool mp_media_thread_eof(const struct mp_media_host *host);

#ifdef __cplusplus
}
#endif
