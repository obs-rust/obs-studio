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

/* The playback clock of the media thread (media.c): when a decoded frame is
 * due, the timestamp it is sent with, and how long the thread waits for the
 * next one. Plain values in and out: the thread, its lock and FFmpeg stay in
 * media.c. The hybrid build links the Rust port (rust/obs-media-playback,
 * #7691); the C backend compiles clock.c. All times are in nanoseconds. */

#pragma once

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* A decoded frame may be sent: it is ready and due at next_pts_ns, or so far
 * after it that its timestamps jumped. Always when every frame is decoded
 * (full_decode). */
bool mp_clock_can_play(bool full_decode, bool frame_ready, int64_t frame_pts, int64_t next_pts_ns);

/* The timestamp a frame decoded at frame_pts is sent with. */
uint64_t mp_clock_frame_ts(bool full_decode, int64_t frame_pts, int64_t base_ts, int64_t start_ts, int64_t play_sys_ts,
			   int64_t base_sys_ts);

/* The earliest timestamp of the ready frames, INT64_MAX when none is. */
int64_t mp_clock_min_pts(bool video_ready, int64_t video_pts, bool audio_ready, int64_t audio_pts);

/* The latest next timestamp of the streams the media has, 0 at the least. */
int64_t mp_clock_base_pts(bool has_video, int64_t video_next_pts, bool has_audio, int64_t audio_next_pts);

/* How far the thread's clock moves on (next_ns) when the next frames are due
 * at min_next_ns: the time since next_pts_ns, 0 right after a seek and for a
 * step back or of more than 3 s. */
uint64_t mp_clock_advance(int64_t min_next_ns, int64_t next_pts_ns, bool seek_next_ts);

struct mp_clock_wait {
	uint64_t next_ns;
	int64_t play_sys_ts;
	/* Milliseconds to wait for the next frame, 0 for none. */
	uint32_t wait_ms;
	/* The wait is cut short at 200 ms: no frame is due after it. */
	bool timeout;
};

/* What the thread does at now before it sends the frames due at next_ns: wait
 * for them, or, for a local file that fell behind, go on from now. */
struct mp_clock_wait mp_clock_wait(bool is_local_file, uint64_t now, uint64_t next_ns, int64_t play_sys_ts);

/* How long the last frame is held when playback ends: until the next frames
 * would have been due, plus for video one frame interval and two output
 * frames. 0 for none. */
int64_t mp_clock_hold(int64_t base_pts, int64_t next_pts_ns, bool has_video, int64_t video_interval,
		      uint64_t frame_interval_ns);

/* base_ts after a restart at next_ts (the latest next timestamp): the
 * timestamps sent so far count from start_ts, which is INT64_MAX when no
 * frame was ready. */
int64_t mp_clock_loop_base(int64_t base_ts, int64_t next_ts, int64_t start_ts);

/* next_ns moved by offset, or 0 while the clock has not started. */
uint64_t mp_clock_shift(uint64_t next_ns, int64_t offset);

/* The position in milliseconds of the media for base_pts, counted from the
 * file's start time (in microseconds), at speed percent. 0 at the least. */
int64_t mp_clock_position_ms(int64_t base_pts, int speed, int64_t start_time);

#ifdef __cplusplus
}
#endif
