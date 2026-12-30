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

/* The playback clock of media.c, moved out of it unchanged (#7691). The C
 * backend and the reference build it; the hybrid build links
 * rust/obs-media-playback in its place. */

#include "build/media-playback-clock.pch.h"

/* maximum timestamp variance in nanoseconds */
#define MAX_TS_VAR 2000000000LL

/* longest the last frame is held when playback ends, in nanoseconds (the
 * same limit as the wait between two frames) */
#define MAX_HOLD_NS 3000000000LL

/* Further behind its clock than this, the thread of a local file does not
 * catch up (obs-rust/obs-studio#7602). In nanoseconds. */
#define MAX_LAG_NS 250000000LL

bool mp_clock_can_play(bool full_decode, bool frame_ready, int64_t frame_pts, int64_t next_pts_ns)
{
	if (full_decode)
		return frame_ready;
	return frame_ready && (frame_pts <= next_pts_ns || (frame_pts - next_pts_ns > MAX_TS_VAR));
}

uint64_t mp_clock_frame_ts(bool full_decode, int64_t frame_pts, int64_t base_ts, int64_t start_ts, int64_t play_sys_ts,
			   int64_t base_sys_ts)
{
	return full_decode ? (uint64_t)frame_pts
			   : (uint64_t)(base_ts + frame_pts - start_ts + play_sys_ts - base_sys_ts);
}

int64_t mp_clock_min_pts(bool video_ready, int64_t video_pts, bool audio_ready, int64_t audio_pts)
{
	int64_t min_next_ns = 0x7FFFFFFFFFFFFFFFLL;

	if (video_ready) {
		if (video_pts < min_next_ns)
			min_next_ns = video_pts;
	}
	if (audio_ready) {
		if (audio_pts < min_next_ns)
			min_next_ns = audio_pts;
	}

	return min_next_ns;
}

int64_t mp_clock_base_pts(bool has_video, int64_t video_next_pts, bool has_audio, int64_t audio_next_pts)
{
	int64_t base_ts = 0;

	if (has_video && video_next_pts > base_ts)
		base_ts = video_next_pts;
	if (has_audio && audio_next_pts > base_ts)
		base_ts = audio_next_pts;

	return base_ts;
}

uint64_t mp_clock_advance(int64_t min_next_ns, int64_t next_pts_ns, bool seek_next_ts)
{
	int64_t delta = min_next_ns - next_pts_ns;

	if (seek_next_ts) {
		delta = 0;
	} else {
#ifdef _DEBUG
		assert(delta >= 0);
#endif
		if (delta < 0)
			delta = 0;
		if (delta > 3000000000)
			delta = 0;
	}

	return (uint64_t)delta;
}

/* The thread fell behind its clock: a frame callback or the decoder was
 * slow, or the machine was busy. Catching up would send every frame it
 * missed at once, with timestamps long past. libobs's clock for the source's
 * video stops while no frame comes, so it showed them late, but it placed
 * their audio by its timestamps: picture and sound came apart by about the
 * stall. Instead, playback goes on from where it is with a timestamp jump of
 * more than MAX_TS_VAR, on which libobs re-anchors the source's video and
 * its audio, both at the time the jump arrives, as it does after a restart
 * or a seek. */
struct mp_clock_wait mp_clock_wait(bool is_local_file, uint64_t now, uint64_t next_ns, int64_t play_sys_ts)
{
	struct mp_clock_wait wait = {next_ns, play_sys_ts, 0, false};

	if (!next_ns) {
		wait.next_ns = now;
	} else {
		const uint64_t t = now;
		if (is_local_file && t > next_ns + (uint64_t)MAX_LAG_NS) {
			const int64_t lag = (int64_t)(t - next_ns);
			wait.play_sys_ts += lag + MAX_TS_VAR + MAX_LAG_NS;
			wait.next_ns = t;
		} else if (next_ns > t) {
			const uint32_t delta_ms = (uint32_t)((next_ns - t + 500000) / 1000000);
			if (delta_ms > 0) {
				static const uint32_t timeout_ms = 200;
				wait.timeout = delta_ms > timeout_ms;
				wait.wait_ms = wait.timeout ? timeout_ms : delta_ms;
			}
		}
	}

	return wait;
}

int64_t mp_clock_hold(int64_t base_pts, int64_t next_pts_ns, bool has_video, int64_t video_interval,
		      uint64_t frame_interval_ns)
{
	int64_t hold = base_pts - next_pts_ns;
	if (hold < 0 || hold > MAX_HOLD_NS)
		hold = 0;

	if (has_video) {
		int64_t interval = video_interval;
		if (interval < 0 || interval > MAX_HOLD_NS)
			interval = 0;
		hold += interval + 2 * (int64_t)frame_interval_ns;
	}

	return hold;
}

int64_t mp_clock_loop_base(int64_t base_ts, int64_t next_ts, int64_t start_ts)
{
	/* The time stamps sent so far are counted from start_ts, so they end
	 * at base_ts + next_ts - start_ts: go on from there. Adding next_ts
	 * alone started every loop late by the start time of the file (the
	 * decoder delay of an .mp3, or more). start_ts is INT64_MAX when no
	 * frame was ready. */
	int64_t played_from = start_ts <= next_ts ? start_ts : 0;

	return base_ts + (next_ts - played_from);
}

uint64_t mp_clock_shift(uint64_t next_ns, int64_t offset)
{
	if (next_ns)
		next_ns += (uint64_t)offset;
	return next_ns;
}

/* In milliseconds of the media, counted from the file's start time like the
 * duration and seeks: the decoded timestamps of an MPEG-TS file can start
 * anywhere. */
int64_t mp_clock_position_ms(int64_t base_pts, int speed, int64_t start_time)
{
	int64_t t = base_pts * (int64_t)speed / 100000000LL - start_time / 1000;
	return t > 0 ? t : 0;
}

/* The duration and frame count of mp_media_get_duration() and
 * mp_media_get_frames() (media.c.h), moved out of it unchanged; durations
 * are in AV_TIME_BASE units (microseconds). */

int64_t mp_clock_duration(int64_t header_duration, int64_t measured_duration)
{
	return measured_duration > header_duration ? measured_duration : header_duration;
}

int64_t mp_clock_frames(int64_t nb_frames, int64_t duration, int rate_num, int rate_den, int64_t measured_frames)
{
	int64_t frames;

	if (nb_frames > 0)
		frames = nb_frames;
	else
		frames = (int64_t)ceil((double)duration / 1000000.0 * (double)rate_num / (double)rate_den);

	return frames > measured_frames ? frames : measured_frames;
}

/* The preload cache (cache.c.h), moved out of it unchanged. */

int64_t mp_clock_seek_ns(int64_t pos, int speed)
{
	/* pos is in microseconds; the cached frames' timestamps are decoded
	 * pts, in nanoseconds and scaled by the speed */
	return speed > 0 ? pos * 1000 * 100 / speed : pos * 1000;
}

static inline uint64_t mp_clock_seek_ts(const uint64_t *timestamps, size_t stride, size_t i)
{
	return *(const uint64_t *)((const uint8_t *)timestamps + i * stride);
}

struct mp_clock_seek mp_clock_seek(const uint64_t *timestamps, size_t stride, size_t count, int64_t pos_ns,
				   int64_t final_duration)
{
	struct mp_clock_seek seek = {0, 0};
	uint64_t ts = 0;

	for (size_t i = 0; i < count; i++) {
		ts = mp_clock_seek_ts(timestamps, stride, i);
		seek.index = i;
		if ((int64_t)ts >= pos_ns) {
			break;
		}
	}

	size_t next_idx = seek.index + 1;
	if (next_idx == count) {
		seek.next_ts = (int64_t)ts + final_duration;
	} else {
		seek.next_ts = (int64_t)mp_clock_seek_ts(timestamps, stride, next_idx);
	}

	return seek;
}

int64_t mp_clock_next_ts(int64_t next_ts, bool has_next, uint64_t next_frame_ts, uint64_t frame_ts,
			 int64_t final_duration)
{
	int64_t offset;
	if (has_next) {
		offset = (int64_t)(next_frame_ts - frame_ts);
	} else {
		offset = final_duration;
	}

	return next_ts + offset;
}

int64_t mp_clock_packet_ts(int64_t pts, int64_t dts)
{
	return pts != MP_CLOCK_NO_PTS ? pts : dts;
}

int64_t mp_clock_packet_end(int64_t ts, int64_t duration, bool is_video, int64_t frame_ticks)
{
	if (is_video && duration <= 0)
		duration = frame_ticks;
	if (duration < 0)
		duration = 0;

	return ts + duration;
}

int64_t mp_clock_measured_end(int64_t end, int64_t packet_end)
{
	if (end == MP_CLOCK_NO_PTS || packet_end > end)
		return packet_end;
	return end;
}

int64_t mp_clock_measured_duration(int64_t measured_duration, int64_t end, int64_t start)
{
	if (end != MP_CLOCK_NO_PTS && end > start)
		return end - start;
	return measured_duration;
}

/* The decoded timestamps count from the file's start time, which can be
 * anywhere (MPEG-TS); the cached frames count from 0 like the media time and
 * seek positions. */
uint64_t mp_clock_cache_ts(uint64_t decoded, int64_t start_ns)
{
	return (int64_t)decoded > start_ns ? decoded - (uint64_t)start_ns : 0;
}

bool mp_clock_ready(bool has_video, bool video_eof, bool video_ready, bool has_audio, bool audio_eof, bool audio_ready)
{
	if (has_audio && !audio_eof && !audio_ready)
		return false;
	if (has_video && !video_eof && !video_ready)
		return false;
	return true;
}

bool mp_clock_ended(bool has_video, bool video_left, bool has_audio, bool audio_left)
{
	bool v_ended = !has_video || !video_left;
	bool a_ended = !has_audio || !audio_left;

	return v_ended && a_ended;
}

/* A seek starts decoding at the keyframe before the seek position; the
 * frames before the position are decoded (later frames need them) but not
 * shown or played. */
bool mp_clock_before_seek_target(bool frame_ready, int64_t next_pts, int64_t seek_target_ns)
{
	return frame_ready && next_pts <= seek_target_ns;
}

enum mp_clock_preload mp_clock_preload_target(bool seek_next_ts, bool has_seek_cb, bool request_preload)
{
	if (seek_next_ts && has_seek_cb)
		return MP_CLOCK_PRELOAD_SEEK;
	if (!request_preload)
		return MP_CLOCK_PRELOAD_FRAME;
	return MP_CLOCK_PRELOAD_NONE;
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef MAX_TS_VAR
#undef MAX_HOLD_NS
#undef MAX_LAG_NS
