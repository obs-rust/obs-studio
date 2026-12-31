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

/* The FFmpeg glue of the media (media.c), #7691 step 6a: the order in which
 * mp_media_next_packet() reads a packet and routes it to a decoder, in which
 * mp_media_check_scaling() keeps, adjusts, rebuilds or drops the scaler of
 * the video frames, in which mp_media_measure_duration() reads a whole file
 * to measure its duration, and the throttle of interrupt_callback(). They
 * call the media only through the tables below: the FFmpeg and libobs calls,
 * the packet pool, the decoders, the log and the mutex stay in media.c. The
 * hybrid build links the Rust port (rust/obs-media-playback); the C backend
 * compiles media-glue.c. */

#pragma once

#include <stdbool.h>
#include <stdint.h>

#include "frame-format.h"

#ifdef __cplusplus
extern "C" {
#endif

/* AVERROR_EOF and AVERROR_EXIT: the read failures that are not logged
 * (media.c checks them against FFmpeg's). */
#define MP_AVERROR_EOF (-0x20464F45)
#define MP_AVERROR_EXIT (-0x54495845)

/* The media's streams, as mp_glue_next_packet() routes a packet. */
struct mp_packet_streams {
	bool has_audio;
	/* the audio stream's index, -1 without audio */
	int audio_index;
	bool has_video;
	/* the video stream's index, -1 without video */
	int video_index;
};

/* The packet just read. */
struct mp_packet_read {
	int stream_index;
	int size;
};

struct mp_packet_host {
	void *opaque;
	/* Takes the packet to read into from the packet pool; false when the
	 * pool is empty. */
	bool (*pool_take)(void *opaque);
	/* av_packet_alloc(). */
	void (*alloc)(void *opaque);
	/* av_read_frame() into the packet: FFmpeg's result, negative on a
	 * failure. */
	int (*read)(void *opaque);
	void (*log_read_failed)(void *opaque, int err);
	/* Unreferences the packet and puts it back in the pool. */
	void (*pool_put)(void *opaque);
	struct mp_packet_streams (*streams)(void *opaque);
	struct mp_packet_read (*packet)(void *opaque);
	/* mp_decode_push_packet() to the audio or the video decoder. */
	void (*push_audio)(void *opaque);
	void (*push_video)(void *opaque);
};

/* What mp_glue_check_scaling() reads of the media and its video frame. */
struct mp_scale_facts {
	/* closest_format() of the frame, which the media keeps as its scale
	 * format */
	int scale_format;
	/* the frame */
	struct mp_format_scale_src frame;
	bool has_scaler;
	/* the frame the scaler was built for, read only when has_scaler */
	struct mp_format_scale_src scaler;
};

struct mp_scale_host {
	void *opaque;
	struct mp_scale_facts (*facts)(void *opaque);
	/* Frees the scaler and its picture. */
	void (*free_scaler)(void *opaque);
	/* sws_setColorspaceDetails() with the coefficients of space. */
	void (*set_details)(void *opaque, int space, int range);
	/* The scaler now converts with these colour details; the frame is not
	 * converted yet. */
	void (*keep_color)(void *opaque, int space, int range);
	/* sws_getCachedContext() for the frame; false when there is none. */
	bool (*get_scaler)(void *opaque);
	void (*log_no_scaler)(void *opaque);
	/* av_image_alloc() of the scaled picture; false when it failed. */
	bool (*alloc_picture)(void *opaque);
	void (*log_no_picture)(void *opaque);
	/* The scaler was built for src; the frame is not converted yet. */
	void (*keep_source)(void *opaque, const struct mp_format_scale_src *src);
};

/* What mp_glue_measure_duration() reads of the media first. */
struct mp_measure_facts {
	/* the video stream's index, -1 without video */
	int video_index;
	/* the audio stream's index, -1 without audio */
	int audio_index;
	/* the video stream's average frame rate, 0/1 without video */
	int rate_num;
	int rate_den;
	/* the file's start time (microseconds) */
	int64_t start_time;
};

/* The packet the measurement just read. */
struct mp_measure_packet {
	int stream_index;
	/* the streams of the file opened for the measurement */
	int nb_streams;
	int64_t pts;
	int64_t dts;
	int64_t duration;
};

/* Above this many bytes read, the measurement stops. */
#define MP_MAX_MEASURE_BYTES (1024LL * 1024LL * 1024LL)

struct mp_measure_host {
	void *opaque;
	struct mp_measure_facts (*facts)(void *opaque);
	/* Opens the file again in a context of its own, with the interrupt
	 * callback; false when it could not (nothing to close then). */
	bool (*open)(void *opaque);
	/* av_packet_alloc(); false when it failed. */
	bool (*alloc_packet)(void *opaque);
	/* av_read_frame(); false at the end or on a failure. */
	bool (*read)(void *opaque);
	struct mp_measure_packet (*packet)(void *opaque);
	/* One frame at the frame rate, in the time base of stream index. */
	int64_t (*frame_ticks)(void *opaque, int index);
	/* ts in the time base of stream index, in microseconds. */
	int64_t (*to_us)(void *opaque, int index, int64_t ts);
	void (*unref)(void *opaque);
	/* avio_tell(): the bytes read so far. */
	int64_t (*position)(void *opaque);
	/* Frees the packet and closes the file. */
	void (*close)(void *opaque);
	/* Locks the mutex and gives the measured duration so far. */
	int64_t (*lock_measured)(void *opaque);
	/* Keeps the measured duration and frame count, then unlocks. */
	void (*store_unlock)(void *opaque, int64_t duration, int64_t frames);
};

struct mp_interrupt_host {
	void *opaque;
	/* os_gettime_ns(). */
	uint64_t (*now)(void *opaque);
	/* When the stop was last checked. */
	uint64_t (*last_poll)(void *opaque);
	/* mp_control_interrupted() under the mutex. */
	bool (*interrupted)(void *opaque);
	void (*set_last_poll)(void *opaque, uint64_t ts);
};

/* mp_media_next_packet(): reads the next packet and gives it to the decoder
 * of its stream, or back to the pool. FFmpeg's result of the read. */
int mp_glue_next_packet(const struct mp_packet_host *host);

/* mp_media_check_scaling(): keeps, adjusts, rebuilds or drops the scaler for
 * the video frame; false when a scaler was needed and could not be built. */
bool mp_glue_check_scaling(const struct mp_scale_host *host);

/* mp_media_measure_duration(): reads the whole file (up to
 * MP_MAX_MEASURE_BYTES) for the end of its last audio or video packet and
 * its video packet count, and keeps them. */
void mp_glue_measure_duration(const struct mp_measure_host *host);

/* interrupt_callback(): whether FFmpeg should stop, checked at most every
 * 20 ms. */
int mp_glue_interrupt(const struct mp_interrupt_host *host);

#ifdef __cplusplus
}
#endif
