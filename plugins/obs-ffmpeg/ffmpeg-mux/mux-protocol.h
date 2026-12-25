/* Reading the ffmpeg-mux pipe protocol: struct ffm_packet_info headers
 * (ffmpeg-mux.h), each followed by `size` bytes (#7693): the original reads
 * (mux-protocol-c-reference.c.h), which the C backend and the C reference of
 * the helper link. The Rust helper (rust/obs-mux-helper) reads the same
 * structs with rust/obs-mux-protocol, which refuses damaged messages. */

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include "plugins/obs-ffmpeg/ffmpeg-mux/ffmpeg-mux.h"

/* The struct's bytes are the wire format, so a helper and a plugin from
 * different releases, or built by different compilers, depend on this layout. */
_Static_assert(sizeof(struct ffm_packet_info) == 32, "ffm_packet_info size");
_Static_assert(offsetof(struct ffm_packet_info, pts) == 0, "ffm_packet_info.pts");
_Static_assert(offsetof(struct ffm_packet_info, dts) == 8, "ffm_packet_info.dts");
_Static_assert(offsetof(struct ffm_packet_info, size) == 16, "ffm_packet_info.size");
_Static_assert(offsetof(struct ffm_packet_info, index) == 20, "ffm_packet_info.index");
_Static_assert(offsetof(struct ffm_packet_info, type) == 24, "ffm_packet_info.type");
_Static_assert(offsetof(struct ffm_packet_info, keyframe) == 28, "ffm_packet_info.keyframe");
_Static_assert(sizeof(enum ffm_packet_type) == 4, "ffm_packet_type size");
_Static_assert(sizeof(bool) == 1, "bool size");
_Static_assert(FFM_PACKET_VIDEO == 0 && FFM_PACKET_AUDIO == 1 && FFM_PACKET_CHANGE_FILE == 2, "ffm_packet_type");

/* The message is damaged or cut off. */
#define OBS_MUX_READ_ERROR -1
/* The pipe ended between two messages. */
#define OBS_MUX_READ_END 0
/* `info` holds a header. */
#define OBS_MUX_READ_OK 1

/* The padding the largest payload leaves room for in an int
 * (MAX_PAYLOAD in rust/obs-mux-protocol/src/message.rs). */
#define OBS_MUX_PAYLOAD_PADDING 64

/* Reads up to `size` bytes into `data`. Returns how many it read, or 0 at the
 * end or on an error, as fread(data, 1, size, file) does. */
typedef size_t (*obs_mux_read_t)(void *opaque, void *data, size_t size);

/* The next codec header message of a recording with `tracks` audio tracks. An
 * audio header's index is below `tracks`. */
int obs_mux_read_header(obs_mux_read_t read_fn, void *opaque, uint32_t tracks, struct ffm_packet_info *info);

/* The next packet or file change. A new file name is at most 128 KiB. */
int obs_mux_read_packet(obs_mux_read_t read_fn, void *opaque, struct ffm_packet_info *info);

/* A message's `size` bytes, into `data`, which holds `capacity`. False when
 * they do not fit or the pipe ends early. */
bool obs_mux_read_payload(obs_mux_read_t read_fn, void *opaque, void *data, size_t capacity, uint32_t size);
