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

/* The loop of the preload cache's thread, moved out of cache.c (#7691): the
 * same code, calling the cache through struct mp_cache_host. The C backend
 * and the reference build it; the hybrid build links rust/obs-media-playback
 * in its place. */

#include "build/media-playback-cache-thread.pch.h"

static bool cache_thread_reset(const struct mp_cache_host *h, const struct mp_cache_facts *facts)
{
	void *o = h->opaque;
	int64_t offset = h->begin_restart(o);

	h->seek_to(o, 0);

	struct mp_control_reset pending = h->restart(o, offset);
	bool stopping = pending.stopping;
	bool active = pending.active;

	h->clear_pause(o);

	if (!active && facts->has_preload_cb)
		h->next_video(o, true);

	/* A Play after the stop flag was read above (Stop and Play on the
	 * same tick) starts playback again: the stop is superseded and must
	 * not be reported, or the source reports a playing media as ended
	 * (#7000). mp_cache_play() sets active under the mutex. */
	if (stopping)
		stopping = !h->stop_superseded(o);
	if (stopping && facts->has_stop_cb)
		h->report_stop(o);
	return true;
}

static bool cache_thread_eof(const struct mp_cache_host *h, const struct mp_cache_facts *facts)
{
	if (!h->ended(h->opaque))
		return false;

	h->end(h->opaque);

	cache_thread_reset(h, facts);
	return true;
}

/* As in media.c: playback that ends without looping keeps its last frame up
 * until libobs has shown it. The cache has already waited for that frame's
 * own duration when it gets here, but stopping clears the source (with
 * "Show nothing when playback ends"), which drops the frames libobs has not
 * shown yet. libobs shows a buffered async frame up to one frame interval
 * plus one output frame after it is output, so wait for that, and one more
 * output frame for jitter. */
static bool cache_thread_hold_last_frame(const struct mp_cache_host *h, const struct mp_cache_facts *facts)
{
	if (!h->reach_end(h->opaque))
		return false;

	bool looping = h->looping(h->opaque);
	if (looping || !facts->has_video)
		return false;

	h->hold(h->opaque);
	return true;
}

bool mp_cache_thread_run(const struct mp_cache_host *h)
{
	void *o = h->opaque;

	if (!h->decode(o)) {
		return false;
	}

	const struct mp_cache_facts facts = h->facts(o);

	for (;;) {
		bool is_active, pause;
		bool timeout = false;

		struct mp_cache_state state = h->state(o);
		is_active = state.active;
		pause = state.pause;

		if (!is_active || pause) {
			if (!h->wait(o))
				return false;
			if (pause)
				h->reset_ts(o);
		} else {
			timeout = h->sleep(o);
		}

		struct mp_control_turn turn = h->take(o);

		if (turn.action == MP_CONTROL_KILL) {
			break;
		}
		if (turn.action == MP_CONTROL_RESET) {
			cache_thread_reset(h, &facts);
			continue;
		}

		if (turn.action == MP_CONTROL_SEEK) {
			h->seek_next_ts(o);
			h->seek_to(o, turn.seek_pos);
			/* the seek frame is due now, not at the old next frame (#6564) */
			h->due_now(o);
			/* As in media.c, publish the seek frame only while paused. */
			if (turn.pause && facts.has_video && facts.has_seek_cb)
				h->next_video(o, true);
			continue;
		}

		if (turn.action == MP_CONTROL_RESET_TIME) {
			h->reset_ts(o);
			continue;
		}

		if (turn.action == MP_CONTROL_PAUSE)
			continue;

		if (turn.preload_frame && facts.has_video_frames)
			h->send_preload_frame(o);

		/* frames are ready */
		if (is_active && !timeout) {
			if (facts.has_video)
				h->next_video(o, false);
			if (facts.has_audio)
				h->next_audio(o);

			if (cache_thread_hold_last_frame(h, &facts))
				continue;
			if (cache_thread_eof(h, &facts))
				continue;

			h->advance(o);
		}
	}

	return true;
}
