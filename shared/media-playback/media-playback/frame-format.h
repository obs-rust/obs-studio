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

/* The frame description of the media thread (media.c): what a decoded
 * FFmpeg frame's format, color values, line sizes and sample rate become in
 * the obs_source_frame and obs_source_audio it sends, and what its scaler
 * does for each frame. Plain values in and out: the thread, the swscale
 * calls, the color matrix and FFmpeg stay in media.c.
 * The hybrid build links the Rust port (rust/obs-media-playback, #7691); the
 * C backend compiles frame-format.c.
 *
 * The FFmpeg values are named by the MP_AV_* and MP_SWS_* constants below, so neither the
 * port nor the test oracle needs the FFmpeg headers. media.c checks each one
 * against FFmpeg's at compile time. */

#pragma once

#include <stdbool.h>
#include <stdint.h>

#include <media-io/audio-io.h>
#include <media-io/video-io.h>

#ifdef __cplusplus
extern "C" {
#endif

/* enum AVPixelFormat */
#define MP_AV_PIX_FMT_NONE -1
#define MP_AV_PIX_FMT_YUV420P 0
#define MP_AV_PIX_FMT_YUYV422 1
#define MP_AV_PIX_FMT_YUV422P 4
#define MP_AV_PIX_FMT_YUV444P 5
#define MP_AV_PIX_FMT_UYVY422 15
#define MP_AV_PIX_FMT_NV12 23
#define MP_AV_PIX_FMT_RGBA 26
#define MP_AV_PIX_FMT_BGRA 28
#define MP_AV_PIX_FMT_YUVA420P 33
#define MP_AV_PIX_FMT_YUV420P10LE 62
#define MP_AV_PIX_FMT_YUV422P10LE 64
#define MP_AV_PIX_FMT_YUVA422P 78
#define MP_AV_PIX_FMT_YUVA444P 79
#define MP_AV_PIX_FMT_YVYU422 108
#define MP_AV_PIX_FMT_BGR0 121
#define MP_AV_PIX_FMT_YUV444P12LE 131
#define MP_AV_PIX_FMT_P010LE 158
#define MP_AV_PIX_FMT_YUVA444P12LE 187

/* enum AVSampleFormat */
#define MP_AV_SAMPLE_FMT_U8 0
#define MP_AV_SAMPLE_FMT_S16 1
#define MP_AV_SAMPLE_FMT_S32 2
#define MP_AV_SAMPLE_FMT_FLT 3
#define MP_AV_SAMPLE_FMT_U8P 5
#define MP_AV_SAMPLE_FMT_S16P 6
#define MP_AV_SAMPLE_FMT_S32P 7
#define MP_AV_SAMPLE_FMT_FLTP 8

/* enum AVColorSpace */
#define MP_AVCOL_SPC_BT709 1
#define MP_AVCOL_SPC_FCC 4
#define MP_AVCOL_SPC_BT470BG 5
#define MP_AVCOL_SPC_SMPTE170M 6
#define MP_AVCOL_SPC_SMPTE240M 7
#define MP_AVCOL_SPC_BT2020_NCL 9

/* enum AVColorTransferCharacteristic */
#define MP_AVCOL_TRC_BT709 1
#define MP_AVCOL_TRC_GAMMA22 4
#define MP_AVCOL_TRC_GAMMA28 5
#define MP_AVCOL_TRC_SMPTE170M 6
#define MP_AVCOL_TRC_SMPTE240M 7
#define MP_AVCOL_TRC_IEC61966_2_1 13
#define MP_AVCOL_TRC_SMPTE2084 16
#define MP_AVCOL_TRC_ARIB_STD_B67 18

/* enum AVColorPrimaries */
#define MP_AVCOL_PRI_BT2020 9

/* enum AVColorRange */
#define MP_AVCOL_RANGE_JPEG 2

/* The SWS_CS_* color spaces of libswscale/swscale.h */
#define MP_SWS_CS_ITU709 1
#define MP_SWS_CS_FCC 4
#define MP_SWS_CS_ITU624 5
#define MP_SWS_CS_SMPTE170M 5
#define MP_SWS_CS_SMPTE240M 7
#define MP_SWS_CS_BT2020 9

/* The OBS format of an AVPixelFormat, VIDEO_FORMAT_NONE for one OBS does not
 * take. */
enum video_format mp_format_video(int av_format);

/* The OBS format of an AVSampleFormat, AUDIO_FORMAT_UNKNOWN for one OBS does
 * not take. */
enum audio_format mp_format_audio(int av_format);

/* The OBS layout for a channel count, SPEAKERS_UNKNOWN for 7 and over 8. */
enum speaker_layout mp_format_speakers(uint8_t channels);

/* The OBS color space of an AVColorSpace, its transfer characteristic and
 * its primaries. */
enum video_colorspace mp_format_color_space(int av_space, int av_trc, int av_primaries);

/* The range of a frame: force_range, unless it is VIDEO_RANGE_DEFAULT; then
 * full for an AVCOL_RANGE_JPEG frame and the default for any other. */
enum video_range_type mp_format_color_range(enum video_range_type force_range, int av_range);

/* The OBS transfer characteristic of an AVColorTransferCharacteristic. */
enum video_trc mp_format_trc(int av_trc);

/* A frame is stored bottom up: its first line size is negative and it has no
 * second plane. */
bool mp_format_flipped(int linesize0, int linesize1);

/* The sample rate an audio frame is sent with at a playback speed in
 * percent. */
uint32_t mp_format_audio_rate(int sample_rate, int speed);

/* The scaler of the media thread converts a frame OBS does not take to the
 * closest format it does. */

/* The SWS_CS_* color space the scaler uses for an AVColorSpace: BT.709 for
 * one it has none for. */
int mp_format_sws_colorspace(int av_space);

/* The scaler's range of an AVColorRange: 1 (full) for AVCOL_RANGE_JPEG, else
 * 0. */
int mp_format_sws_range(int av_range);

/* A frame as the scaler sees it, or the frame the scaler was built for: its
 * AVPixelFormat, size, and mp_format_sws_colorspace() and _range(). */
struct mp_format_scale_src {
	int format;
	int width;
	int height;
	int space;
	int range;
};

enum mp_format_scale {
	/* The frame is in the scale format: no scaler, drop one there is. */
	MP_FORMAT_SCALE_NONE,
	/* The scaler converts the frame as it is. */
	MP_FORMAT_SCALE_KEEP,
	/* Same format and size, new color details: set them on the scaler. */
	MP_FORMAT_SCALE_COLOR,
	/* No scaler, or one for another format or size: build a new one. */
	MP_FORMAT_SCALE_REBUILD,
};

/* What the scaler does for a frame (each frame is checked: the format, size
 * and color details of a stream can change from one frame to the next).
 * scale_format is the closest format OBS takes to the frame's; scaler is the
 * frame the scaler was built for, read only when has_scaler. */
enum mp_format_scale mp_format_scale(int scale_format, struct mp_format_scale_src frame, bool has_scaler,
				     struct mp_format_scale_src scaler);

#ifdef __cplusplus
}
#endif
