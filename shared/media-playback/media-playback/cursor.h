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

/* The playback cursor of the preload cache's thread (cache.c): which cached
 * frame plays next, when it is due, and what a seek, a restart and the end
 * of playback change (#7691, step 5a). Plain state over frames that are
 * already decoded: the thread, c->mutex, the wakeups, the callbacks and the
 * frame copies stay in cache.c. A function that changes next_v_ts or
 * next_a_ts is called with c->mutex held, for the status getters read them
 * on the caller's thread (#8336); the others are called without it. The
 * hybrid build links the Rust port (rust/obs-media-playback); the C backend
 * compiles cursor.c. */

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

struct mp_cache_cursor {
	/* the frame shown now, and the next to send, per stream */
	size_t cur_v_idx;
	size_t cur_a_idx;
	size_t next_v_idx;
	size_t next_a_idx;
	/* when the next frames are due, in the cached frames' time */
	int64_t next_v_ts;
	int64_t next_a_ts;

	/* how long the last cached frame lasts; set by the decode */
	int64_t final_v_duration;
	int64_t final_a_duration;
	/* the first turn at the end of playback has held the last frame */
	bool last_frame_held;

	/* the playback clock, as in clock.h */
	int64_t play_sys_ts;
	int64_t next_pts_ns;
	uint64_t next_ns;
	int64_t start_ts;
	int64_t base_ts;

	/* the next frame is the one a seek stopped at */
	bool seek_next_ts;
	bool eof;
};

/* The cached frames, which the cursor only reads. The timestamp of video
 * frame i is the uint64_t at (const char *)v_timestamps + i * v_stride: the
 * timestamp field of the first frame, and the size of a frame. NULL when
 * there is none (v_count 0); the same for audio. */
struct mp_cache_frames {
	bool has_video;
	const uint64_t *v_timestamps;
	size_t v_stride;
	size_t v_count;
	bool has_audio;
	const uint64_t *a_timestamps;
	size_t a_stride;
	size_t a_count;
};

/* What the thread does with the next cached frame of one stream. */
enum mp_cache_send {
	/* nothing: it is not due yet, or none is left */
	MP_CACHE_SEND_NONE,
	/* to the video or audio callback; then mp_cache_cursor_*_sent() */
	MP_CACHE_SEND_FRAME,
	/* a preloaded video frame to the seek callback */
	MP_CACHE_SEND_SEEK,
	/* a preloaded video frame to the preload callback */
	MP_CACHE_SEND_PRELOAD,
};

struct mp_cache_next {
	enum mp_cache_send send;
	/* the cached frame to send */
	size_t index;
	/* the timestamp it is sent with */
	uint64_t timestamp;
};

/* A seek to pos (in microseconds of the media) at speed percent: moves both
 * streams to the first cached frame at or after it. False, and nothing
 * changes, past media_duration. With c->mutex held. */
bool mp_cache_cursor_seek(struct mp_cache_cursor *cur, const struct mp_cache_frames *f, int64_t pos,
			  int64_t media_duration, int speed);

/* The next video frame. preload: the frame is published, not played
 * (has_seek_cb and request_preload choose where, mp_clock_preload_target()).
 * At the end of the frames the shown frame moves past the last one once it
 * is due. base_sys_ts: where the timestamps of every cache count from. */
struct mp_cache_next mp_cache_cursor_next_video(struct mp_cache_cursor *cur, const struct mp_cache_frames *f,
						bool preload, bool has_seek_cb, bool request_preload,
						int64_t base_sys_ts);
/* After MP_CACHE_SEND_FRAME of mp_cache_cursor_next_video(): moves on to the
 * next video frame. With c->mutex held. */
void mp_cache_cursor_video_sent(struct mp_cache_cursor *cur, const struct mp_cache_frames *f);

/* The next audio segment; never preloaded. */
struct mp_cache_next mp_cache_cursor_next_audio(struct mp_cache_cursor *cur, const struct mp_cache_frames *f,
						int64_t base_sys_ts);
/* After MP_CACHE_SEND_FRAME of mp_cache_cursor_next_audio(). With c->mutex
 * held. */
void mp_cache_cursor_audio_sent(struct mp_cache_cursor *cur, const struct mp_cache_frames *f);

/* After a pause, or a turn that asks for it: the clock starts again at now
 * from the current position. */
void mp_cache_cursor_reset_ts(struct mp_cache_cursor *cur, const struct mp_cache_frames *f, uint64_t now);

/* The start of a restart (a loop, a stop or a play while playing), before
 * the seek to 0: the timestamps sent so far go into base_ts. Returns how
 * far the clock was behind the position, for mp_cache_cursor_restart(). */
int64_t mp_cache_cursor_begin_restart(struct mp_cache_cursor *cur, const struct mp_cache_frames *f);

/* The rest of a restart, after the seek to 0: frame 0 of each stream plays
 * next (#8337), and the clock goes on from offset while playing (active),
 * else starts again at now. With c->mutex held. */
void mp_cache_cursor_restart(struct mp_cache_cursor *cur, const struct mp_cache_frames *f, bool active, int64_t offset,
			     uint64_t now);

/* After the frames of one turn are sent: the clock moves on to the next
 * frames. */
void mp_cache_cursor_advance(struct mp_cache_cursor *cur, const struct mp_cache_frames *f);

/* Every stream has sent its last frame. */
bool mp_cache_cursor_ended(const struct mp_cache_cursor *cur, const struct mp_cache_frames *f);

/* The first turn at the end of playback (mp_cache_cursor_ended()): true once,
 * until playback is no longer at its end. */
bool mp_cache_cursor_reach_end(struct mp_cache_cursor *cur, const struct mp_cache_frames *f);

/* Holds the last video frame until libobs has shown it: the clock waits one
 * frame interval of the video and two output frames of frame_interval_ns. */
void mp_cache_cursor_hold(struct mp_cache_cursor *cur, uint64_t frame_interval_ns);

#ifdef __cplusplus
}
#endif
