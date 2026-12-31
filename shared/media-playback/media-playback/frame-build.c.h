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

/* The frame build, moved out of media.c (#7691): the same code, calling the
 * media through struct mp_build_audio_host and struct mp_build_video_host.
 * The C backend and the reference build it; the hybrid build links
 * rust/obs-media-playback in its place. */

#include "build/media-playback-frame-build.pch.h"

static inline bool mp_build_can_play(const struct mp_build_clock *c, bool frame_ready, int64_t frame_pts)
{
	return mp_clock_can_play(c->full_decode, frame_ready, frame_pts, c->next_pts_ns);
}

static inline uint64_t mp_build_frame_ts(const struct mp_build_clock *c, int64_t frame_pts)
{
	return mp_clock_frame_ts(c->full_decode, frame_pts, c->base_ts, c->start_ts, c->play_sys_ts, c->base_sys_ts);
}

struct mp_build_planes mp_frame_build_planes(const struct mp_build_src_planes *src, size_t count, int height)
{
	struct mp_build_planes out = {0};

	out.flip = mp_format_flipped(src->linesize[0], src->linesize[1]);
	for (size_t i = 0; i < count; i++) {
		out.data[i] = src->data[i];
		out.linesize[i] = (uint32_t)abs(src->linesize[i]);
	}

	if (out.flip)
		out.data[0] -= out.linesize[0] * ((size_t)height - 1);
	return out;
}

void mp_frame_build_audio(const struct mp_build_audio_host *h)
{
	void *o = h->opaque;
	struct mp_build_audio_facts f = h->facts(o);
	struct mp_build_audio audio = {0};

	if (!mp_build_can_play(&f.clock, f.frame_ready, f.frame_pts))
		return;

	h->clear_ready(o);
	if (!f.has_cb)
		return;

	struct mp_build_audio_frame fr = h->frame(o);
	for (size_t i = 0; i < MAX_AV_PLANES; i++)
		audio.data[i] = fr.data[i];

	audio.samples_per_sec = mp_format_audio_rate(fr.sample_rate, f.speed);
	audio.speakers = mp_format_speakers((uint8_t)fr.channels);
	audio.format = mp_format_audio(fr.format);
	audio.frames = (uint32_t)fr.nb_samples;
	audio.timestamp = mp_build_frame_ts(&f.clock, f.frame_pts);

	if (audio.format == AUDIO_FORMAT_UNKNOWN)
		return;

	h->send(o, &audio);
}

void mp_frame_build_video(const struct mp_build_video_host *h, bool preload)
{
	void *o = h->opaque;
	struct mp_build_video_facts f = h->facts(o);
	struct mp_build_planes planes;
	enum video_format format = f.cur_format;
	enum video_format new_format;
	enum video_colorspace new_space;
	enum video_range_type new_range;

	if (!preload) {
		if (!mp_build_can_play(&f.clock, f.frame_ready, f.frame_pts))
			return;

		h->clear_ready(o);
		h->set_output(o, f.frame_pts - f.output_pts, f.frame_pts);

		if (!f.has_cb) {
			h->clear_scaled(o);
			return;
		}
	} else if (!f.frame_ready) {
		return;
	}

	struct mp_build_video_frame fr = h->frame(o);
	if (!fr.width || !fr.height) {
		if (!preload)
			h->clear_scaled(o);
		h->log_zero_size(o, fr.width, fr.height);
		return;
	}

	if (f.has_scaler) {
		if (!h->scale(o)) {
			if (!preload)
				h->clear_scaled(o);
			return;
		}
		if (!preload)
			h->clear_scaled(o);

		struct mp_build_src_planes scaled = h->scaled(o);
		planes = mp_frame_build_planes(&scaled, 4, fr.height);
		h->set_planes(o, &planes, 4);

	} else {
		if (!preload)
			h->clear_scaled(o);

		planes = mp_frame_build_planes(&fr.planes, MAX_AV_PLANES, fr.height);
		h->set_planes(o, &planes, MAX_AV_PLANES);
	}

	new_format = mp_format_video(f.scale_format);
	new_space = mp_format_color_space(fr.colorspace, fr.color_trc, fr.color_primaries);
	new_range = mp_format_color_range(f.force_range, fr.color_range);

	if (new_format != f.cur_format || new_space != f.cur_space || new_range != f.cur_range) {
		format = new_format;
		if (!h->set_color(o, new_format, new_space, new_range)) {
			h->clear_format(o);
			return;
		}
	}

	if (format == VIDEO_FORMAT_NONE)
		return;

	struct mp_build_fields fields = {
		.timestamp = mp_build_frame_ts(&f.clock, f.frame_pts),
		.width = (uint32_t)fr.width,
		.height = (uint32_t)fr.height,
		.max_luminance = f.max_luminance,
		.flip = planes.flip,
		.linear_alpha = f.is_linear_alpha,
		.trc = mp_format_trc(fr.color_trc),
	};
	h->set_fields(o, &fields);

	if (!f.is_local_file && !f.got_first_keyframe) {
		if (!h->is_keyframe(o))
			return;

		h->set_keyed(o);
	}

	if (preload) {
		switch (mp_clock_preload_target(f.seek_next_ts, f.has_seek_cb, f.request_preload)) {
		case MP_CLOCK_PRELOAD_SEEK:
			h->send(o, MP_BUILD_TARGET_SEEK);
			break;
		case MP_CLOCK_PRELOAD_FRAME:
			h->send(o, MP_BUILD_TARGET_PRELOAD);
			break;
		case MP_CLOCK_PRELOAD_NONE:
			break;
		}
	} else {
		h->send(o, MP_BUILD_TARGET_PLAY);
	}
}
