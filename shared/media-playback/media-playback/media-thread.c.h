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

/* The loop of the media thread, moved out of media.c (#7691): the same code,
 * calling the media through struct mp_media_host. The C backend and the
 * reference build it; the hybrid build links rust/obs-media-playback in its
 * place. */

#include "build/media-playback-media-thread.pch.h"

static bool media_thread_reset(const struct mp_media_host *h, const struct mp_media_facts *facts)
{
	void *o = h->opaque;
	int64_t offset = h->begin_reset(o);

	h->seek_to(o, facts->start_time, false);

	struct mp_control_reset pending = h->take_reset(o);
	bool stopping = pending.stopping;
	bool active = pending.active;

	if (!h->prepare(o))
		return false;

	h->restart_clock(o, active, offset);

	h->clear_pause(o);

	if (!active && facts->is_local_file && facts->has_preload_cb)
		h->next_video(o, true);

	/* A Play since the stop was taken above supersedes it (#7000).
	 * mp_media_play() sets active under the mutex. */
	if (stopping)
		stopping = !h->stop_superseded(o);
	if (stopping && facts->has_stop_cb)
		h->report_stop(o);
	return true;
}

static bool media_thread_eof(const struct mp_media_host *h, const struct mp_media_facts *facts)
{
	bool eof = h->ended(h->opaque);

	if (eof) {
		h->end(h->opaque);

		media_thread_reset(h, facts);
	}

	return eof;
}

/* Playback that ends without looping keeps its last frame for that frame's
 * duration before it stops, as looping playback does before it starts over.
 * Stopping also clears the source (with "Show nothing when playback ends"),
 * which drops the frames libobs has not shown yet. libobs shows a buffered
 * async frame up to one frame interval plus one output frame after it is
 * output, so wait for that as well, and one more output frame for jitter. */
static bool media_thread_hold_last_frame(const struct mp_media_host *h)
{
	void *o = h->opaque;

	if (!h->ended(o)) {
		h->set_held(o, false);
		return false;
	}
	if (h->held(o))
		return false;
	h->set_held(o, true);

	if (h->looping(o))
		return false;

	return h->hold(o);
}

bool mp_media_thread_reset(const struct mp_media_host *h)
{
	const struct mp_media_facts facts = h->facts(h->opaque);
	return media_thread_reset(h, &facts);
}

bool mp_media_thread_eof(const struct mp_media_host *h)
{
	const struct mp_media_facts facts = h->facts(h->opaque);
	return media_thread_eof(h, &facts);
}

bool mp_media_thread_run(const struct mp_media_host *h)
{
	void *o = h->opaque;
	const struct mp_media_facts facts = h->facts(o);

	if (!media_thread_reset(h, &facts)) {
		return false;
	}

	for (;;) {
		bool is_active, pause;
		bool timeout = false;

		struct mp_media_state state = h->state(o);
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
			media_thread_reset(h, &facts);
			continue;
		}

		if (turn.action == MP_CONTROL_SEEK) {
			h->seek_next_ts(o);
			/* seek_pos is a time of the media; the demuxer's
			 * timestamps count from the file's start time */
			h->seek_to(o, facts.start_time + turn.seek_pos, true);
			/* the seek frame is due now, not at the old next frame (#6564) */
			h->due_now(o);
			continue;
		}

		if (turn.action == MP_CONTROL_RESET_TIME) {
			h->reset_ts(o);
			continue;
		}

		if (turn.action == MP_CONTROL_PAUSE)
			continue;

		/* see note in mp_media_prepare_frames() for context on the
		 * pointer check */
		if (turn.preload_frame && h->preload_ready(o) && !is_active) {
			h->send_preload_frame(o);
		}

		/* frames are ready */
		if (is_active && !timeout) {
			if (facts.has_video)
				h->next_video(o, false);
			if (facts.has_audio)
				h->next_audio(o);

			if (!h->prepare(o))
				return false;
			if (media_thread_hold_last_frame(h))
				continue;
			if (media_thread_eof(h, &facts))
				continue;

			h->advance(o);
		}
	}

	return true;
}
