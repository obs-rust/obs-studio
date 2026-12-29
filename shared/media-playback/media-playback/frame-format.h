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
 * the obs_source_frame and obs_source_audio it sends. Plain values in and
 * out: the thread, the scaler, the color matrix and FFmpeg stay in media.c.
 * The hybrid build links the Rust port (rust/obs-media-playback, #7691); the
 * C backend compiles frame-format.c.
 *
 * The FFmpeg values are named by the MP_AV_* constants below, so neither the
 * port nor the test oracle needs the FFmpeg headers. media.c checks each one
 * against libavutil's at compile time. */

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

#ifdef __cplusplus
}
#endif
