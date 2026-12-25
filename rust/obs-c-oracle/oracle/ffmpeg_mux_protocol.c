/* The ffmpeg-mux pipe protocol as the original C had it (#7693): the layout of
 * struct ffm_packet_info, taken from ffmpeg-mux.h itself, and the helper's
 * reads (legacy/ffmpeg-mux-safe-read.h) over a caller-owned byte stream. */
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include "ffmpeg-mux-protocol.inc"

struct oracle_mux_stream {
	const uint8_t *data;
	size_t size;
	size_t pos;
	/* The most one read returns, as a pipe delivers a message in pieces. */
	size_t chunk;
};

static _Thread_local struct oracle_mux_stream *oracle_mux_in;

static size_t oracle_mux_fread(void *data, size_t size)
{
	struct oracle_mux_stream *in = oracle_mux_in;
	size_t left = in->size - in->pos;
	size_t count = size < in->chunk ? size : in->chunk;
	if (count > left)
		count = left;
	if (count)
		memcpy(data, in->data + in->pos, count);
	in->pos += count;
	return count;
}

#undef fread
#define fread(data, one, size, file) oracle_mux_fread((data), (size))
#include "../legacy/ffmpeg-mux-safe-read.h"
#undef fread

void oracle_mux_layout(size_t out[8]);
void oracle_mux_layout(size_t out[8])
{
	out[0] = sizeof(struct ffm_packet_info);
	out[1] = _Alignof(struct ffm_packet_info);
	out[2] = offsetof(struct ffm_packet_info, pts);
	out[3] = offsetof(struct ffm_packet_info, dts);
	out[4] = offsetof(struct ffm_packet_info, size);
	out[5] = offsetof(struct ffm_packet_info, index);
	out[6] = offsetof(struct ffm_packet_info, type);
	out[7] = offsetof(struct ffm_packet_info, keyframe);
}

void oracle_mux_types(size_t out[5]);
void oracle_mux_types(size_t out[5])
{
	out[0] = sizeof(enum ffm_packet_type);
	out[1] = sizeof(bool);
	out[2] = (size_t)FFM_PACKET_VIDEO;
	out[3] = (size_t)FFM_PACKET_AUDIO;
	out[4] = (size_t)FFM_PACKET_CHANGE_FILE;
}

/* What the plugin writes: the struct's own bytes, its padding zero. */
void oracle_mux_encode(int64_t pts, int64_t dts, uint32_t size, uint32_t index, uint32_t type, bool keyframe,
		       uint8_t *out);
void oracle_mux_encode(int64_t pts, int64_t dts, uint32_t size, uint32_t index, uint32_t type, bool keyframe,
		       uint8_t *out)
{
	struct ffm_packet_info info;
	memset(&info, 0, sizeof(info));
	info.pts = pts;
	info.dts = dts;
	info.size = size;
	info.index = index;
	info.type = (enum ffm_packet_type)type;
	info.keyframe = keyframe;
	memcpy(out, &info, sizeof(info));
}

/* The helper's test of each header read: did sizeof(info) bytes arrive? */
bool oracle_mux_read_info(struct oracle_mux_stream *in, struct ffm_packet_info *info);
bool oracle_mux_read_info(struct oracle_mux_stream *in, struct ffm_packet_info *info)
{
	oracle_mux_in = in;
	return safe_read(info, sizeof(*info)) == sizeof(*info);
}

/* The helper's test of each payload read. */
bool oracle_mux_read_payload(struct oracle_mux_stream *in, uint8_t *data, uint32_t size);
bool oracle_mux_read_payload(struct oracle_mux_stream *in, uint8_t *data, uint32_t size)
{
	oracle_mux_in = in;
	return safe_read(data, size) == size;
}
