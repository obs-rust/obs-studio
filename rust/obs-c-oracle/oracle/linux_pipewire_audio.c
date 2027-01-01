/* The original process callbacks of plugins/linux-pipewire/pipewire-audio.c.h
 * (legacy/linux-pipewire-audio.h), run on buffers a test describes.
 *
 * This is built where PipeWire's headers are not installed, so it declares the
 * few structs it needs. They are PipeWire's ABI and do not change; the C tests
 * of the plugin use the real ones. The rings, the clock, the semaphore and the
 * stream calls are stand-ins that record what the callbacks do. */
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include "obs.h"

#include "../../../plugins/linux-pipewire/pipewire-helpers.h"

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

/* pipewire/stream.h */
struct pw_buffer {
	struct spa_buffer *buffer;
	void *user_data;
	uint64_t size;
	uint64_t requested;
};
struct pw_stream;
#define PW_CHECK_VERSION(major, minor, micro) 1

/* pipewire-audio.c.h */
enum {
	PW_AUDIO_RING_CAPACITY_FRAMES = 32768,
	PW_AUDIO_CHUNK_FRAMES = 512,
};

/* util/spsc-fifo.h: a ring records what is written to it. */
struct spsc_fifo {
	float *samples;
	uint32_t capacity;
	uint32_t frames;
};

static long oracle_pw_writable_frames(struct spsc_fifo *ring)
{
	(void)ring;
	return PW_AUDIO_RING_CAPACITY_FRAMES;
}

static void oracle_pw_fifo_write(struct spsc_fifo *ring, const float *samples, long frames)
{
	for (long i = 0; i < frames && ring->frames < ring->capacity; i++)
		ring->samples[ring->frames++] = samples[i];
}

static bool oracle_pw_fifo_read(struct spsc_fifo *ring, float *samples, long frames)
{
	(void)ring;
	for (long i = 0; i < frames; i++)
		samples[i] = 1.0f;
	return true;
}

#define spsc_fifo_writable_frames oracle_pw_writable_frames
#define spsc_fifo_write oracle_pw_fifo_write
#define spsc_fifo_read oracle_pw_fifo_read

/* The stream hands over one buffer. */
static struct pw_buffer *oracle_pw_next_buffer;

static struct pw_buffer *oracle_pw_dequeue_buffer(struct pw_stream *stream)
{
	(void)stream;
	struct pw_buffer *b = oracle_pw_next_buffer;
	oracle_pw_next_buffer = NULL;
	return b;
}

static int oracle_pw_queue_buffer(struct pw_stream *stream, struct pw_buffer *buffer)
{
	(void)stream;
	(void)buffer;
	return 0;
}

#define pw_stream_dequeue_buffer oracle_pw_dequeue_buffer
#define pw_stream_queue_buffer oracle_pw_queue_buffer

/* util/platform.h, util/threading.h: one thread, no clock. */
#undef os_gettime_ns
#undef os_atomic_load_bool
#undef os_atomic_load_long
#undef os_atomic_inc_long
#undef os_sem_post
#define os_gettime_ns() ((uint64_t)1)
#define os_atomic_load_bool(ptr) (*(ptr))
#define os_atomic_load_long(ptr) (*(ptr))
#define os_atomic_inc_long(ptr) (++*(ptr))
#define os_sem_post(sem) ((void)(sem))
#define oracle_pw_atomic_store(ptr, value) (*(ptr) = (value))

/* The fields of struct pw_audio_capture and struct pw_audio_output that the
 * callbacks use. */
struct pw_audio_capture {
	struct pw_stream *stream;
	uint32_t channels;
	volatile bool negotiated_planar;
	volatile long negotiated_rate;
	volatile long negotiated_channels;
	volatile long negotiated_src_channels;
	struct spsc_fifo rt_rings[MAX_AUDIO_CHANNELS];
	uint64_t rt_last_timestamp;
	volatile long rt_overruns;
	volatile bool rt_running;
	void *rt_sem;
};

typedef uint32_t (*pw_mmix_pull_fn)(void *ctx, uint32_t frames);

struct pw_audio_output {
	struct pw_stream *stream;
	uint32_t channels;
	uint32_t quantum;
	struct spsc_fifo out_rings[MAX_AUDIO_CHANNELS];
	volatile bool active;
	pw_mmix_pull_fn hw_pull_fn;
	void *hw_pull_ctx;
};

/* GCC's __atomic_store_n, which MSVC does not have. */
#define __atomic_store_n(ptr, value, order) oracle_pw_atomic_store(ptr, value)
#ifndef __ATOMIC_RELEASE
#define __ATOMIC_RELEASE 3
#endif

#include "../legacy/linux-pipewire-audio.h"

enum {
	ORACLE_AUDIO_BLOCKS = 9,
};

/* The spa_buffer a test's blocks describe, each block's memory at `memory`. */
static void oracle_pw_audio_buffer(const struct obs_pipewire_block *blocks, uint32_t n_blocks, float *const *memory,
				   struct spa_chunk *chunks, struct spa_data *datas, struct spa_buffer *buffer)
{
	for (uint32_t i = 0; i < n_blocks; i++) {
		chunks[i] = (struct spa_chunk){blocks[i].offset, blocks[i].size, blocks[i].stride, 0};
		datas[i] = (struct spa_data){0};
		datas[i].maxsize = blocks[i].maxsize;
		datas[i].data = blocks[i].has_data ? memory[i] : NULL;
		datas[i].chunk = blocks[i].has_chunk ? &chunks[i] : NULL;
	}
	*buffer = (struct spa_buffer){.n_datas = n_blocks, .datas = datas};
}

/* Runs the original capture on the buffer, with `capture->channels` and
 * `capture->src_channels` negotiated, into `MAX_AUDIO_CHANNELS` rings of
 * `ring_capacity` samples each. `ring_frames` gets what each ring holds. */
void oracle_pipewire_audio_capture(const struct obs_pipewire_audio_capture *capture,
				   const struct obs_pipewire_block *blocks, uint32_t n_blocks, float *const *memory,
				   float *rings, uint32_t ring_capacity, uint32_t *ring_frames);
void oracle_pipewire_audio_capture(const struct obs_pipewire_audio_capture *capture,
				   const struct obs_pipewire_block *blocks, uint32_t n_blocks, float *const *memory,
				   float *rings, uint32_t ring_capacity, uint32_t *ring_frames)
{
	struct spa_chunk chunks[ORACLE_AUDIO_BLOCKS];
	struct spa_data datas[ORACLE_AUDIO_BLOCKS];
	struct spa_buffer buffer;
	struct pw_buffer pw = {0};
	struct pw_audio_capture cap;

	if (n_blocks > ORACLE_AUDIO_BLOCKS)
		n_blocks = ORACLE_AUDIO_BLOCKS;
	oracle_pw_audio_buffer(blocks, n_blocks, memory, chunks, datas, &buffer);
	pw.buffer = &buffer;

	memset(&cap, 0, sizeof(cap));
	cap.stream = (struct pw_stream *)&cap;
	cap.channels = MAX_AUDIO_CHANNELS;
	cap.negotiated_planar = capture->planar;
	cap.negotiated_rate = 48000;
	cap.negotiated_channels = (long)capture->channels;
	cap.negotiated_src_channels = (long)capture->src_channels;
	cap.rt_running = true;
	for (uint32_t i = 0; i < MAX_AUDIO_CHANNELS; i++)
		cap.rt_rings[i] = (struct spsc_fifo){rings + (size_t)i * ring_capacity, ring_capacity, 0};

	oracle_pw_next_buffer = &pw;
	pw_capture_on_process(&cap);

	for (uint32_t i = 0; i < MAX_AUDIO_CHANNELS; i++)
		ring_frames[i] = cap.rt_rings[i].frames;
}

static uint32_t oracle_pw_pulled;

static uint32_t oracle_pw_pull(void *ctx, uint32_t frames)
{
	(void)ctx;
	oracle_pw_pulled = frames;
	return frames;
}

/* Runs the original output on the buffer with the hardware clock pull set.
 * Returns the frames it pulled (0: no pull), and the size each chunk got
 * (UINT32_MAX: not written) in `chunk_sizes`. */
uint32_t oracle_pipewire_audio_output(uint32_t channels, uint32_t quantum, uint64_t requested,
				      const struct obs_pipewire_block *blocks, uint32_t n_blocks, float *const *memory,
				      uint32_t *chunk_sizes);
uint32_t oracle_pipewire_audio_output(uint32_t channels, uint32_t quantum, uint64_t requested,
				      const struct obs_pipewire_block *blocks, uint32_t n_blocks, float *const *memory,
				      uint32_t *chunk_sizes)
{
	struct spa_chunk chunks[ORACLE_AUDIO_BLOCKS];
	struct spa_data datas[ORACLE_AUDIO_BLOCKS];
	struct spa_buffer buffer;
	struct pw_buffer pw = {0};
	struct pw_audio_output out;

	if (n_blocks > ORACLE_AUDIO_BLOCKS)
		n_blocks = ORACLE_AUDIO_BLOCKS;
	oracle_pw_audio_buffer(blocks, n_blocks, memory, chunks, datas, &buffer);
	for (uint32_t i = 0; i < n_blocks; i++)
		chunks[i].size = UINT32_MAX;
	pw.buffer = &buffer;
	pw.requested = requested;

	memset(&out, 0, sizeof(out));
	out.stream = (struct pw_stream *)&out;
	out.channels = channels;
	out.quantum = quantum;
	out.active = true;
	out.hw_pull_fn = oracle_pw_pull;
	out.hw_pull_ctx = &out;

	oracle_pw_pulled = 0;
	oracle_pw_next_buffer = &pw;
	pw_output_on_process(&out);

	for (uint32_t i = 0; i < n_blocks; i++)
		chunk_sizes[i] = blocks[i].has_chunk ? chunks[i].size : UINT32_MAX;
	return oracle_pw_pulled;
}

void oracle_pipewire_audio_layouts(size_t *layout);
void oracle_pipewire_audio_layouts(size_t *layout)
{
	const size_t values[] = {
		sizeof(struct obs_pipewire_audio_capture),
		offsetof(struct obs_pipewire_audio_capture, channels),
		offsetof(struct obs_pipewire_audio_capture, src_channels),
		offsetof(struct obs_pipewire_audio_capture, planar),
		sizeof(struct obs_pipewire_audio_layout),
		offsetof(struct obs_pipewire_audio_layout, frames),
		offsetof(struct obs_pipewire_audio_layout, planar),
		offsetof(struct obs_pipewire_audio_layout, offset),
		OBS_PIPEWIRE_MAX_AUDIO_CHANNELS,
		MAX_AUDIO_CHANNELS,
	};
	memcpy(layout, values, sizeof(values));
}
