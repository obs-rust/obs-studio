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

/* The frame pump of the media (media.c, cache.c), #7691 step 5d: the order
 * in which mp_media_prepare_frames() reads packets and decodes until both
 * streams have their next frame or reached their end, and in which the
 * preload cache's decode (mp_cache_decode()) decodes the whole media and
 * measures what it decoded. They call the media only through the tables
 * below: reading a packet, decoding a frame, dropping the frames before an
 * exact seek's target, the scaler and the cache's mutex stay in media.c and
 * cache.c. The hybrid build links the Rust port (rust/obs-media-playback);
 * the C backend compiles frame-pump.c. */

#pragma once

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* What reading the next packet gave. */
enum mp_frame_packet {
	/* A packet was read (and queued, or dropped when no stream wants it). */
	MP_FRAME_PACKET_READ,
	/* The end of the file, or the read was aborted. */
	MP_FRAME_PACKET_END,
	/* The read failed. */
	MP_FRAME_PACKET_ERROR,
};

/* What the pump's choices read of the media; fixed once it is open. */
struct mp_frame_facts {
	bool has_video;
	bool has_audio;
	bool is_local_file;
	/* a video, preload or seek callback takes the frames */
	bool has_video_cb;
};

/* The steps of the media that mp_frame_pump_prepare() calls, each with
 * opaque. */
struct mp_frame_host {
	void *opaque;
	struct mp_frame_facts (*facts)(void *opaque);
	/* A seek while paused is in progress: the end of the file stops the
	 * reading without ending the media. */
	bool (*seeking_paused)(void *opaque);
	/* Every stream has its next frame or reached its end (mp_clock_ready()). */
	bool (*ready)(void *opaque);
	/* The end of the file was read. */
	bool (*eof)(void *opaque);
	void (*set_eof)(void *opaque);
	enum mp_frame_packet (*next_packet)(void *opaque);
	/* The frame built last is no longer valid (a preload request can come
	 * while the next one is prepared). */
	void (*clear_frame)(void *opaque);
	/* The video stream has its next frame. */
	bool (*video_ready)(void *opaque);
	/* The video frame is not converted yet. */
	void (*clear_scaled)(void *opaque);
	/* Decodes the stream's next frame unless it has one; false on a
	 * decoding error. */
	bool (*decode_video)(void *opaque);
	bool (*decode_audio)(void *opaque);
	/* The seek plays from its target, not from the keyframe before it. */
	bool (*seek_exact)(void *opaque);
	/* Drops the stream's next frame when it is before the seek's target. */
	void (*drop_video)(void *opaque);
	void (*drop_audio)(void *opaque);
	void (*clear_seek_exact)(void *opaque);
	/* Checks the next video frame against the scaler and rebuilds or frees
	 * it; false when it could not be built. */
	bool (*check_scaling)(void *opaque);
	/* A scaler exists and the next video frame is not converted yet. */
	bool (*scale_pending)(void *opaque);
	/* The video stream had its first keyframe, or the next frame is one. */
	bool (*keyed)(void *opaque);
	/* Converts the next video frame. */
	void (*scale)(void *opaque);
};

/* The last frame of a stream the preload cache decoded. */
struct mp_frame_end {
	bool present;
	/* in nanoseconds */
	int64_t timestamp;
	int64_t duration;
};

/* The steps of the media and the preload cache that
 * mp_frame_pump_decode_all() calls, each with opaque. */
struct mp_frame_decode_host {
	void *opaque;
	struct mp_frame_facts (*facts)(void *opaque);
	/* The media decodes everything, without waiting for the clock. */
	void (*begin)(void *opaque);
	/* mp_media_reset() and mp_media_eof(). */
	void (*reset)(void *opaque);
	bool (*eof)(void *opaque);
	/* mp_media_next_video() and mp_media_next_audio(). */
	void (*next_video)(void *opaque);
	void (*next_audio)(void *opaque);
	/* mp_media_prepare_frames(). */
	bool (*prepare)(void *opaque);
	struct mp_frame_end (*last_video)(void *opaque);
	struct mp_frame_end (*last_audio)(void *opaque);
	/* Raises the cache's duration to decoded (microseconds) under its mutex
	 * when that is longer. */
	void (*raise_duration)(void *opaque, int64_t decoded);
	/* mp_media_free(). */
	void (*free)(void *opaque);
};

/* mp_media_prepare_frames(): reads and decodes until every stream has its
 * next frame or reached its end, drops the frames before an exact seek's
 * target and converts the next video frame before the thread sleeps
 * (#6564). False on a read or decoding error. */
bool mp_frame_pump_prepare(const struct mp_frame_host *host);

/* mp_cache_decode(): decodes the whole media from its start, raises the
 * cache's duration to the end of what was decoded and frees the media. False
 * when a frame failed. */
bool mp_frame_pump_decode_all(const struct mp_frame_decode_host *host);

/* The end of what was decoded, in microseconds: the later of the last video
 * frame's and the last audio segment's end, 0 without either. */
int64_t mp_frame_pump_decoded_end(struct mp_frame_end video, struct mp_frame_end audio);

#ifdef __cplusplus
}
#endif
