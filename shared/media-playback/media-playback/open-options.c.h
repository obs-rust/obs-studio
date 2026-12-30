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

/* What the media thread of media.c asks of FFmpeg when it opens and seeks,
 * moved out of init_avformat(), seek_to() and network-timeout.c (#7691): the
 * same decisions, without the FFmpeg calls. The C backend and the reference
 * build it; the hybrid build links rust/obs-media-playback in its place. */

#include "build/media-playback-open-options.pch.h"

#define RIST_PROTO "rist"

struct mp_open_options mp_open_options(const char *path, bool is_local_file, int buffering)
{
	bool is_rist = path && strncmp(path, RIST_PROTO, strlen(RIST_PROTO)) == 0;
	struct mp_open_options options = {
		.buffer_size = buffering && !is_local_file && !is_rist,
		.no_buffer = buffering == 0,
		.live_probe = !is_local_file && buffering == 0,
		.network = !is_local_file,
	};

	return options;
}

bool mp_open_is_rtsp(const char *path)
{
	return path && (astrcmpi_n(path, "rtsp://", 7) == 0 || astrcmpi_n(path, "rtsps://", 8) == 0);
}

struct mp_seek_plan mp_seek_plan(bool has_duration, bool exact)
{
	struct mp_seek_plan plan = {
		.backward = has_duration,
		.exact = exact && has_duration,
	};

	return plan;
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef RIST_PROTO
