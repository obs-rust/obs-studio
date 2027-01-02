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

/* The open and the seek of the media (media.c), #7691 step 5f: the order in
 * which init_avformat() and mp_media_init2() open the input and read its
 * header, and in which seek_to() seeks and flushes the decoders. They call
 * the media only through the tables below: the FFmpeg calls and their
 * options, the interrupt callback, the decoders' init and flush, the frame
 * build, the log and the mutex stay in media.c. The hybrid build links the
 * Rust port (rust/obs-media-playback); the C backend compiles open-seek.c. */

#pragma once

#include <stdbool.h>
#include <stdint.h>

#include "open-options.h"

#ifdef __cplusplus
extern "C" {
#endif

/* What mp_open_seek_open() reads of the media first. */
struct mp_open_facts {
	/* the media names its input format */
	bool has_format_name;
	/* the media has an FFmpeg option string */
	bool has_ffmpeg_options;
	/* measure the duration once the header is read */
	bool measure_duration;
	/* mp_open_options() of the media's input */
	struct mp_open_options options;
};

struct mp_open_host {
	void *opaque;
	struct mp_open_facts (*facts)(void *opaque);
	/* Looks up the named input format; false when FFmpeg has none. */
	bool (*find_format)(void *opaque);
	void (*log_no_format)(void *opaque);
	/* Sets "buffer_size" to the buffering in the open options. */
	void (*set_buffer_size)(void *opaque);
	/* Parses the FFmpeg option string into the open options: 0, or
	 * FFmpeg's error. */
	int (*parse_options)(void *opaque);
	void (*log_bad_options)(void *opaque, int err);
	/* Allocates the format context the input opens in. */
	void (*alloc_context)(void *opaque);
	/* AVFMT_FLAG_NOBUFFER. */
	void (*set_no_buffer)(void *opaque);
	/* Caps FFmpeg's probe window, keeping explicit options (#6564). */
	void (*set_live_probe)(void *opaque);
	/* The network timeouts and the interrupt callback. */
	void (*set_network)(void *opaque);
	/* Opens the input with the open options, then frees them: FFmpeg's
	 * result, negative on a failure. */
	int (*open_input)(void *opaque);
	/* The media is reconnecting (read under the mutex, #2101). */
	bool (*reconnecting)(void *opaque);
	void (*log_open_failed)(void *opaque);
	/* Reads the stream info; false when it failed. */
	bool (*find_stream_info)(void *opaque);
	void (*log_no_stream_info)(void *opaque);
	void (*close_input)(void *opaque);
	/* Gives the context and its header facts to the media under the mutex
	 * in one step, and ends the reconnecting (#6496, #6702). */
	void (*publish)(void *opaque);
	/* Opens the stream's decoder and keeps whether it has the stream. */
	bool (*init_video)(void *opaque);
	bool (*init_audio)(void *opaque);
	void (*log_no_streams)(void *opaque);
	/* mp_media_measure_duration(). */
	void (*measure_duration)(void *opaque);
};

/* What mp_open_seek_seek() reads of the media first. */
struct mp_seek_facts {
	/* the file's duration is known */
	bool has_duration;
	bool is_local_file;
	bool has_video;
	bool has_audio;
	/* the next frame times restart after the seek */
	bool seek_next_ts;
	bool paused;
	/* a preload callback takes the first frame */
	bool has_preload_cb;
};

struct mp_seek_host {
	void *opaque;
	struct mp_seek_facts (*facts)(void *opaque);
	/* Seeks the demuxer to pos (microseconds): backward to the keyframe at
	 * or before it, in the stream's time base, else to the frame. FFmpeg's
	 * result, negative on a failure. */
	int (*seek_frame)(void *opaque, int64_t pos, bool backward);
	void (*log_seek_failed)(void *opaque, int err);
	/* The end of the file read before the seek no longer applies. */
	void (*clear_eof)(void *opaque);
	/* Drops the frames before pos (microseconds, at the playback speed)
	 * when exact. */
	void (*set_target)(void *opaque, bool exact, int64_t pos);
	void (*flush_video)(void *opaque);
	/* The video frame is not converted yet. */
	void (*clear_scaled)(void *opaque);
	/* mp_media_prepare_frames(). */
	bool (*prepare)(void *opaque);
	/* mp_media_next_video(m, true). */
	void (*preload)(void *opaque);
	void (*flush_audio)(void *opaque);
};

/* mp_media_init2(): opens the input, reads its header and opens its
 * decoders, then measures the duration when asked for; false when the media
 * could not be opened. */
bool mp_open_seek_open(const struct mp_open_host *host);

/* seek_to(): seeks a local file to pos (microseconds), exact (a seek the
 * user asked for, not a restart) from pos itself rather than the keyframe
 * before it, flushes the decoders and, after a paused seek, preloads the
 * first frame. */
void mp_open_seek_seek(const struct mp_seek_host *host, int64_t pos, bool exact);

#ifdef __cplusplus
}
#endif
