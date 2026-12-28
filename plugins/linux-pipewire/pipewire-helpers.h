/* pipewire-helpers.h
 *
 * SPDX-License-Identifier: GPL-2.0-or-later
 */

#pragma once

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* The pure part of the plugin that the Rust port owns (#7694), together with
 * frame-pacing.h and reconnect-policy.h. The hybrid build links
 * rust/obs-linux-pipewire-plugin for these; the C backend links the C reference
 * (pipewire-helpers-c-reference.c.h). They call neither PipeWire nor libobs. */

/* The planes of I420, the most any supported format has. */
#define OBS_PIPEWIRE_MAX_PLANES 3

/* The frame to lay out. `format` is an enum video_format, `bpp` the bytes per
 * pixel of a format with one plane. `v_before_u` is YV12: I420 with the chroma
 * planes swapped. */
struct obs_pipewire_frame {
	uint32_t width;
	uint32_t height;
	int32_t format;
	uint32_t bpp;
	bool v_before_u;
};

/* What the server says about one block of memory (struct spa_data and its
 * chunk). `has_data`: it is mapped. Without `has_chunk`, `offset`, `size` and
 * `stride` mean nothing. */
struct obs_pipewire_block {
	uint32_t maxsize;
	uint32_t offset;
	uint32_t size;
	int32_t stride;
	bool has_data;
	bool has_chunk;
};

/* Where a plane is: `offset` bytes from the start of block `block`. */
struct obs_pipewire_plane {
	uint32_t block;
	uint32_t offset;
	uint32_t linesize;
};

/* Finds the planes of `frame` in the first `n_blocks` blocks of a buffer. Every
 * plane lies inside its block. Returns false, with `planes` unchanged, for a
 * buffer that cannot be used. A plane the format does not have is 0. */
bool obs_pipewire_frame_layout(const struct obs_pipewire_frame *frame, const struct obs_pipewire_block *blocks,
			       uint32_t n_blocks, struct obs_pipewire_plane planes[OBS_PIPEWIRE_MAX_PLANES]);

#ifdef __cplusplus
}
#endif
