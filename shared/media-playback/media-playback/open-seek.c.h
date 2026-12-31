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

/* The open and the seek, moved out of media.c (#7691): the same code,
 * calling the media through struct mp_open_host and struct mp_seek_host.
 * The C backend and the reference build it; the hybrid build links
 * rust/obs-media-playback in its place. */

#include "build/media-playback-open-seek.pch.h"

bool mp_open_seek_open(const struct mp_open_host *h)
{
	void *o = h->opaque;
	struct mp_open_facts f = h->facts(o);

	if (f.has_format_name) {
		if (!h->find_format(o))
			h->log_no_format(o);
	}

	if (f.options.buffer_size)
		h->set_buffer_size(o);

	if (f.has_ffmpeg_options) {
		int ret = h->parse_options(o);
		if (ret)
			h->log_bad_options(o, ret);
	}

	/* Open and probe a context of its own: avformat_open_input() frees it
	 * and stores NULL when it fails, and the stream info fills it in place,
	 * while mp_media_get_duration() and mp_media_get_frames() read m->fmt on
	 * the caller's thread. It goes to m->fmt, under the mutex, once the
	 * stream info is in (#6496). */
	h->alloc_context(o);
	if (f.options.no_buffer) {
		h->set_no_buffer(o);
	}
	if (f.options.network) {
		if (f.options.live_probe)
			h->set_live_probe(o);
		h->set_network(o);
	}

	int ret = h->open_input(o);

	/* mp_media_play sets it under the mutex (#2101). */
	bool reconnecting = h->reconnecting(o);

	if (ret < 0) {
		if (!reconnecting)
			h->log_open_failed(o);
		return false;
	}

	if (!h->find_stream_info(o)) {
		h->log_no_stream_info(o);
		h->close_input(o);
		return false;
	}

	/* The readers on other threads get the header facts, never the
	 * context: reading packets changes it without the mutex (#6702). */
	h->publish(o);
	bool has_video = h->init_video(o);
	bool has_audio = h->init_audio(o);

	if (!has_video && !has_audio) {
		h->log_no_streams(o);
		return false;
	}

	if (f.measure_duration)
		h->measure_duration(o);
	return true;
}

void mp_open_seek_seek(const struct mp_seek_host *h, int64_t pos, bool exact)
{
	void *o = h->opaque;
	struct mp_seek_facts f = h->facts(o);
	struct mp_seek_plan plan = mp_seek_plan(f.has_duration, exact);

	if (f.is_local_file) {
		int ret = h->seek_frame(o, pos, plan.backward);
		if (ret < 0) {
			h->log_seek_failed(o, ret);
		}

		/* The demuxer reads from the new position, so the end of the
		 * file reached before the seek no longer applies. It is
		 * reached early when a stream has no more packets: an album
		 * cover (an attached picture) is a video stream with a single
		 * frame, so reading ahead for the next video frame reads to
		 * the end of the file at once. Without this, playback ended
		 * right after a seek and started over. */
		h->clear_eof(o);

		/* A backward seek lands on the keyframe at or before pos:
		 * decode from there and drop the frames before pos. */
		h->set_target(o, plan.exact && ret >= 0, pos);
	}

	if (f.has_video && f.is_local_file) {
		h->flush_video(o);
		h->clear_scaled(o);
		if (f.seek_next_ts && f.paused && f.has_preload_cb && h->prepare(o))
			h->preload(o);
	}
	if (f.has_audio && f.is_local_file)
		h->flush_audio(o);
}
