/* The original pure parts of plugins/linux-pipewire (legacy/linux-pipewire-*.h).
 *
 * This is built where PipeWire's headers are not installed, so it declares the
 * few structs and constants it needs. They are PipeWire's ABI and do not
 * change; the C tests of the plugin use the real ones. */
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include "obs.h"

/* spa/buffer/buffer.h */
struct spa_chunk {
	uint32_t offset;
	uint32_t size;
	int32_t stride;
	int32_t flags;
};

struct spa_data {
	uint32_t type;
	uint32_t flags;
	int64_t fd;
	uint32_t mapoffset;
	uint32_t maxsize;
	void *data;
	struct spa_chunk *chunk;
};

struct spa_buffer {
	uint32_t n_metas;
	uint32_t n_datas;
	void *metas;
	struct spa_data *datas;
};

/* Not PipeWire's value: the wrapper passes this one for YV12. */
#define SPA_VIDEO_FORMAT_YV12 1
#define SPA_ROUND_UP_N(num, align) ((((num) + ((align) - 1)) & ~((uint64_t)(align) - 1)))

/* formats.h */
struct obs_pw_video_format {
	uint32_t spa_format;
	uint32_t bpp;
};

bool obs_pw_frame_layout(struct obs_source_frame *frame, const struct spa_buffer *buffer,
			 const struct obs_pw_video_format *format);
#include "../legacy/linux-pipewire-frame-layout.h"

#include "../../../plugins/linux-pipewire/pipewire-helpers.h"

#define ORACLE_BLOCKS 4

bool oracle_pipewire_frame_layout(const struct obs_pipewire_frame *in, const struct obs_pipewire_block *blocks,
				  uint32_t n_blocks, struct obs_pipewire_plane *planes);
bool oracle_pipewire_frame_layout(const struct obs_pipewire_frame *in, const struct obs_pipewire_block *blocks,
				  uint32_t n_blocks, struct obs_pipewire_plane *planes)
{
	struct spa_chunk chunks[ORACLE_BLOCKS] = {{0}};
	struct spa_data datas[ORACLE_BLOCKS] = {{0}};
	const struct spa_buffer buffer = {.n_datas = n_blocks, .datas = datas};
	const struct obs_pw_video_format format = {in->v_before_u ? SPA_VIDEO_FORMAT_YV12 : 0, in->bpp};
	struct obs_source_frame frame = {0};

	/* Each block has an address of its own that says which it is. Nothing
	 * is read from there. */
	for (uint32_t i = 0; i < n_blocks; i++) {
		chunks[i].offset = blocks[i].offset;
		chunks[i].size = blocks[i].size;
		chunks[i].stride = blocks[i].stride;
		datas[i].maxsize = blocks[i].maxsize;
		datas[i].data = blocks[i].has_data ? (void *)(uintptr_t)((uint64_t)(i + 1) << 40) : NULL;
		datas[i].chunk = blocks[i].has_chunk ? &chunks[i] : NULL;
	}
	frame.width = in->width;
	frame.height = in->height;
	frame.format = (enum video_format)in->format;
	if (!obs_pw_frame_layout(&frame, &buffer, &format))
		return false;

	for (size_t p = 0; p < OBS_PIPEWIRE_MAX_PLANES; p++) {
		const uint64_t address = (uint64_t)(uintptr_t)frame.data[p];
		memset(&planes[p], 0, sizeof(planes[p]));
		if (!address)
			continue;
		planes[p].block = (uint32_t)(address >> 40) - 1;
		planes[p].offset = (uint32_t)(address & 0xffffffffu);
		planes[p].linesize = frame.linesize[p];
	}
	return true;
}

#define obs_pw_frame_pacer_init oracle_pw_frame_pacer_init
#define obs_pw_frame_pacer_push oracle_pw_frame_pacer_push
#define obs_pw_frame_pacer_tick oracle_pw_frame_pacer_tick
#define obs_pw_frame_pacer_flush oracle_pw_frame_pacer_flush
#include "../../../plugins/linux-pipewire/frame-pacing.h"
#include "../legacy/linux-pipewire-frame-pacing.h"

/* pipewire/core.h, pipewire/stream.h */
#define PW_ID_CORE 0
#define PW_ID_ANY ((uint32_t)0xffffffff)
enum pw_stream_state {
	PW_STREAM_STATE_ERROR = -1,
	PW_STREAM_STATE_UNCONNECTED = 0,
	PW_STREAM_STATE_CONNECTING = 1,
	PW_STREAM_STATE_PAUSED = 2,
	PW_STREAM_STATE_STREAMING = 3
};
#undef EPIPE
#define EPIPE 32

/* reconnect-policy.h, which includes PipeWire's header */
#define OBS_PIPEWIRE_RECONNECT_FAST_ATTEMPTS 10
#define OBS_PIPEWIRE_RECONNECT_MAX_DELAY_MS 10000
#define OBS_PIPEWIRE_RECONNECT_SLOW_DELAY_MS 30000
enum obs_pipewire_reconnect_step {
	OBS_PIPEWIRE_RECONNECT_IGNORE,
	OBS_PIPEWIRE_RECONNECT_RETRY,
	OBS_PIPEWIRE_RECONNECT_STOP,
};
enum obs_pipewire_reconnect_stream_state {
	OBS_PIPEWIRE_RECONNECT_STREAM_STARTED,
	OBS_PIPEWIRE_RECONNECT_STREAM_WAIT,
	OBS_PIPEWIRE_RECONNECT_STREAM_FAILED,
};
#define obs_pipewire_core_error_is_lost oracle_pipewire_core_error_is_lost
#define obs_pipewire_stream_state_is_lost oracle_pipewire_stream_state_is_lost
#define obs_pipewire_node_removed_is_lost oracle_pipewire_node_removed_is_lost
#define obs_pipewire_reconnect_next_delay oracle_pipewire_reconnect_next_delay
#define obs_pipewire_reconnect_attempt_failed oracle_pipewire_reconnect_attempt_failed
#define obs_pipewire_reconnect_check_stream oracle_pipewire_reconnect_check_stream
bool obs_pipewire_core_error_is_lost(bool *disconnected, uint32_t id, int res);
bool obs_pipewire_stream_state_is_lost(bool *disconnected, bool *streamed, bool replacing, enum pw_stream_state state);
bool obs_pipewire_node_removed_is_lost(bool *disconnected, uint32_t node, uint32_t removed_id);
uint32_t obs_pipewire_reconnect_next_delay(uint32_t *attempts);
enum obs_pipewire_reconnect_step obs_pipewire_reconnect_attempt_failed(bool active, bool cancelled_by_user);
enum obs_pipewire_reconnect_stream_state obs_pipewire_reconnect_check_stream(bool streamed, bool showing);
#include "../legacy/linux-pipewire-reconnect-policy.h"

void oracle_pipewire_layouts(size_t *layout);
void oracle_pipewire_layouts(size_t *layout)
{
	const size_t values[] = {
		sizeof(struct obs_pipewire_frame),
		offsetof(struct obs_pipewire_frame, width),
		offsetof(struct obs_pipewire_frame, height),
		offsetof(struct obs_pipewire_frame, format),
		offsetof(struct obs_pipewire_frame, bpp),
		offsetof(struct obs_pipewire_frame, v_before_u),
		sizeof(struct obs_pipewire_block),
		offsetof(struct obs_pipewire_block, maxsize),
		offsetof(struct obs_pipewire_block, offset),
		offsetof(struct obs_pipewire_block, size),
		offsetof(struct obs_pipewire_block, stride),
		offsetof(struct obs_pipewire_block, has_data),
		offsetof(struct obs_pipewire_block, has_chunk),
		sizeof(struct obs_pipewire_plane),
		offsetof(struct obs_pipewire_plane, block),
		offsetof(struct obs_pipewire_plane, offset),
		offsetof(struct obs_pipewire_plane, linesize),
		sizeof(struct obs_pw_frame_pacer),
		offsetof(struct obs_pw_frame_pacer, queue),
		offsetof(struct obs_pw_frame_pacer, queued),
		offsetof(struct obs_pw_frame_pacer, shown),
		offsetof(struct obs_pw_frame_pacer, pushes),
		offsetof(struct obs_pw_frame_pacer, recent_pushes),
		VIDEO_FORMAT_I420,
		VIDEO_FORMAT_NV12,
		VIDEO_FORMAT_YUY2,
	};
	memcpy(layout, values, sizeof(values));
}
