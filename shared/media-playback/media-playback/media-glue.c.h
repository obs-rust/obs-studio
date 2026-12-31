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

/* The FFmpeg glue's order, moved out of media.c (#7691): the same code,
 * calling the media through struct mp_packet_host, struct mp_scale_host,
 * struct mp_measure_host and struct mp_interrupt_host. The C backend and
 * the reference build it; the hybrid build links rust/obs-media-playback in
 * its place. */

#include "build/media-playback-media-glue.pch.h"

int mp_glue_next_packet(const struct mp_packet_host *h)
{
	void *o = h->opaque;

	if (!h->pool_take(o))
		h->alloc(o);

	int ret = h->read(o);
	if (ret < 0) {
		if (ret != MP_AVERROR_EOF && ret != MP_AVERROR_EXIT)
			h->log_read_failed(o, ret);
		/* Back to the pool: it was taken (or allocated) above, and a failed
		 * read (timeout, EOF, abort) leaves it unused. */
		h->pool_put(o);
		return ret;
	}

	struct mp_packet_streams s = h->streams(o);
	struct mp_packet_read pkt = h->packet(o);
	bool audio = s.has_audio && pkt.stream_index == s.audio_index;
	bool video = !audio && s.has_video && pkt.stream_index == s.video_index;

	if ((audio || video) && pkt.size) {
		if (audio)
			h->push_audio(o);
		else
			h->push_video(o);
	} else {
		h->pool_put(o);
	}

	return ret;
}

static bool mp_glue_init_scaling(const struct mp_scale_host *h, const struct mp_format_scale_src *frame)
{
	void *o = h->opaque;

	if (!h->get_scaler(o)) {
		h->log_no_scaler(o);
		return false;
	}

	h->set_details(o, frame->space, frame->range);

	if (!h->alloc_picture(o)) {
		h->log_no_picture(o);
		h->free_scaler(o);
		return false;
	}

	h->keep_source(o, frame);
	return true;
}

/* The size, pixel format and colour details of a stream can change from
 * one frame to the next (adaptive streams, files assembled from parts), so
 * check every frame against the scaler and rebuild it, or drop it once the
 * frames no longer need conversion. */
bool mp_glue_check_scaling(const struct mp_scale_host *h)
{
	void *o = h->opaque;
	struct mp_scale_facts f = h->facts(o);

	switch (mp_format_scale(f.scale_format, f.frame, f.has_scaler, f.scaler)) {
	case MP_FORMAT_SCALE_NONE:
		if (f.has_scaler)
			h->free_scaler(o);
		return true;
	case MP_FORMAT_SCALE_KEEP:
		return true;
	case MP_FORMAT_SCALE_COLOR:
		h->set_details(o, f.frame.space, f.frame.range);
		h->keep_color(o, f.frame.space, f.frame.range);
		return true;
	case MP_FORMAT_SCALE_REBUILD:
	default:
		break;
	}

	h->free_scaler(o);
	return mp_glue_init_scaling(h, &f.frame);
}

/* A file can hold more than its header says: the duration in the header
 * can be too short (some editors write AVI files like that) or missing
 * (Matroska or WebM written to a pipe or by a live recorder). A Stinger
 * times its transition with the duration, so for it, measure the duration
 * up to the end of the file's last audio or video packet, and count the
 * video packets. This only demuxes (it does not decode), and stops after
 * MP_MAX_MEASURE_BYTES. */
void mp_glue_measure_duration(const struct mp_measure_host *h)
{
	void *o = h->opaque;
	struct mp_measure_facts f = h->facts(o);
	int64_t end = MP_CLOCK_NO_PTS;
	int64_t frames = 0;

	if (!h->open(o))
		return;

	bool pkt = h->alloc_packet(o);
	while (pkt && h->read(o)) {
		struct mp_measure_packet p = h->packet(o);
		int idx = p.stream_index;
		int64_t ts = mp_clock_packet_ts(p.pts, p.dts);

		if ((idx == f.video_index || idx == f.audio_index) && idx < p.nb_streams && ts != MP_CLOCK_NO_PTS) {
			bool is_video = idx == f.video_index;
			int64_t frame_ticks = 0;

			if (is_video) {
				frames++;
				if (f.rate_num > 0 && f.rate_den > 0)
					frame_ticks = h->frame_ticks(o, idx);
			}

			int64_t pkt_end = mp_clock_packet_end(ts, p.duration, is_video, frame_ticks);
			end = mp_clock_measured_end(end, h->to_us(o, idx, pkt_end));
		}

		h->unref(o);
		if (h->position(o) > MP_MAX_MEASURE_BYTES)
			break;
	}
	h->close(o);

	int64_t measured = h->lock_measured(o);
	h->store_unlock(o, mp_clock_measured_duration(measured, end, f.start_time), frames);
}

int mp_glue_interrupt(const struct mp_interrupt_host *h)
{
	void *o = h->opaque;
	bool stop = false;
	uint64_t ts = h->now(o);

	if ((ts - h->last_poll(o)) > 20000000) {
		stop = h->interrupted(o);
		h->set_last_poll(o, ts);
	}

	return stop;
}
