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

/* The playback cursor of the preload cache's thread, moved out of cache.c
 * (#7691): the same code, on the fields cache.c keeps in a struct
 * mp_cache_cursor view. The C backend and the reference build it; the hybrid
 * build links rust/obs-media-playback in its place. */

#include "build/media-playback-cursor.pch.h"

#define v_eof(cur, f) ((cur)->cur_v_idx == (f)->v_count)
#define a_eof(cur, f) ((cur)->cur_a_idx == (f)->a_count)

static inline uint64_t cursor_v_ts(const struct mp_cache_frames *f, size_t i)
{
	return *(const uint64_t *)((const char *)f->v_timestamps + i * f->v_stride);
}

static inline uint64_t cursor_a_ts(const struct mp_cache_frames *f, size_t i)
{
	return *(const uint64_t *)((const char *)f->a_timestamps + i * f->a_stride);
}

static inline int64_t cursor_next_min_pts(const struct mp_cache_cursor *cur, const struct mp_cache_frames *f)
{
	return mp_clock_min_pts(f->has_video && !v_eof(cur, f), cur->next_v_ts, f->has_audio && !a_eof(cur, f),
				cur->next_a_ts);
}

static inline int64_t cursor_base_pts(const struct mp_cache_cursor *cur, const struct mp_cache_frames *f)
{
	return mp_clock_base_pts(f->has_video, cur->next_v_ts, f->has_audio, cur->next_a_ts);
}

bool mp_cache_cursor_seek(struct mp_cache_cursor *cur, const struct mp_cache_frames *f, int64_t pos,
			  int64_t media_duration, int speed)
{
	size_t new_v_idx = 0;
	size_t new_a_idx = 0;

	if (pos > media_duration)
		return false;

	int64_t pos_ns = mp_clock_seek_ns(pos, speed);

	if (f->has_video && f->v_count) {
		struct mp_clock_seek seek =
			mp_clock_seek(f->v_timestamps, f->v_stride, f->v_count, pos_ns, cur->final_v_duration);
		new_v_idx = seek.index;
		cur->next_v_ts = seek.next_ts;
	}
	if (f->has_audio && f->a_count) {
		struct mp_clock_seek seek =
			mp_clock_seek(f->a_timestamps, f->a_stride, f->a_count, pos_ns, cur->final_a_duration);
		new_a_idx = seek.index;
		cur->next_a_ts = seek.next_ts;
	}

	cur->cur_v_idx = cur->next_v_idx = new_v_idx;
	cur->cur_a_idx = cur->next_a_idx = new_a_idx;
	return true;
}

static inline uint64_t cursor_frame_ts(const struct mp_cache_cursor *cur, uint64_t timestamp, int64_t base_sys_ts)
{
	return mp_clock_frame_ts(false, (int64_t)timestamp, cur->base_ts, cur->start_ts, cur->play_sys_ts, base_sys_ts);
}

struct mp_cache_next mp_cache_cursor_next_video(struct mp_cache_cursor *cur, const struct mp_cache_frames *f,
						bool preload, bool has_seek_cb, bool request_preload,
						int64_t base_sys_ts)
{
	struct mp_cache_next next = {MP_CACHE_SEND_NONE, 0, 0};
	bool can_play = mp_clock_can_play(false, !v_eof(cur, f), cur->next_v_ts, cur->next_pts_ns);

	/* eof check */
	if (cur->next_v_idx == f->v_count) {
		if (can_play)
			cur->cur_v_idx = cur->next_v_idx;
		return next;
	}

	next.index = cur->next_v_idx;
	next.timestamp = cursor_frame_ts(cur, cursor_v_ts(f, cur->next_v_idx), base_sys_ts);

	if (!preload) {
		if (can_play)
			next.send = MP_CACHE_SEND_FRAME;
		return next;
	}

	switch (mp_clock_preload_target(cur->seek_next_ts, has_seek_cb, request_preload)) {
	case MP_CLOCK_PRELOAD_SEEK:
		next.send = MP_CACHE_SEND_SEEK;
		break;
	case MP_CLOCK_PRELOAD_FRAME:
		next.send = MP_CACHE_SEND_PRELOAD;
		break;
	case MP_CLOCK_PRELOAD_NONE:
		break;
	}
	return next;
}

void mp_cache_cursor_video_sent(struct mp_cache_cursor *cur, const struct mp_cache_frames *f)
{
	uint64_t frame_ts = cursor_v_ts(f, cur->next_v_idx);

	if (cur->cur_v_idx < cur->next_v_idx)
		++cur->cur_v_idx;
	++cur->next_v_idx;

	bool has_next = cur->next_v_idx < f->v_count;
	uint64_t next_ts = has_next ? cursor_v_ts(f, cur->next_v_idx) : 0;

	cur->next_v_ts = mp_clock_next_ts(cur->next_v_ts, has_next, next_ts, frame_ts, cur->final_v_duration);
}

struct mp_cache_next mp_cache_cursor_next_audio(struct mp_cache_cursor *cur, const struct mp_cache_frames *f,
						int64_t base_sys_ts)
{
	struct mp_cache_next next = {MP_CACHE_SEND_NONE, 0, 0};
	bool can_play = mp_clock_can_play(false, !a_eof(cur, f), cur->next_a_ts, cur->next_pts_ns);

	/* eof check */
	if (cur->next_a_idx == f->a_count) {
		if (can_play)
			cur->cur_a_idx = cur->next_a_idx;
		return next;
	}

	if (!can_play)
		return next;

	next.send = MP_CACHE_SEND_FRAME;
	next.index = cur->next_a_idx;
	next.timestamp = cursor_frame_ts(cur, cursor_a_ts(f, cur->next_a_idx), base_sys_ts);
	return next;
}

void mp_cache_cursor_audio_sent(struct mp_cache_cursor *cur, const struct mp_cache_frames *f)
{
	uint64_t frame_ts = cursor_a_ts(f, cur->next_a_idx);

	if (cur->cur_a_idx < cur->next_a_idx)
		++cur->cur_a_idx;
	++cur->next_a_idx;

	bool has_next = cur->next_a_idx < f->a_count;
	uint64_t next_ts = has_next ? cursor_a_ts(f, cur->next_a_idx) : 0;

	cur->next_a_ts = mp_clock_next_ts(cur->next_a_ts, has_next, next_ts, frame_ts, cur->final_a_duration);
}

void mp_cache_cursor_reset_ts(struct mp_cache_cursor *cur, const struct mp_cache_frames *f, uint64_t now)
{
	cur->base_ts += cursor_base_pts(cur, f);
	cur->play_sys_ts = (int64_t)now;
	cur->start_ts = cur->next_pts_ns = cursor_next_min_pts(cur, f);
	cur->next_ns = 0;
}

int64_t mp_cache_cursor_begin_restart(struct mp_cache_cursor *cur, const struct mp_cache_frames *f)
{
	int64_t next_ts = cursor_base_pts(cur, f);
	int64_t offset = next_ts - cur->next_pts_ns;

	cur->eof = false;
	cur->base_ts += next_ts;
	cur->seek_next_ts = false;
	return offset;
}

void mp_cache_cursor_restart(struct mp_cache_cursor *cur, const struct mp_cache_frames *f, bool active, int64_t offset,
			     uint64_t now)
{
	/* A stream whose decoder opened can still decode to no frames (an
	 * audio track with no packets): it stays at its end.
	 *
	 * The next timestamps are those of frame 0, the frame that plays next,
	 * as before the first play: sending it moves them on to frame 1. Frame
	 * 1's here put every later pass one frame ahead, in the time reported
	 * and in the next loop's base, which left a frame-long gap in the
	 * timestamps at each loop (#8337). */
	if (f->has_video && f->v_count) {
		cur->cur_v_idx = cur->next_v_idx = 0;
		cur->next_v_ts = (int64_t)cursor_v_ts(f, 0);
	}
	if (f->has_audio && f->a_count) {
		cur->cur_a_idx = cur->next_a_idx = 0;
		cur->next_a_ts = (int64_t)cursor_a_ts(f, 0);
	}

	if (active) {
		if (!cur->play_sys_ts)
			cur->play_sys_ts = (int64_t)now;
		cur->start_ts = cur->next_pts_ns = cursor_next_min_pts(cur, f);
		cur->next_ns = mp_clock_shift(cur->next_ns, offset);
	} else {
		cur->start_ts = cur->next_pts_ns = cursor_next_min_pts(cur, f);
		cur->play_sys_ts = (int64_t)now;
		cur->next_ns = 0;
	}
}

void mp_cache_cursor_advance(struct mp_cache_cursor *cur, const struct mp_cache_frames *f)
{
	int64_t min_next_ns = cursor_next_min_pts(cur, f);

	cur->next_ns += mp_clock_advance(min_next_ns, cur->next_pts_ns, cur->seek_next_ts);
	cur->seek_next_ts = false;
	cur->next_pts_ns = min_next_ns;
}

bool mp_cache_cursor_ended(const struct mp_cache_cursor *cur, const struct mp_cache_frames *f)
{
	return mp_clock_ended(f->has_video, !v_eof(cur, f), f->has_audio, !a_eof(cur, f));
}

bool mp_cache_cursor_reach_end(struct mp_cache_cursor *cur, const struct mp_cache_frames *f)
{
	if (!mp_cache_cursor_ended(cur, f)) {
		cur->last_frame_held = false;
		return false;
	}
	if (cur->last_frame_held)
		return false;
	cur->last_frame_held = true;
	return true;
}

void mp_cache_cursor_hold(struct mp_cache_cursor *cur, uint64_t frame_interval_ns)
{
	/* The cache has already waited for the last frame's own duration, so no
	 * span is left before it: only the video interval and the output frames
	 * count. */
	cur->next_ns += (uint64_t)mp_clock_hold(0, 0, true, cur->final_v_duration, frame_interval_ns);
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef v_eof
#undef a_eof
