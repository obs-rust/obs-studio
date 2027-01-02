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

/* What the media thread (media.c) asks of FFmpeg when it opens its input and
 * when it seeks: which options and flags init_avformat() sets for a path, and
 * how seek_to() seeks. Plain values: the av_dict_set*() calls, the format
 * context, av_seek_frame(), the rescales and the logging stay in media.c.
 * The hybrid build links the Rust port (rust/obs-media-playback, #7691); the
 * C backend compiles open-options.c. */

#pragma once

#include <stdbool.h>

#ifdef __cplusplus
extern "C" {
#endif

struct mp_open_options {
	/* set "buffer_size" to the buffering: a buffered network input that is
	 * not RIST (librist takes no such option) */
	bool buffer_size;
	/* AVFMT_FLAG_NOBUFFER: no buffering */
	bool no_buffer;
	/* cap FFmpeg's probe window: an unbuffered network input */
	bool live_probe;
	/* the network timeouts and FFmpeg's interrupt callback: any input that
	 * is not a local file */
	bool network;
};

struct mp_seek_plan {
	/* AVSEEK_FLAG_BACKWARD to the keyframe at or before the target, in the
	 * stream's time base; else AVSEEK_FLAG_FRAME */
	bool backward;
	/* drop the frames before the target once the seek succeeded */
	bool exact;
};

/* init_avformat(): the options for the input at path. */
struct mp_open_options mp_open_options(const char *path, bool is_local_file, int buffering);
/* mp_media_set_network_timeouts(): path is an RTSP input (any case). */
bool mp_open_is_rtsp(const char *path);
/* seek_to(): has_duration is the file's duration being known, exact a seek
 * the user asked for, not a restart. */
struct mp_seek_plan mp_seek_plan(bool has_duration, bool exact);

#ifdef __cplusplus
}
#endif
