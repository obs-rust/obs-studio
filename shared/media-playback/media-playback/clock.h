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
 * #7691); the C backend compiles clock.c. The preload cache (cache.c) uses
 * it too, with the mp_clock_seek* and mp_clock_next_ts/cache_ts functions
 * for its cached frames. All times are in nanoseconds, except the duration
 * and frame count of mp_media_get_duration() and _get_frames() at the end. */

#pragma once

#include <stdbool.h>
#include <stddef.h>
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

/* The duration of the media in microseconds: the header's (0 for none), or
 * the measured one where that is longer. */
int64_t mp_clock_duration(int64_t header_duration, int64_t measured_duration);

/* The number of video frames: the header's count, or where it has none (0
 * or less) an estimate from the duration in microseconds and the average
 * frame rate rate_num / rate_den; the measured count where that is larger. */
int64_t mp_clock_frames(int64_t nb_frames, int64_t duration, int rate_num, int rate_den, int64_t measured_frames);

/* The duration measurement of a Stinger's file (mp_media_measure_duration()
 * in media.c), packet by packet. No value is MP_CLOCK_NO_PTS
 * (AV_NOPTS_VALUE). */
#define MP_CLOCK_NO_PTS INT64_MIN

/* The timestamp of a packet: its pts, or its dts where it has no pts. */
int64_t mp_clock_packet_ts(int64_t pts, int64_t dts);

/* Where a packet at ts with the given duration ends, in its stream's time
 * base. A video packet without a duration (0 or less) lasts one frame,
 * frame_ticks (0 where the stream has no frame rate); no packet lasts less
 * than 0. */
int64_t mp_clock_packet_end(int64_t ts, int64_t duration, bool is_video, int64_t frame_ticks);

/* The end of the media so far (MP_CLOCK_NO_PTS before the first packet)
 * after a packet that ends at packet_end, both in microseconds: the later
 * of the two. */
int64_t mp_clock_measured_end(int64_t end, int64_t packet_end);

/* The measured duration once every packet is read: from the file's start
 * time to the end, both in microseconds. measured_duration where nothing
 * ended after the start. */
int64_t mp_clock_measured_duration(int64_t measured_duration, int64_t end, int64_t start);

/* The preload cache (cache.c). Its cached frames count from 0, like the
 * media time and seek positions. */

/* A seek position pos (in microseconds) as a cached frame timestamp: decoded
 * pts, in nanoseconds and scaled by the speed in percent. */
int64_t mp_clock_seek_ns(int64_t pos, int speed);

struct mp_clock_seek {
	/* The first cached frame at or after the position, else the last. */
	size_t index;
	/* When the frame after it is due: its timestamp, or for the last frame
	 * its own plus final_duration. */
	int64_t next_ts;
};

/* Where a seek to pos_ns lands in count (at least 1) cached frames. The
 * timestamp of frame i is the uint64_t at (const char *)timestamps + i *
 * stride: the timestamp field of the first frame, and the size of a frame. */
struct mp_clock_seek mp_clock_seek(const uint64_t *timestamps, size_t stride, size_t count, int64_t pos_ns,
				   int64_t final_duration);

/* next_ts after the cached frame at frame_ts is sent: moved by the distance
 * to the next frame (has_next, at next_frame_ts), or by final_duration after
 * the last one. */
int64_t mp_clock_next_ts(int64_t next_ts, bool has_next, uint64_t next_frame_ts, uint64_t frame_ts,
			 int64_t final_duration);

/* A decoded timestamp counted from the file's start time (start_ns, in the
 * decoded timestamps' units), 0 at the least. */
uint64_t mp_clock_cache_ts(uint64_t decoded, int64_t start_ns);

/* Which frames the media thread (media.c) and the preload cache's thread
 * (cache.c) send, and when the media has ended. */

/* Every stream the media has has a frame ready or has reached its end of
 * file: the thread can start, or go on, with the frames it has. */
bool mp_clock_ready(bool has_video, bool video_eof, bool video_ready, bool has_audio, bool audio_eof, bool audio_ready);

/* Every stream the media has has ended: none has a frame left (video_left,
 * audio_left). */
bool mp_clock_ended(bool has_video, bool video_left, bool has_audio, bool audio_left);

/* An exact seek decodes from the keyframe before its target but drops each
 * ready frame that ends (next_pts) at or before it. */
bool mp_clock_before_seek_target(bool frame_ready, int64_t next_pts, int64_t seek_target_ns);

/* Where a preloaded video frame goes. */
enum mp_clock_preload {
	MP_CLOCK_PRELOAD_NONE,
	/* the seek callback: the frame a seek stopped at */
	MP_CLOCK_PRELOAD_SEEK,
	/* the preload callback */
	MP_CLOCK_PRELOAD_FRAME,
};

/* The frame after a seek (seek_next_ts) goes to the seek callback where
 * there is one (has_seek_cb). Otherwise the frame goes to the preload
 * callback, unless the source asks for its preload frames itself
 * (request_preload). */
enum mp_clock_preload mp_clock_preload_target(bool seek_next_ts, bool has_seek_cb, bool request_preload);

#ifdef __cplusplus
}
#endif
