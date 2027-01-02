#include "plugins/linux-pipewire/build/linux-pipewire-helpers-c-reference.pch.h"

/* The C backend's obs_pipewire_frame_layout: frame-layout.c.h before the Rust
 * port (#7694), on the numbers its shim passes now. */

/* The bytes of pixel data in one row of a plane, its number of rows, the
 * divisor that gives its stride from the first plane's when the producer
 * gives none of its own, and the frame plane it becomes. */
struct plane_shape {
	uint64_t row_bytes;
	uint32_t rows;
	uint32_t stride_div;
	uint32_t frame_plane;
};

static uint32_t get_plane_shapes(const struct obs_pipewire_frame *frame,
				 struct plane_shape planes[OBS_PIPEWIRE_MAX_PLANES])
{
	const uint64_t even_width = ((uint64_t)frame->width + 1) & ~(uint64_t)1;
	const uint32_t half_height = (frame->height + 1) / 2;

	switch (frame->format) {
	case VIDEO_FORMAT_NV12:
		/* Luma, then interleaved chroma: half the rows, each as
		 * wide as a luma row. */
		planes[0] = (struct plane_shape){frame->width, frame->height, 1, 0};
		planes[1] = (struct plane_shape){even_width, half_height, 1, 1};
		return 2;
	case VIDEO_FORMAT_I420: {
		/* Luma, then U and V: half the rows, half as wide, with
		 * half the luma stride rounded up (V4L2's YU12 layout: at
		 * an odd width a chroma row has (width + 1) / 2 bytes).
		 * YV12 has V first. */
		const bool yv12 = frame->v_before_u;

		planes[0] = (struct plane_shape){frame->width, frame->height, 1, 0};
		planes[1] = (struct plane_shape){even_width / 2, half_height, 2, yv12 ? 2 : 1};
		planes[2] = (struct plane_shape){even_width / 2, half_height, 2, yv12 ? 1 : 2};
		return 3;
	}
	case VIDEO_FORMAT_YUY2:
		planes[0] = (struct plane_shape){even_width * 2, frame->height, 1, 0};
		return 1;
	default:
		planes[0] = (struct plane_shape){(uint64_t)frame->width * frame->bpp, frame->height, 1, 0};
		return 1;
	}
}

/* The chunk's stride if the producer set one, else rows rounded up to 4
 * bytes, as OBS assumed before. */
static uint64_t chunk_stride(const struct obs_pipewire_block *d, uint64_t fallback)
{
	return d->stride > 0 ? (uint64_t)d->stride : fallback;
}

/* The stride of a plane without one of its own: the first plane's, divided
 * and rounded up for planar chroma. A tightly packed luma row of an odd
 * width w has stride w, and its chroma rows (w + 1) / 2 bytes. */
static uint64_t derived_stride(uint64_t stride, const struct plane_shape *shape)
{
	return (stride + shape->stride_div - 1) / shape->stride_div;
}

/* The plane of `shape` at `pos` bytes into the valid data of block `index`.
 * The chunk is written by the producer, so it is checked against the mapped
 * block, and the plane's rows against the chunk: libobs reads up to
 * stride * rows. */
static bool place_plane(struct obs_pipewire_plane *planes, const struct obs_pipewire_block *blocks, uint32_t index,
			uint64_t pos, uint64_t stride, const struct plane_shape *shape)
{
	const struct obs_pipewire_block *d = &blocks[index];
	const uint32_t p = shape->frame_plane;

	if (!d->has_data || stride < shape->row_bytes || stride > UINT32_MAX)
		return false;
	if ((uint64_t)d->offset + d->size > d->maxsize)
		return false;
	if (pos + stride * shape->rows > d->size)
		return false;

	planes[p].block = index;
	planes[p].offset = (uint32_t)(d->offset + pos);
	planes[p].linesize = (uint32_t)stride;
	return true;
}

bool obs_pipewire_frame_layout(const struct obs_pipewire_frame *frame, const struct obs_pipewire_block *blocks,
			       uint32_t n_blocks, struct obs_pipewire_plane planes[OBS_PIPEWIRE_MAX_PLANES])
{
	struct plane_shape shapes[OBS_PIPEWIRE_MAX_PLANES];
	const uint32_t n_planes = get_plane_shapes(frame, shapes);
	struct obs_pipewire_plane found[OBS_PIPEWIRE_MAX_PLANES] = {0};
	uint64_t stride;

	if (n_blocks == 0 || !blocks[0].has_chunk)
		return false;

	stride = chunk_stride(&blocks[0], (shapes[0].row_bytes + 3) & ~(uint64_t)3);

	if (n_blocks >= n_planes) {
		/* One block per plane. A plane without a stride of its own
		 * has the first plane's, halved (rounded up) for planar
		 * chroma. */
		for (uint32_t p = 0; p < n_planes; p++) {
			const struct obs_pipewire_block *d = &blocks[p];
			const uint64_t plane_stride = derived_stride(stride, &shapes[p]);

			if (!d->has_chunk || !place_plane(found, blocks, p, 0,
							  p == 0 ? stride : chunk_stride(d, plane_stride), &shapes[p]))
				return false;
		}
	} else if (n_blocks == 1) {
		/* All planes in one block, one after the other. The chunk
		 * stride is the first plane's; NV12's chroma rows have the
		 * same, planar chroma rows half of it, rounded up. */
		uint64_t pos = 0;

		for (uint32_t p = 0; p < n_planes; p++) {
			const uint64_t plane_stride = derived_stride(stride, &shapes[p]);

			if (!place_plane(found, blocks, 0, pos, plane_stride, &shapes[p]))
				return false;
			pos += plane_stride * shapes[p].rows;
		}
	} else {
		return false;
	}

	memcpy(planes, found, sizeof(found));
	return true;
}

/* The C backend's frame pacer: frame-pacing.c.h before the Rust port. */

/* Frames wait in arrival order and each video tick moves on by at most one,
 * so two frames landing in one tick interval are drawn on consecutive ticks
 * instead of the first being dropped and the next tick repeating the second
 * (obsproject/obs-studio#13292). The backlog is bounded: a source faster
 * than the output loses its oldest waiting frame, keeping the drawn frame at
 * most OBS_PW_FRAME_PACER_MAX_FRAMES - 1 frames behind the newest.
 *
 * A source sustained faster than the output (a 120-240 Hz display into a
 * 60 fps canvas) would keep that backlog full forever, drawing a frame one
 * or two compositor frames old on every tick (obs-rust/obs-studio#6567).
 * Once the current tick interval (counting the new frame) and the two before
 * it brought FASTER_FRAMES or more frames between them, a new frame replaces
 * the waiting one, so each tick draws the newest. A jittery source at the output rate brings at most four frames in
 * three intervals, so it keeps the drop-free behaviour above. */

#define FASTER_FRAMES 5

#define MAX_QUEUED (OBS_PW_FRAME_PACER_MAX_FRAMES - 1)

void obs_pw_frame_pacer_init(struct obs_pw_frame_pacer *pacer)
{
	pacer->queued = 0;
	pacer->shown = OBS_PW_FRAME_NONE;
	pacer->pushes = 0;
	pacer->recent_pushes[0] = 0;
	pacer->recent_pushes[1] = 0;
}

static uint64_t pop_oldest(struct obs_pw_frame_pacer *pacer)
{
	uint64_t frame = pacer->queue[0];

	pacer->queued--;
	memmove(pacer->queue, pacer->queue + 1, pacer->queued * sizeof(pacer->queue[0]));
	return frame;
}

uint64_t obs_pw_frame_pacer_push(struct obs_pw_frame_pacer *pacer, uint64_t frame)
{
	uint64_t released = OBS_PW_FRAME_NONE;

	bool faster = pacer->pushes + 1 + pacer->recent_pushes[0] + pacer->recent_pushes[1] >= FASTER_FRAMES;

	if (pacer->queued == MAX_QUEUED || (faster && pacer->queued > 0))
		released = pop_oldest(pacer);

	pacer->pushes++;

	pacer->queue[pacer->queued++] = frame;
	return released;
}

uint64_t obs_pw_frame_pacer_tick(struct obs_pw_frame_pacer *pacer, uint64_t *released)
{
	*released = OBS_PW_FRAME_NONE;
	pacer->recent_pushes[1] = pacer->recent_pushes[0];
	pacer->recent_pushes[0] = pacer->pushes;
	pacer->pushes = 0;

	if (pacer->queued > 0) {
		*released = pacer->shown;
		pacer->shown = pop_oldest(pacer);
	}

	return pacer->shown;
}

size_t obs_pw_frame_pacer_flush(struct obs_pw_frame_pacer *pacer, uint64_t *released)
{
	size_t count = 0;

	for (size_t i = 0; i < pacer->queued; i++)
		released[count++] = pacer->queue[i];
	if (pacer->shown != OBS_PW_FRAME_NONE)
		released[count++] = pacer->shown;

	obs_pw_frame_pacer_init(pacer);
	return count;
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef MAX_QUEUED
#undef FASTER_FRAMES

/* The C backend's reconnect policy: reconnect-policy.c.h before the Rust
 * port. */
bool obs_pipewire_core_error_is_lost(bool *disconnected, uint32_t id, int res)
{
	/* -EPIPE on the core means the connection to the PipeWire daemon is
	 * gone (e.g. the daemon restarted). It never comes back by itself. */
	if (id != PW_ID_CORE || res != -EPIPE || *disconnected)
		return false;

	*disconnected = true;
	return true;
}

bool obs_pipewire_stream_state_is_lost(bool *disconnected, bool *streamed, bool replacing, enum pw_stream_state state)
{
	if (state == PW_STREAM_STATE_STREAMING)
		*streamed = true;

	/* A stream that failed after streaming does not recover by itself
	 * either (e.g. the producer renegotiated to formats we no longer
	 * accept). Report it like a lost connection so the owner can set
	 * everything up again. On a first connection, errors before that (no
	 * matching format, no target node) would fail the same way again, so
	 * leave those alone. A stream that replaces a lost one is different:
	 * the old one worked, so whatever broke it may pass (a window that is
	 * 0 pixels wide for a moment while it animates), and the owner retries
	 * with a backoff (obs-rust/obs-studio#257). */
	if (state != PW_STREAM_STATE_ERROR || (!*streamed && !replacing) || *disconnected)
		return false;

	*disconnected = true;
	return true;
}

bool obs_pipewire_node_removed_is_lost(bool *disconnected, uint32_t node, uint32_t removed_id)
{
	/* The compositor removes a screencast's node when it ends the
	 * screencast, e.g. because its monitor was switched off or unplugged.
	 * The stream connected to it only pauses and never gets another
	 * frame: a new screencast is a new node, handed out by a new portal
	 * session. */
	if (node == PW_ID_ANY || removed_id != node || *disconnected)
		return false;

	*disconnected = true;
	return true;
}

uint32_t obs_pipewire_reconnect_next_delay(uint32_t *attempts)
{
	uint32_t shift;
	uint32_t delay_ms;

	if (*attempts < UINT32_MAX)
		++*attempts;

	/* Never give up: whatever ended the screencast (a monitor that is
	 * off, a portal or PipeWire that is restarting) can come back at any
	 * time. A user who cancels the portal's dialog ends the retries. */
	if (*attempts >= OBS_PIPEWIRE_RECONNECT_FAST_ATTEMPTS)
		return OBS_PIPEWIRE_RECONNECT_SLOW_DELAY_MS;

	shift = *attempts < 6 ? *attempts : 6;
	delay_ms = 250u << shift;
	if (delay_ms > OBS_PIPEWIRE_RECONNECT_MAX_DELAY_MS)
		delay_ms = OBS_PIPEWIRE_RECONNECT_MAX_DELAY_MS;
	return delay_ms;
}

enum obs_pipewire_reconnect_step obs_pipewire_reconnect_attempt_failed(bool active, bool cancelled_by_user)
{
	if (!active)
		return OBS_PIPEWIRE_RECONNECT_IGNORE;
	return cancelled_by_user ? OBS_PIPEWIRE_RECONNECT_STOP : OBS_PIPEWIRE_RECONNECT_RETRY;
}

enum obs_pipewire_reconnect_stream_state obs_pipewire_reconnect_check_stream(bool streamed, bool showing)
{
	if (streamed)
		return OBS_PIPEWIRE_RECONNECT_STREAM_STARTED;

	/* A hidden source pauses its stream on purpose; it starts when the
	 * source is shown again. */
	return showing ? OBS_PIPEWIRE_RECONNECT_STREAM_FAILED : OBS_PIPEWIRE_RECONNECT_STREAM_WAIT;
}

/* The C backend's obs_pipewire_audio_capture_layout and
 * obs_pipewire_audio_output_frames: the sizes pipewire-audio.c.h read and
 * wrote before the Rust port (#7694), with every block checked as the Rust
 * does. */

/* A block the audio reads: mapped, its chunk inside it and starting on a
 * sample. */
static bool audio_block_valid(const struct obs_pipewire_block *d)
{
	return d->has_data && d->has_chunk && (uint64_t)d->offset + d->size <= d->maxsize &&
	       d->offset % sizeof(float) == 0;
}

bool obs_pipewire_audio_capture_layout(const struct obs_pipewire_audio_capture *capture,
				       const struct obs_pipewire_block *blocks, uint32_t n_blocks,
				       struct obs_pipewire_audio_layout *layout)
{
	if (!capture || !blocks || !layout)
		return false;

	const uint32_t ch = capture->channels;
	struct obs_pipewire_audio_layout found = {0};

	if (ch == 0 || ch > OBS_PIPEWIRE_MAX_AUDIO_CHANNELS || capture->src_channels < ch)
		return false;

	if (capture->planar && n_blocks >= ch) {
		/* One block per channel, as many frames from each. */
		found.frames = UINT32_MAX;
		found.planar = true;
		for (uint32_t i = 0; i < ch; i++) {
			if (!audio_block_valid(&blocks[i]))
				return false;
			found.offset[i] = blocks[i].offset;
			if (blocks[i].size / sizeof(float) < found.frames)
				found.frames = (uint32_t)(blocks[i].size / sizeof(float));
		}
	} else {
		/* All channels interleaved in block 0. */
		if (n_blocks == 0 || !audio_block_valid(&blocks[0]))
			return false;
		found.offset[0] = blocks[0].offset;
		found.frames = (uint32_t)(blocks[0].size / (sizeof(float) * (uint64_t)capture->src_channels));
	}

	if (found.frames == 0)
		return false;
	*layout = found;
	return true;
}

uint32_t obs_pipewire_audio_output_frames(uint32_t channels, uint32_t quantum, uint64_t requested,
					  const struct obs_pipewire_block *blocks, uint32_t n_blocks)
{
	if (!blocks || n_blocks == 0 || !blocks[0].has_data)
		return 0;

	uint32_t frames = quantum;
	if (requested > 0 && requested < (uint64_t)frames)
		frames = (uint32_t)requested;

	const uint32_t ch = channels > OBS_PIPEWIRE_MAX_AUDIO_CHANNELS ? OBS_PIPEWIRE_MAX_AUDIO_CHANNELS : channels;
	uint32_t holds = (uint32_t)(blocks[0].maxsize / sizeof(float));
	/* Only the blocks it writes: all channels' when there are enough, and
	 * only those mapped with a chunk. */
	if (n_blocks >= ch) {
		for (uint32_t i = 0; i < ch; i++) {
			const struct obs_pipewire_block *d = &blocks[i];
			if (d->has_data && d->has_chunk && d->maxsize / sizeof(float) < holds)
				holds = (uint32_t)(d->maxsize / sizeof(float));
		}
	}
	return frames < holds ? frames : holds;
}

/* The C backend's audio clock, consumer channels, speaker layouts and
 * quantum: pw_capture_consumer_thread, pw_audio_chunk_timestamp_ns,
 * pw_audio_channels_to_speakers and pw_audio_clamp_quantum before the Rust
 * port (#7694). */

static uint64_t audio_chunk_timestamp_ns(uint64_t end_ts, uint64_t remaining_frames, uint32_t sample_rate)
{
	if (sample_rate == 0)
		return end_ts;
	const uint64_t remaining_ns = util_mul_div64(remaining_frames, 1000000000ULL, (uint64_t)sample_rate);
	return end_ts >= remaining_ns ? end_ts - remaining_ns : 0ULL;
}

void obs_pipewire_audio_clock_batch(struct obs_pipewire_audio_clock *clock, uint64_t end_ts)
{
	clock->stale_anchor = clock->has_emitted && end_ts == clock->anchor_end_ts;
	clock->anchor_end_ts = end_ts;
}

uint64_t obs_pipewire_audio_clock_chunk(struct obs_pipewire_audio_clock *clock, uint64_t remaining, uint32_t frames,
					uint32_t rate)
{
	uint64_t chunk_ts = clock->stale_anchor ? clock->next_expected_ts
						: audio_chunk_timestamp_ns(clock->anchor_end_ts, remaining, rate);
	if (clock->has_emitted && chunk_ts <= clock->last_chunk_ts)
		chunk_ts = clock->next_expected_ts;

	clock->last_chunk_ts = chunk_ts;
	clock->next_expected_ts =
		chunk_ts + (rate ? util_mul_div64((uint64_t)frames, 1000000000ULL, (uint64_t)rate) : 0);
	clock->has_emitted = true;
	return chunk_ts;
}

uint32_t obs_pipewire_audio_consumer_channels(uint32_t configured, long negotiated)
{
	const uint32_t max_ch = (configured > 0 && configured <= OBS_PIPEWIRE_MAX_AUDIO_CHANNELS)
					? configured
					: OBS_PIPEWIRE_MAX_AUDIO_CHANNELS;
	uint32_t ch = (uint32_t)negotiated;
	if (ch > max_ch)
		ch = max_ch;
	return ch;
}

uint32_t obs_pipewire_audio_speakers(uint32_t channels)
{
	switch (channels) {
	case 1:
		return SPEAKERS_MONO;
	case 2:
		return SPEAKERS_STEREO;
	case 3:
		return SPEAKERS_2POINT1;
	case 4:
		return SPEAKERS_4POINT0;
	case 5:
		return SPEAKERS_4POINT1;
	case 6:
		return SPEAKERS_5POINT1;
	case 8:
		return SPEAKERS_7POINT1;
	default:
		return SPEAKERS_UNKNOWN;
	}
}

uint32_t obs_pipewire_audio_quantum(int64_t raw)
{
	switch (raw) {
	case 32:
	case 64:
	case 128:
	case 256:
	case 512:
	case 1024:
		return (uint32_t)raw;
	default:
		return 128;
	}
}

/* The C backend's negotiated format and buffer requests:
 * pw_capture_on_param_changed and pw_output_on_param_changed before the Rust
 * port (#7694). */

struct obs_pipewire_audio_capture obs_pipewire_audio_negotiated(uint32_t configured, uint32_t format_channels,
								bool planar)
{
	const uint32_t max_ch = (configured > 0 && configured <= OBS_PIPEWIRE_MAX_AUDIO_CHANNELS)
					? configured
					: OBS_PIPEWIRE_MAX_AUDIO_CHANNELS;
	const uint32_t ch = format_channels > max_ch ? max_ch : format_channels;
	const struct obs_pipewire_audio_capture capture = {ch, format_channels, planar};
	return capture;
}

enum {
	OBS_PIPEWIRE_AUDIO_MAX_SERVER_QUANTUM = 8192,
};

struct obs_pipewire_audio_buffers obs_pipewire_audio_capture_buffers(uint32_t src_channels, bool planar)
{
	const uint32_t wire_ch = src_channels > 0 ? src_channels : 1u;
	const int32_t blocks = (planar && src_channels > 0) ? (int32_t)src_channels : 1;
	const int32_t stride = planar ? (int32_t)sizeof(float) : (int32_t)(sizeof(float) * wire_ch);
	const struct obs_pipewire_audio_buffers buffers = {
		blocks,
		stride,
		32 * stride,
		OBS_PIPEWIRE_AUDIO_MAX_SERVER_QUANTUM * stride,
	};
	return buffers;
}

struct obs_pipewire_audio_buffers obs_pipewire_audio_output_buffers(uint32_t channels)
{
	const int32_t stride = (int32_t)sizeof(float);
	const struct obs_pipewire_audio_buffers buffers = {
		(int32_t)channels,
		stride,
		32 * stride,
		OBS_PIPEWIRE_AUDIO_MAX_SERVER_QUANTUM * stride,
	};
	return buffers;
}

/* The C backend's device list and settings: pipewire-audio-nodes.h and the
 * update callbacks of pipewire-audio.c.h before the Rust port (#7694). */

struct obs_pipewire_audio_nodes {
	struct pw_audio_node_list list;
	bool for_output;
};

struct obs_pipewire_audio_nodes *obs_pipewire_audio_nodes_create(bool for_output)
{
	struct obs_pipewire_audio_nodes *nodes = malloc(sizeof(*nodes));
	if (nodes) {
		pw_audio_node_list_init(&nodes->list);
		nodes->for_output = for_output;
	}
	return nodes;
}

bool obs_pipewire_audio_nodes_add(struct obs_pipewire_audio_nodes *nodes, const char *name, const char *description,
				  const char *nick, const char *media_class)
{
	return nodes && pw_audio_node_list_add(&nodes->list, name, description, nick, media_class, nodes->for_output);
}

size_t obs_pipewire_audio_nodes_count(const struct obs_pipewire_audio_nodes *nodes)
{
	return nodes ? nodes->list.count : 0;
}

const char *obs_pipewire_audio_nodes_id(const struct obs_pipewire_audio_nodes *nodes, size_t i)
{
	return nodes && i < nodes->list.count ? nodes->list.items[i].id : NULL;
}

const char *obs_pipewire_audio_nodes_label(const struct obs_pipewire_audio_nodes *nodes, size_t i)
{
	return nodes && i < nodes->list.count ? nodes->list.items[i].label : NULL;
}

void obs_pipewire_audio_nodes_destroy(struct obs_pipewire_audio_nodes *nodes)
{
	if (nodes) {
		pw_audio_node_list_free(&nodes->list);
		free(nodes);
	}
}

uint32_t obs_pipewire_audio_channels(int64_t raw)
{
	if (raw < 1)
		raw = 1;
	if (raw > OBS_PIPEWIRE_MAX_AUDIO_CHANNELS)
		raw = OBS_PIPEWIRE_MAX_AUDIO_CHANNELS;
	return (uint32_t)raw;
}

size_t obs_pipewire_audio_mix(int64_t raw)
{
	if (raw < 0 || raw >= OBS_PIPEWIRE_MAX_AUDIO_MIXES)
		raw = 0;
	return (size_t)raw;
}

/* The C backend's video view, colour mapping and version checks: the crop,
 * push_rotation, get_buffer_flip, the size getters, the colour mappings and
 * parse_pw_version/check_pw_version of pipewire.c.h before the Rust port.
 * The values are SPA_META_TRANSFORMATION_*, GS_FLIP_*, SPA_VIDEO_COLOR_* and
 * VIDEO_CS_* and VIDEO_RANGE_* (pipewire.c.h checks them). */

enum {
	PW_REF_TRANSFORM_NONE,
	PW_REF_TRANSFORM_90,
	PW_REF_TRANSFORM_180,
	PW_REF_TRANSFORM_270,
	PW_REF_TRANSFORM_FLIPPED,
	PW_REF_TRANSFORM_FLIPPED_90,
	PW_REF_TRANSFORM_FLIPPED_180,
	PW_REF_TRANSFORM_FLIPPED_270,
};

bool obs_pipewire_video_has_crop(const struct obs_pipewire_video_view *view)
{
	return view->crop_valid && (view->crop_x != 0 || view->crop_y != 0 || view->crop_width < view->width ||
				    view->crop_height < view->height);
}

static void pw_ref_shown(const struct obs_pipewire_video_view *view, uint32_t *width, uint32_t *height)
{
	const bool has_crop = obs_pipewire_video_has_crop(view);
	*width = has_crop ? view->crop_width : view->width;
	*height = has_crop ? view->crop_height : view->height;
}

static uint32_t pw_ref_turned(const struct obs_pipewire_video_view *view, bool want_width)
{
	uint32_t width, height;
	pw_ref_shown(view, &width, &height);

	switch (view->transform) {
	case PW_REF_TRANSFORM_NONE:
	case PW_REF_TRANSFORM_FLIPPED:
	case PW_REF_TRANSFORM_180:
	case PW_REF_TRANSFORM_FLIPPED_180:
		return want_width ? width : height;
	case PW_REF_TRANSFORM_90:
	case PW_REF_TRANSFORM_FLIPPED_90:
	case PW_REF_TRANSFORM_270:
	case PW_REF_TRANSFORM_FLIPPED_270:
		return want_width ? height : width;
	default:
		return 0;
	}
}

uint32_t obs_pipewire_video_width(const struct obs_pipewire_video_view *view)
{
	return pw_ref_turned(view, true);
}

uint32_t obs_pipewire_video_height(const struct obs_pipewire_video_view *view)
{
	return pw_ref_turned(view, false);
}

uint32_t obs_pipewire_video_flip(uint32_t transform)
{
	switch (transform) {
	case PW_REF_TRANSFORM_FLIPPED:
	case PW_REF_TRANSFORM_FLIPPED_180:
		return 1; /* GS_FLIP_U */
	case PW_REF_TRANSFORM_FLIPPED_90:
	case PW_REF_TRANSFORM_FLIPPED_270:
		return 2; /* GS_FLIP_V */
	default:
		return 0;
	}
}

struct obs_pipewire_video_rotation obs_pipewire_video_rotation(const struct obs_pipewire_video_view *view)
{
	struct obs_pipewire_video_rotation rotation = {0};
	uint32_t width, height;
	pw_ref_shown(view, &width, &height);

	switch (view->transform) {
	case PW_REF_TRANSFORM_90:
	case PW_REF_TRANSFORM_FLIPPED_90:
		rotation = (struct obs_pipewire_video_rotation){90, 0, height};
		break;
	case PW_REF_TRANSFORM_180:
	case PW_REF_TRANSFORM_FLIPPED_180:
		rotation = (struct obs_pipewire_video_rotation){180, width, height};
		break;
	case PW_REF_TRANSFORM_270:
	case PW_REF_TRANSFORM_FLIPPED_270:
		rotation = (struct obs_pipewire_video_rotation){270, width, 0};
		break;
	default:
		break;
	}
	return rotation;
}

int obs_pipewire_video_colorspace(uint32_t matrix)
{
	switch (matrix) {
	case 4:           /* SPA_VIDEO_COLOR_MATRIX_BT601 */
		return 1; /* VIDEO_CS_601 */
	case 3:           /* SPA_VIDEO_COLOR_MATRIX_BT709 */
		return 2; /* VIDEO_CS_709 */
	default:
		return 0; /* VIDEO_CS_DEFAULT */
	}
}

int obs_pipewire_video_range(uint32_t range)
{
	switch (range) {
	case 1:           /* SPA_VIDEO_COLOR_RANGE_0_255 */
		return 2; /* VIDEO_RANGE_FULL */
	case 2:           /* SPA_VIDEO_COLOR_RANGE_16_235 */
		return 1; /* VIDEO_RANGE_PARTIAL */
	default:
		return 0; /* VIDEO_RANGE_DEFAULT */
	}
}

bool obs_pipewire_version_parse(const char *text, struct obs_pipewire_version *version)
{
	if (!text)
		return false;
	return sscanf(text, "%d.%d.%d", &version->major, &version->minor, &version->micro) == 3;
}

bool obs_pipewire_version_at_least(const struct obs_pipewire_version *version, int major, int minor, int micro)
{
	if (version->major != major)
		return version->major > major;
	if (version->minor != minor)
		return version->minor > minor;
	return version->micro >= micro;
}

/* The C backend's cursor read: the cursor block of process_video_sync() in
 * pipewire.c.h, with its offsets checked against the meta (#7694). The
 * original read a bitmap wherever the offsets pointed. */

#define PW_REF_CURSOR_SIZE 28u
#define PW_REF_BITMAP_SIZE 20u

static uint32_t pw_ref_u32_at(const uint8_t *meta, uint32_t at)
{
	uint32_t value;
	memcpy(&value, meta + at, sizeof(value));
	return value;
}

static int32_t pw_ref_i32_at(const uint8_t *meta, uint32_t at)
{
	int32_t value;
	memcpy(&value, meta + at, sizeof(value));
	return value;
}

bool obs_pipewire_cursor_read(const void *meta_data, uint32_t size, struct obs_pipewire_cursor *cursor)
{
	const uint8_t *meta = meta_data;
	struct obs_pipewire_cursor read = {0};

	if (!meta || size < PW_REF_CURSOR_SIZE)
		return false;
	read.id = pw_ref_u32_at(meta, 0);
	if (read.id == 0)
		return false;
	read.x = pw_ref_i32_at(meta, 8);
	read.y = pw_ref_i32_at(meta, 12);
	read.hotspot_x = pw_ref_i32_at(meta, 16);
	read.hotspot_y = pw_ref_i32_at(meta, 20);

	const uint32_t bitmap_offset = pw_ref_u32_at(meta, 24);
	read.has_bitmap = bitmap_offset != 0;
	if (read.has_bitmap && bitmap_offset <= size && size - bitmap_offset >= PW_REF_BITMAP_SIZE) {
		const uint32_t width = pw_ref_u32_at(meta, bitmap_offset + 4);
		const uint32_t height = pw_ref_u32_at(meta, bitmap_offset + 8);
		const uint32_t offset = pw_ref_u32_at(meta, bitmap_offset + 16);

		if (width && height && offset <= UINT32_MAX - bitmap_offset && bitmap_offset + offset <= size) {
			read.format = pw_ref_u32_at(meta, bitmap_offset);
			read.width = width;
			read.height = height;
			read.stride = pw_ref_i32_at(meta, bitmap_offset + 12);
			read.data_offset = bitmap_offset + offset;
			read.data_room = size - read.data_offset;
		}
	}

	*cursor = read;
	return true;
}

uint32_t obs_pipewire_cursor_pitch(const struct obs_pipewire_cursor *cursor, uint32_t bpp)
{
	if (!cursor->width || !cursor->height || !bpp)
		return 0;

	const uint64_t row = (uint64_t)cursor->width * bpp;
	uint64_t pitch = cursor->stride > 0 ? (uint64_t)cursor->stride : 0;
	if (pitch < row)
		pitch = row;
	/* pitch is below 2^35 and height below 2^32: no overflow before the
	 * division. */
	if (cursor->height - 1 > 0 && pitch > (UINT64_MAX - row) / (cursor->height - 1))
		return 0;
	if (pitch * (cursor->height - 1) + row > cursor->data_room)
		return 0;
	return (uint32_t)pitch;
}

#undef PW_REF_CURSOR_SIZE
#undef PW_REF_BITMAP_SIZE

/* The C backend's DMA-BUF modifier lists: drm_format_available() and
 * remove_modifier_from_format() of pipewire.c.h (#7694). The original kept
 * the last modifier from a server before 0.3.40, and wrote through a NULL
 * list when it was empty. */

bool obs_pipewire_drm_format_available(uint32_t drm_format, const uint32_t *drm_formats, size_t n_drm_formats)
{
	for (size_t i = 0; i < n_drm_formats; i++) {
		if (drm_formats[i] == drm_format)
			return true;
	}
	return false;
}

size_t obs_pipewire_modifiers_remove(uint64_t *modifiers, size_t n_modifiers, uint64_t modifier,
				     const struct obs_pipewire_version *server_version)
{
	size_t kept = 0;

	if (!obs_pipewire_version_at_least(server_version, 0, 3, 40))
		return 0;
	for (size_t i = 0; i < n_modifiers; i++) {
		if (modifiers[i] != modifier)
			modifiers[kept++] = modifiers[i];
	}
	return kept;
}

struct obs_pipewire_format_ranges obs_pipewire_format_ranges(const struct obs_pipewire_format_request *request)
{
	struct obs_pipewire_format_ranges ranges;

	if (request->resolution_set) {
		for (size_t i = 0; i < 3; i++)
			ranges.size[i] = request->resolution;
	} else {
		ranges.size[0] = request->video_output;
		ranges.size[1] = (struct obs_pipewire_rectangle){1, 1};
		ranges.size[2] = (struct obs_pipewire_rectangle){8192, 4320};
	}

	if (request->framerate_set) {
		for (size_t i = 0; i < 3; i++)
			ranges.framerate[i] = request->framerate;
	} else {
		ranges.framerate[0] = request->video_fps;
		ranges.framerate[1] = (struct obs_pipewire_fraction){0, 1};
		ranges.framerate[2] = (struct obs_pipewire_fraction){360, 1};
	}
	return ranges;
}

/* The bytes of a format param's pod (obs_linux_pipewire::format_params::pod_size):
 * 200 without modifiers, and the modifier prop of 32 with a long of 8 for
 * each modifier and the preferred one. */
static size_t format_param_pod_size(size_t modifiers)
{
	if (!modifiers)
		return 200;
	return 200 + 32 + 8 * (modifiers + 1);
}

uint32_t obs_pipewire_format_params(const size_t *modifier_counts, uint32_t n_formats,
				    const struct obs_pipewire_version *server, struct obs_pipewire_format_param *params,
				    size_t *size)
{
	uint32_t n = 0;

	*size = 0;
	if (obs_pipewire_version_at_least(server, 0, 3, 33)) {
		for (uint32_t i = 0; i < n_formats; i++) {
			if (!modifier_counts[i])
				continue;
			params[n++] = (struct obs_pipewire_format_param){i, true};
			*size += format_param_pod_size(modifier_counts[i]);
		}
	}
	for (uint32_t i = 0; i < n_formats; i++) {
		params[n++] = (struct obs_pipewire_format_param){i, false};
		*size += format_param_pod_size(0);
	}
	return n;
}
