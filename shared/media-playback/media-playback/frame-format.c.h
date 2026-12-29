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

/* The frame description of media.c, moved out of it (#7691): the same
 * code, with the FFmpeg values named by frame-format.h. The C backend and
 * the reference build it; the hybrid build links rust/obs-media-playback in
 * its place. */

#include "build/media-playback-frame-format.pch.h"

enum video_format mp_format_video(int av_format)
{
	switch (av_format) {
	case MP_AV_PIX_FMT_NONE:
		return VIDEO_FORMAT_NONE;
	case MP_AV_PIX_FMT_YUV420P:
		return VIDEO_FORMAT_I420;
	case MP_AV_PIX_FMT_YUYV422:
		return VIDEO_FORMAT_YUY2;
	case MP_AV_PIX_FMT_YUV422P:
		return VIDEO_FORMAT_I422;
	case MP_AV_PIX_FMT_YUV422P10LE:
		return VIDEO_FORMAT_I210;
	case MP_AV_PIX_FMT_YUV444P:
		return VIDEO_FORMAT_I444;
	case MP_AV_PIX_FMT_YUV444P12LE:
		return VIDEO_FORMAT_I412;
	case MP_AV_PIX_FMT_UYVY422:
		return VIDEO_FORMAT_UYVY;
	case MP_AV_PIX_FMT_YVYU422:
		return VIDEO_FORMAT_YVYU;
	case MP_AV_PIX_FMT_NV12:
		return VIDEO_FORMAT_NV12;
	case MP_AV_PIX_FMT_RGBA:
		return VIDEO_FORMAT_RGBA;
	case MP_AV_PIX_FMT_BGRA:
		return VIDEO_FORMAT_BGRA;
	case MP_AV_PIX_FMT_YUVA420P:
		return VIDEO_FORMAT_I40A;
	case MP_AV_PIX_FMT_YUV420P10LE:
		return VIDEO_FORMAT_I010;
	case MP_AV_PIX_FMT_YUVA422P:
		return VIDEO_FORMAT_I42A;
	case MP_AV_PIX_FMT_YUVA444P:
		return VIDEO_FORMAT_YUVA;
	case MP_AV_PIX_FMT_YUVA444P12LE:
		return VIDEO_FORMAT_YA2L;
	case MP_AV_PIX_FMT_BGR0:
		return VIDEO_FORMAT_BGRX;
	case MP_AV_PIX_FMT_P010LE:
		return VIDEO_FORMAT_P010;
	default:;
	}

	return VIDEO_FORMAT_NONE;
}

enum audio_format mp_format_audio(int av_format)
{
	switch (av_format) {
	case MP_AV_SAMPLE_FMT_U8:
		return AUDIO_FORMAT_U8BIT;
	case MP_AV_SAMPLE_FMT_S16:
		return AUDIO_FORMAT_16BIT;
	case MP_AV_SAMPLE_FMT_S32:
		return AUDIO_FORMAT_32BIT;
	case MP_AV_SAMPLE_FMT_FLT:
		return AUDIO_FORMAT_FLOAT;
	case MP_AV_SAMPLE_FMT_U8P:
		return AUDIO_FORMAT_U8BIT_PLANAR;
	case MP_AV_SAMPLE_FMT_S16P:
		return AUDIO_FORMAT_16BIT_PLANAR;
	case MP_AV_SAMPLE_FMT_S32P:
		return AUDIO_FORMAT_32BIT_PLANAR;
	case MP_AV_SAMPLE_FMT_FLTP:
		return AUDIO_FORMAT_FLOAT_PLANAR;
	default:;
	}

	return AUDIO_FORMAT_UNKNOWN;
}

enum speaker_layout mp_format_speakers(uint8_t channels)
{
	switch (channels) {
	case 0:
		return SPEAKERS_UNKNOWN;
	case 1:
		return SPEAKERS_MONO;
	case 2:
		return SPEAKERS_STEREO;
	case 3:
		return SPEAKERS_2POINT1;
	case 4:
		return SPEAKERS_4POINT0;
	case 5:
		return SPEAKERS_4POINT1;
	case 6:
		return SPEAKERS_5POINT1;
	case 8:
		return SPEAKERS_7POINT1;
	default:
		return SPEAKERS_UNKNOWN;
	}
}

enum video_colorspace mp_format_color_space(int av_space, int av_trc, int av_primaries)
{
	switch (av_space) {
	case MP_AVCOL_SPC_BT709:
		return (av_trc == MP_AVCOL_TRC_IEC61966_2_1) ? VIDEO_CS_SRGB : VIDEO_CS_709;
	case MP_AVCOL_SPC_FCC:
	case MP_AVCOL_SPC_BT470BG:
	case MP_AVCOL_SPC_SMPTE170M:
	case MP_AVCOL_SPC_SMPTE240M:
		return VIDEO_CS_601;
	case MP_AVCOL_SPC_BT2020_NCL:
		return (av_trc == MP_AVCOL_TRC_ARIB_STD_B67) ? VIDEO_CS_2100_HLG : VIDEO_CS_2100_PQ;
	default:
		return (av_primaries == MP_AVCOL_PRI_BT2020)
			       ? ((av_trc == MP_AVCOL_TRC_ARIB_STD_B67) ? VIDEO_CS_2100_HLG : VIDEO_CS_2100_PQ)
			       : VIDEO_CS_DEFAULT;
	}
}

enum video_range_type mp_format_color_range(enum video_range_type force_range, int av_range)
{
	if (force_range != VIDEO_RANGE_DEFAULT)
		return force_range;
	return av_range == MP_AVCOL_RANGE_JPEG ? VIDEO_RANGE_FULL : VIDEO_RANGE_DEFAULT;
}

enum video_trc mp_format_trc(int av_trc)
{
	switch (av_trc) {
	case MP_AVCOL_TRC_BT709:
	case MP_AVCOL_TRC_GAMMA22:
	case MP_AVCOL_TRC_GAMMA28:
	case MP_AVCOL_TRC_SMPTE170M:
	case MP_AVCOL_TRC_SMPTE240M:
	case MP_AVCOL_TRC_IEC61966_2_1:
		return VIDEO_TRC_SRGB;
	case MP_AVCOL_TRC_SMPTE2084:
		return VIDEO_TRC_PQ;
	case MP_AVCOL_TRC_ARIB_STD_B67:
		return VIDEO_TRC_HLG;
	default:
		return VIDEO_TRC_DEFAULT;
	}
}

bool mp_format_flipped(int linesize0, int linesize1)
{
	return linesize0 < 0 && linesize1 == 0;
}

uint32_t mp_format_audio_rate(int sample_rate, int speed)
{
	return (uint32_t)(sample_rate * speed / 100);
}

int mp_format_sws_colorspace(int av_space)
{
	switch (av_space) {
	case MP_AVCOL_SPC_BT709:
		return MP_SWS_CS_ITU709;
	case MP_AVCOL_SPC_FCC:
		return MP_SWS_CS_FCC;
	case MP_AVCOL_SPC_BT470BG:
		return MP_SWS_CS_ITU624;
	case MP_AVCOL_SPC_SMPTE170M:
		return MP_SWS_CS_SMPTE170M;
	case MP_AVCOL_SPC_SMPTE240M:
		return MP_SWS_CS_SMPTE240M;
	case MP_AVCOL_SPC_BT2020_NCL:
		return MP_SWS_CS_BT2020;
	default:
		break;
	}

	return MP_SWS_CS_ITU709;
}

int mp_format_sws_range(int av_range)
{
	return av_range == MP_AVCOL_RANGE_JPEG ? 1 : 0;
}

enum mp_format_scale mp_format_scale(int scale_format, struct mp_format_scale_src frame, bool has_scaler,
				     struct mp_format_scale_src scaler)
{
	if (scale_format == frame.format)
		return MP_FORMAT_SCALE_NONE;

	if (has_scaler && frame.format == scaler.format && frame.width == scaler.width &&
	    frame.height == scaler.height) {
		if (frame.space != scaler.space || frame.range != scaler.range)
			return MP_FORMAT_SCALE_COLOR;
		return MP_FORMAT_SCALE_KEEP;
	}

	return MP_FORMAT_SCALE_REBUILD;
}
