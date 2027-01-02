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

/* The frame build of the media (media.c), #7691 step 5e: how
 * mp_media_next_audio() and mp_media_next_video() turn the decoded frame
 * into the audio or the video frame OBS takes, and where they send it. They
 * call the media only through the tables below: the decoder's frame, the
 * scaler, the colour matrix lookup, the keyframe check, the log and the
 * callbacks stay in media.c. The hybrid build links the Rust port
 * (rust/obs-media-playback); the C backend compiles frame-build.c. */

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include <media-io/audio-io.h>
#include <media-io/video-io.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Where the timestamps of the playback stand, for the play-time gate and the
 * timestamp a frame is sent with (mp_clock_can_play(), mp_clock_frame_ts()). */
struct mp_build_clock {
	bool full_decode;
	int64_t next_pts_ns;
	int64_t base_ts;
	int64_t start_ts;
	int64_t play_sys_ts;
	int64_t base_sys_ts;
};

/* The planes of a decoded or a converted frame, as FFmpeg gives them: a
 * negative line size is a frame stored bottom up. */
struct mp_build_src_planes {
	uint8_t *data[MAX_AV_PLANES];
	int linesize[MAX_AV_PLANES];
};

/* The planes a video frame is sent with. */
struct mp_build_planes {
	uint8_t *data[MAX_AV_PLANES];
	uint32_t linesize[MAX_AV_PLANES];
	bool flip;
};

/* What mp_frame_build_audio() reads of the media first. */
struct mp_build_audio_facts {
	struct mp_build_clock clock;
	bool frame_ready;
	int64_t frame_pts;
	/* an audio callback takes the frames */
	bool has_cb;
	/* the playback speed in percent */
	int speed;
};

/* The decoded audio frame (the AVFrame), read once it is taken. */
struct mp_build_audio_frame {
	uint8_t *data[MAX_AV_PLANES];
	int sample_rate;
	int channels;
	int format;
	int nb_samples;
};

/* The audio frame mp_frame_build_audio() sends. */
struct mp_build_audio {
	uint8_t *data[MAX_AV_PLANES];
	uint32_t frames;
	enum speaker_layout speakers;
	enum audio_format format;
	uint32_t samples_per_sec;
	uint64_t timestamp;
};

struct mp_build_audio_host {
	void *opaque;
	struct mp_build_audio_facts (*facts)(void *opaque);
	/* The decoded frame was taken. */
	void (*clear_ready)(void *opaque);
	struct mp_build_audio_frame (*frame)(void *opaque);
	/* Gives the frame to the audio callback. */
	void (*send)(void *opaque, const struct mp_build_audio *audio);
};

/* What mp_frame_build_video() reads of the media first. */
struct mp_build_video_facts {
	struct mp_build_clock clock;
	bool frame_ready;
	int64_t frame_pts;
	/* the pts of the frame sent last */
	int64_t output_pts;
	/* a video callback takes the frames */
	bool has_cb;
	/* a seek callback takes the frame a seek stopped at */
	bool has_seek_cb;
	bool request_preload;
	bool seek_next_ts;
	/* a scaler converts the frames */
	bool has_scaler;
	bool is_local_file;
	bool is_linear_alpha;
	bool got_first_keyframe;
	enum video_range_type force_range;
	/* the AVPixelFormat the scaler converts to */
	int scale_format;
	/* the format and colours of the frame built last */
	enum video_format cur_format;
	enum video_colorspace cur_space;
	enum video_range_type cur_range;
	uint16_t max_luminance;
};

/* The decoded video frame (the AVFrame), read once it is taken. */
struct mp_build_video_frame {
	struct mp_build_src_planes planes;
	int width;
	int height;
	int colorspace;
	int color_trc;
	int color_primaries;
	int color_range;
};

/* The fields of the video frame mp_frame_build_video() sets once its format
 * is known. */
struct mp_build_fields {
	uint64_t timestamp;
	uint32_t width;
	uint32_t height;
	uint16_t max_luminance;
	bool flip;
	bool linear_alpha;
	enum video_trc trc;
};

/* Who takes a video frame. */
enum mp_build_target {
	/* The video callback. */
	MP_BUILD_TARGET_PLAY,
	/* The seek callback: the frame a seek stopped at. */
	MP_BUILD_TARGET_SEEK,
	/* The preload callback. */
	MP_BUILD_TARGET_PRELOAD,
};

struct mp_build_video_host {
	void *opaque;
	struct mp_build_video_facts (*facts)(void *opaque);
	/* The decoded frame was taken. */
	void (*clear_ready)(void *opaque);
	struct mp_build_video_frame (*frame)(void *opaque);
	/* The output interval and pts of the frames sent. */
	void (*set_output)(void *opaque, int64_t interval, int64_t pts);
	/* The converted frame is used up. */
	void (*clear_scaled)(void *opaque);
	/* Logs a frame of zero width or height. */
	void (*log_zero_size)(void *opaque, int width, int height);
	/* Converts the frame unless it is converted; false when it failed. */
	bool (*scale)(void *opaque);
	/* The planes of the converted frame. */
	struct mp_build_src_planes (*scaled)(void *opaque);
	/* Sets the first count planes of the frame. */
	void (*set_planes)(void *opaque, const struct mp_build_planes *planes, size_t count);
	/* Sets the frame's format and range and looks up its colour matrix for
	 * space, then keeps space and range as the current ones; false when
	 * the lookup failed. */
	bool (*set_color)(void *opaque, enum video_format format, enum video_colorspace space,
			  enum video_range_type range);
	/* The frame has no format: none is sent until the next change. */
	void (*clear_format)(void *opaque);
	void (*set_fields)(void *opaque, const struct mp_build_fields *fields);
	/* The decoded frame is a keyframe. */
	bool (*is_keyframe)(void *opaque);
	void (*set_keyed)(void *opaque);
	/* Gives the frame to target. */
	void (*send)(void *opaque, enum mp_build_target target);
};

/* mp_media_next_audio(): when the decoded audio frame is due, takes it and
 * sends it to the audio callback in the format OBS takes. */
void mp_frame_build_audio(const struct mp_build_audio_host *host);

/* mp_media_next_video(): when the decoded video frame is due (a preload:
 * when there is one), takes it, builds the video frame from it or from its
 * conversion and sends it to the video callback, or for a preload to the
 * seek or the preload callback. */
void mp_frame_build_video(const struct mp_build_video_host *host, bool preload);

/* The planes a frame of height lines is sent with: the first count of src,
 * the line sizes made positive, and for a frame stored bottom up (flip) the
 * first plane moved to its top line. */
struct mp_build_planes mp_frame_build_planes(const struct mp_build_src_planes *src, size_t count, int height);

#ifdef __cplusplus
}
#endif
