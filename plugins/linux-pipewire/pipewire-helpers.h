/* pipewire-helpers.h
 *
 * SPDX-License-Identifier: GPL-2.0-or-later
 */

#pragma once

#include <stdbool.h>
#include <stddef.h>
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

/* MAX_AUDIO_CHANNELS of libobs. */
#define OBS_PIPEWIRE_MAX_AUDIO_CHANNELS 8

/* The audio a capture reads from a buffer (pipewire-audio.c.h): `channels`
 * rings to fill, of `src_channels` the server sends (at least `channels`),
 * and whether the negotiated format is planar F32P. */
struct obs_pipewire_audio_capture {
	uint32_t channels;
	uint32_t src_channels;
	bool planar;
};

/* Where the samples of a buffer are. `planar`: channel i is `frames` floats at
 * `offset[i]` bytes into block i. Otherwise the frames are interleaved in
 * block 0 from `offset[0]`, `src_channels` floats each, and channel i is the
 * i-th float of each frame. */
struct obs_pipewire_audio_layout {
	uint32_t frames;
	bool planar;
	uint32_t offset[OBS_PIPEWIRE_MAX_AUDIO_CHANNELS];
};

/* Finds the samples a capture reads in the first `n_blocks` blocks of a
 * buffer. Each block it reads is mapped, has a chunk inside the block, and
 * starts on a float. Returns false, with `layout` unchanged, when there is
 * nothing to read. */
bool obs_pipewire_audio_capture_layout(const struct obs_pipewire_audio_capture *capture,
				       const struct obs_pipewire_block *blocks, uint32_t n_blocks,
				       struct obs_pipewire_audio_layout *layout);

/* The frames an output writes to each of its first `channels` blocks, from
 * offset 0: `quantum`, or fewer when the server requested fewer (0: no
 * request), and no more than any block it writes holds. */
uint32_t obs_pipewire_audio_output_frames(uint32_t channels, uint32_t quantum, uint64_t requested,
					  const struct obs_pipewire_block *blocks, uint32_t n_blocks);

/* The timestamps an audio capture's consumer thread handed out
 * (pipewire-audio.c.h), all zero before the first chunk. */
struct obs_pipewire_audio_clock {
	/* The end of the buffer the current batch is anchored to. */
	uint64_t anchor_end_ts;
	uint64_t last_chunk_ts;
	/* Where the last chunk ended. */
	uint64_t next_expected_ts;
	bool has_emitted;
	/* The batch has the anchor of the one before: no buffer came in
	 * between, so its chunks follow the last one. */
	bool stale_anchor;
};

/* Starts a batch of frames whose last one ended at `end_ts`. */
void obs_pipewire_audio_clock_batch(struct obs_pipewire_audio_clock *clock, uint64_t end_ts);

/* The timestamp of the next chunk of `frames` at `rate`, with `remaining`
 * frames of the batch left, this chunk's included. It starts where the
 * frames after it end before the anchor, and never at or before the last
 * chunk: then, and after a stale anchor, where the last chunk ended. */
uint64_t obs_pipewire_audio_clock_chunk(struct obs_pipewire_audio_clock *clock, uint64_t remaining, uint32_t frames,
					uint32_t rate);

/* The channels the consumer reads: the negotiated ones (read as uint32_t),
 * no more than `configured`, or than libobs has when `configured` is not
 * 1 to OBS_PIPEWIRE_MAX_AUDIO_CHANNELS. */
uint32_t obs_pipewire_audio_consumer_channels(uint32_t configured, long negotiated);

/* The enum speaker_layout of `channels`, SPEAKERS_UNKNOWN when libobs has
 * none. */
uint32_t obs_pipewire_audio_speakers(uint32_t channels);

/* The quantum of a capture or output setting: 32, 64, 128, 256, 512 or 1024
 * frames, otherwise 128. */
uint32_t obs_pipewire_audio_quantum(int64_t raw);

/* What a capture configured for `configured` channels reads of a negotiated
 * format of `format_channels`, F32P when `planar`: no more channels than it
 * was configured for, or than libobs has when `configured` is not 1 to
 * OBS_PIPEWIRE_MAX_AUDIO_CHANNELS. */
struct obs_pipewire_audio_capture obs_pipewire_audio_negotiated(uint32_t configured, uint32_t format_channels,
								bool planar);

/* The buffers a stream asks for once its format is set: `blocks` blocks
 * each, of `stride` bytes a frame, from `min_size` to `max_size` bytes (the
 * size asked for), so that a block holds the most frames a server hands over
 * at once (#7669). */
struct obs_pipewire_audio_buffers {
	int32_t blocks;
	int32_t stride;
	int32_t min_size;
	int32_t max_size;
};

/* The buffers a capture asks for, for a format of `src_channels` (one when it
 * has none): a block per channel when `planar`, otherwise one block of whole
 * frames. */
struct obs_pipewire_audio_buffers obs_pipewire_audio_capture_buffers(uint32_t src_channels, bool planar);

/* The buffers an output of `channels` planar channels asks for. */
struct obs_pipewire_audio_buffers obs_pipewire_audio_output_buffers(uint32_t channels);

/* The mixes libobs has (MAX_AUDIO_MIXES). */
#define OBS_PIPEWIRE_MAX_AUDIO_MIXES 6

/* The device list of a capture (its sources) or an output (its sinks), both
 * with the duplex nodes: "default" first, then one entry for each node name,
 * in the order the server announced them. */
struct obs_pipewire_audio_nodes;

/* A list that holds only "default", freed with
 * obs_pipewire_audio_nodes_destroy. */
struct obs_pipewire_audio_nodes *obs_pipewire_audio_nodes_create(bool for_output);

/* Adds a node the server announced, labelled by its description, its nick
 * or its name, the first that is not empty, unless it has no name, is not of
 * a media class the list shows, or a node of that name is in it. Returns
 * whether it was added. The list copies the strings; each may be NULL. */
bool obs_pipewire_audio_nodes_add(struct obs_pipewire_audio_nodes *nodes, const char *name, const char *description,
				  const char *nick, const char *media_class);

/* The entries in the list. */
size_t obs_pipewire_audio_nodes_count(const struct obs_pipewire_audio_nodes *nodes);

/* What the setting stores for entry `i`, and what the list shows: NULL past
 * the end. They live as long as the list. */
const char *obs_pipewire_audio_nodes_id(const struct obs_pipewire_audio_nodes *nodes, size_t i);
const char *obs_pipewire_audio_nodes_label(const struct obs_pipewire_audio_nodes *nodes, size_t i);

void obs_pipewire_audio_nodes_destroy(struct obs_pipewire_audio_nodes *nodes);

/* The channels of a capture or output setting: 1 to
 * OBS_PIPEWIRE_MAX_AUDIO_CHANNELS. */
uint32_t obs_pipewire_audio_channels(int64_t raw);

/* The mix of an output setting: below OBS_PIPEWIRE_MAX_AUDIO_MIXES, otherwise
 * 0. */
size_t obs_pipewire_audio_mix(int64_t raw);

/* How a video stream is drawn (pipewire.c.h). The frame size of its format,
 * and the crop region and transform of its last frame. `transform` is an
 * enum spa_meta_videotransform_value, or anything else a server sends. */
struct obs_pipewire_video_view {
	uint32_t width;
	uint32_t height;
	uint32_t transform;
	bool crop_valid;
	int32_t crop_x;
	int32_t crop_y;
	uint32_t crop_width;
	uint32_t crop_height;
};

/* Whether the crop region leaves out part of the frame. */
bool obs_pipewire_video_has_crop(const struct obs_pipewire_video_view *view);

/* The size a source reports: of the crop region or the frame, turned with the
 * transform. 0 for a transform that is not one of SPA_META_TRANSFORMATION_*. */
uint32_t obs_pipewire_video_width(const struct obs_pipewire_video_view *view);
uint32_t obs_pipewire_video_height(const struct obs_pipewire_video_view *view);

/* The GS_FLIP_* flags a draw of a frame with this transform uses. */
uint32_t obs_pipewire_video_flip(uint32_t transform);

/* The rotation a draw applies, counter-clockwise, and the offset it moves the
 * frame by first. `degrees` 0 is no rotation. */
struct obs_pipewire_video_rotation {
	uint32_t degrees;
	uint32_t offset_x;
	uint32_t offset_y;
};

struct obs_pipewire_video_rotation obs_pipewire_video_rotation(const struct obs_pipewire_video_view *view);

/* The enum video_colorspace of an enum spa_video_color_matrix, and the enum
 * video_range_type of an enum spa_video_color_range. */
int obs_pipewire_video_colorspace(uint32_t matrix);
int obs_pipewire_video_range(uint32_t range);

/* A PipeWire version. */
struct obs_pipewire_version {
	int major;
	int minor;
	int micro;
};

/* Reads "major.minor.micro" as sscanf(text, "%d.%d.%d") does, the numbers it
 * read before it stopped included. True when it read all three. A NULL text
 * reads nothing. */
bool obs_pipewire_version_parse(const char *text, struct obs_pipewire_version *version);

/* Whether `version` is major.minor.micro or newer. */
bool obs_pipewire_version_at_least(const struct obs_pipewire_version *version, int major, int minor, int micro);

/* What the cursor meta of a buffer says: struct spa_meta_cursor and the
 * struct spa_meta_bitmap it points to. `has_bitmap`: the meta points to a
 * bitmap (bitmap_offset is not 0), so the one shown so far goes. The bitmap
 * fields are 0 when there is none, when it has no pixels, or when its header
 * or the start of its pixels does not lie inside the meta. `format` is an
 * enum spa_video_format; `data_offset` is where the pixels start and
 * `data_room` the bytes from there to the end of the meta. */
struct obs_pipewire_cursor {
	uint32_t id;
	int32_t x;
	int32_t y;
	int32_t hotspot_x;
	int32_t hotspot_y;
	bool has_bitmap;
	uint32_t format;
	uint32_t width;
	uint32_t height;
	int32_t stride;
	uint32_t data_offset;
	uint32_t data_room;
};

/* Reads the cursor in the `size` bytes at `meta` (a SPA_META_Cursor meta).
 * False, with `cursor` unchanged, when they are too few for one or its id is
 * 0 (spa_meta_cursor_is_valid). */
bool obs_pipewire_cursor_read(const void *meta, uint32_t size, struct obs_pipewire_cursor *cursor);

/* The bytes from one row of the cursor's bitmap to the next, with `bpp` bytes
 * a pixel: its stride, and never less than a row without padding. 0 when it
 * has no bitmap or its rows do not all lie inside the meta. */
uint32_t obs_pipewire_cursor_pitch(const struct obs_pipewire_cursor *cursor, uint32_t bpp);

/* Whether `drm_format` is one of the `n_drm_formats` DRM formats at
 * `drm_formats` (the GPU imports it). */
bool obs_pipewire_drm_format_available(uint32_t drm_format, const uint32_t *drm_formats, size_t n_drm_formats);

/* After the import of a frame with `modifier` failed: moves the modifiers of
 * the `n_modifiers` at `modifiers` that its format still offers to the front,
 * in their order, and returns how many they are. A server of 0.3.40 or newer
 * drops every copy of `modifier`; with an older one the format keeps none. */
size_t obs_pipewire_modifiers_remove(uint64_t *modifiers, size_t n_modifiers, uint64_t modifier,
				     const struct obs_pipewire_version *server_version);

/* struct spa_fraction and struct spa_rectangle. */
struct obs_pipewire_fraction {
	uint32_t num;
	uint32_t denom;
};

struct obs_pipewire_rectangle {
	uint32_t width;
	uint32_t height;
};

/* What a video stream asks for: the framerate and the resolution it was
 * connected with, when it was, and the frame rate and output size of OBS's
 * video (struct obs_video_info). */
struct obs_pipewire_format_request {
	bool framerate_set;
	struct obs_pipewire_fraction framerate;
	bool resolution_set;
	struct obs_pipewire_rectangle resolution;
	struct obs_pipewire_fraction video_fps;
	struct obs_pipewire_rectangle video_output;
};

/* The ranges each format param offers: the preferred value, the least and
 * the most. */
struct obs_pipewire_format_ranges {
	struct obs_pipewire_rectangle size[3];
	struct obs_pipewire_fraction framerate[3];
};

/* The ranges of a stream's format params: exactly the framerate and the
 * resolution asked for, otherwise 0 to 360 fps and 1x1 to 8192x4320,
 * preferring OBS's own. */
struct obs_pipewire_format_ranges obs_pipewire_format_ranges(const struct obs_pipewire_format_request *request);

/* One format param: the format at index `format` of the stream's list, with
 * its DMA-BUF modifiers or without any (shared memory). */
struct obs_pipewire_format_param {
	uint32_t format;
	bool modifiers;
};

/* The params a stream offers for `n_formats` formats with
 * `modifier_counts[i]` modifiers each, written to `params` (room for
 * 2 * n_formats): first each format that has modifiers, with them, when the
 * server is 0.3.33 or newer, then every format without. Returns how many,
 * and sets `size` to the bytes PipeWire's pod builder writes for them. */
uint32_t obs_pipewire_format_params(const size_t *modifier_counts, uint32_t n_formats,
				    const struct obs_pipewire_version *server, struct obs_pipewire_format_param *params,
				    size_t *size);

#ifdef __cplusplus
}
#endif
