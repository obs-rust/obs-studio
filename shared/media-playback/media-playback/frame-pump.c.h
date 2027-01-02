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

/* The frame pump, moved out of media.c and cache.c (#7691): the same code,
 * calling the media through struct mp_frame_host and struct
 * mp_frame_decode_host. The C backend and the reference build it; the
 * hybrid build links rust/obs-media-playback in its place. */

#include "build/media-playback-frame-pump.pch.h"

bool mp_frame_pump_prepare(const struct mp_frame_host *h)
{
	void *o = h->opaque;
	const struct mp_frame_facts facts = h->facts(o);
	bool actively_seeking = h->seeking_paused(o);

	while (!h->ready(o)) {
		if (!h->eof(o)) {
			enum mp_frame_packet ret = h->next_packet(o);
			if (ret == MP_FRAME_PACKET_END) {
				if (!actively_seeking) {
					h->set_eof(o);
				} else {
					break;
				}
			} else if (ret == MP_FRAME_PACKET_ERROR) {
				return false;
			}
		}

		/* kind of a cheap fix, but because a stinger might be
		 * interrupted and restart playback, the request_preload signal
		 * might happen when the current frame is invalid, so clear out
		 * these pointers to signify they're not valid. (the obsframe
		 * structure is only used in the media thread, so this isn't a
		 * threading issue) */
		h->clear_frame(o);

		if (facts.has_video) {
			if (!h->video_ready(o))
				h->clear_scaled(o);
			if (!h->decode_video(o))
				return false;
		}
		if (facts.has_audio && !h->decode_audio(o))
			return false;

		if (h->seek_exact(o)) {
			if (facts.has_video)
				h->drop_video(o);
			if (facts.has_audio)
				h->drop_audio(o);
		}
	}

	if (h->ready(o))
		h->clear_seek_exact(o);

	if (facts.has_video && h->video_ready(o)) {
		if (!h->check_scaling(o))
			return false;
		/* Run software pixel-format conversion before the inter-frame sleep
		 * so waking at the presentation deadline delivers the frame directly (#6564). */
		if (h->scale_pending(o) && facts.has_video_cb && (facts.is_local_file || h->keyed(o))) {
			h->scale(o);
		}
	}

	return true;
}

int64_t mp_frame_pump_decoded_end(struct mp_frame_end video, struct mp_frame_end audio)
{
	int64_t end_ns = 0;
	if (video.present)
		end_ns = video.timestamp + video.duration;
	if (audio.present) {
		int64_t a_end_ns = audio.timestamp + audio.duration;
		if (a_end_ns > end_ns)
			end_ns = a_end_ns;
	}
	return end_ns / 1000;
}

bool mp_frame_pump_decode_all(const struct mp_frame_decode_host *h)
{
	void *o = h->opaque;
	const struct mp_frame_facts facts = h->facts(o);
	bool success = false;

	h->begin(o);

	h->reset(o);

	while (!h->eof(o)) {
		if (facts.has_video)
			h->next_video(o);
		if (facts.has_audio)
			h->next_audio(o);

		if (!h->prepare(o))
			goto fail;
	}

	success = true;

	/* The header's duration can be shorter than the file or missing; a
	 * Stinger times its transition with it, so use what was decoded where
	 * that is longer. */
	struct mp_frame_end video = h->last_video(o);
	struct mp_frame_end audio = h->last_audio(o);
	h->raise_duration(o, mp_frame_pump_decoded_end(video, audio));

fail:
	h->free(o);
	return success;
}
