/* linux-pipewire: the audio capture and output stay inside the blocks of a
 * buffer, whatever sizes the server sends (#7694).
 *
 * Each block is the front of a larger array. The rest of the array, past the
 * block's maxsize, holds a guard value that must be neither read into a ring
 * nor overwritten. Includes plugins/linux-pipewire/pipewire-audio.c.h
 * directly, as test_pipewire_audio does, and stubs the pw_stream calls. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <string.h>
#include <cmocka.h>

#include "plugins/linux-pipewire/pipewire-audio.c.h"

const char *obs_module_text(const char *val)
{
	return val;
}

void __wrap_obs_source_set_async_compensation(obs_source_t *source, bool enable)
{
	(void)source;
	(void)enable;
}

void __wrap_obs_source_output_audio(obs_source_t *source, const struct obs_source_audio *audio)
{
	(void)source;
	(void)audio;
}

static struct pw_buffer *next_pw_buf;
static int queued_pw_bufs;

struct pw_buffer *__wrap_pw_stream_dequeue_buffer(struct pw_stream *stream)
{
	(void)stream;
	struct pw_buffer *b = next_pw_buf;
	next_pw_buf = NULL;
	return b;
}

int __wrap_pw_stream_queue_buffer(struct pw_stream *stream, struct pw_buffer *buffer)
{
	(void)stream;
	(void)buffer;
	queued_pw_bufs++;
	return 0;
}

int __wrap_pw_stream_update_params(struct pw_stream *stream, const struct spa_pod **params, uint32_t n_params)
{
	(void)stream;
	(void)params;
	(void)n_params;
	return 0;
}

enum {
	ARRAY_FLOATS = 64,
};

static const float guard = 99.0f;

static void fill(float *samples, size_t count, float first, float step)
{
	for (size_t i = 0; i < count; i++)
		samples[i] = first + step * (float)i;
}

static void start_capture(struct pw_audio_capture *cap, bool planar)
{
	memset(cap, 0, sizeof(*cap));
	cap->source = (obs_source_t *)0x1;
	cap->stream = (struct pw_stream *)0x2;
	cap->channels = 2;
	cap->sample_rate = 48000;
	cap->quantum = 64;
	os_atomic_set_bool(&cap->negotiated_planar, planar);
	os_atomic_set_long(&cap->negotiated_channels, 2);
	os_atomic_set_long(&cap->negotiated_src_channels, 2);
	os_atomic_set_long(&cap->negotiated_rate, 48000);
	assert_true(spsc_fifo_init(&cap->rt_rings[0], 1024));
	assert_true(spsc_fifo_init(&cap->rt_rings[1], 1024));
	os_atomic_set_bool(&cap->rt_running, true);
}

static void stop_capture(struct pw_audio_capture *cap)
{
	spsc_fifo_free(&cap->rt_rings[0]);
	spsc_fifo_free(&cap->rt_rings[1]);
}

/* Reads what a ring holds and checks that no guard value got in. */
static long drain_ring(struct spsc_fifo *ring)
{
	float got[1024];
	const long frames = spsc_fifo_readable_frames(ring);
	assert_true(frames <= 1024);
	if (frames > 0)
		assert_true(spsc_fifo_read(ring, got, frames));
	for (long i = 0; i < frames; i++)
		assert_true(got[i] != guard);
	return frames;
}

/* F32P: plane 0 holds 32 frames, plane 1 only 16. The original took plane 0's
 * size for both and read 16 frames past the end of plane 1. */
static void test_capture_reads_no_plane_past_its_block(void **state)
{
	(void)state;
	struct pw_audio_capture cap;
	start_capture(&cap, true);
	queued_pw_bufs = 0;

	float left[ARRAY_FLOATS], right[ARRAY_FLOATS];
	fill(left, ARRAY_FLOATS, 0.0f, 0.01f);
	fill(right, ARRAY_FLOATS, guard, 0.0f);
	fill(right, 16, -0.5f, 0.01f);

	struct spa_chunk chunks[2] = {
		{.offset = 0, .size = 32 * sizeof(float), .stride = (int32_t)sizeof(float)},
		{.offset = 0, .size = 16 * sizeof(float), .stride = (int32_t)sizeof(float)},
	};
	struct spa_data datas[2] = {
		{.type = SPA_DATA_MemFd, .maxsize = 32 * sizeof(float), .data = left, .chunk = &chunks[0]},
		{.type = SPA_DATA_MemFd, .maxsize = 16 * sizeof(float), .data = right, .chunk = &chunks[1]},
	};
	struct spa_buffer sbuf = {.n_datas = 2, .datas = datas};
	struct pw_buffer pbuf = {.buffer = &sbuf};
	next_pw_buf = &pbuf;

	pw_capture_on_process(&cap);
	assert_int_equal(queued_pw_bufs, 1);
	assert_int_equal(drain_ring(&cap.rt_rings[1]), 16);
	assert_int_equal(drain_ring(&cap.rt_rings[0]), 16);
	stop_capture(&cap);
}

/* Interleaved stereo: the chunk starts 16 frames into a block of 16 frames
 * and claims 16 more. The original read all 16 past the block. */
static void test_capture_refuses_a_chunk_past_its_block(void **state)
{
	(void)state;
	struct pw_audio_capture cap;
	start_capture(&cap, false);
	queued_pw_bufs = 0;

	float samples[ARRAY_FLOATS];
	fill(samples, ARRAY_FLOATS, guard, 0.0f);
	fill(samples, 32, 0.0f, 0.01f);

	struct spa_chunk chunk = {
		.offset = 32 * sizeof(float),
		.size = 32 * sizeof(float),
		.stride = (int32_t)(2 * sizeof(float)),
	};
	struct spa_data data = {
		.type = SPA_DATA_MemFd,
		.maxsize = 32 * sizeof(float),
		.data = samples,
		.chunk = &chunk,
	};
	struct spa_buffer sbuf = {.n_datas = 1, .datas = &data};
	struct pw_buffer pbuf = {.buffer = &sbuf};
	next_pw_buf = &pbuf;

	pw_capture_on_process(&cap);
	assert_int_equal(queued_pw_bufs, 1);
	assert_int_equal(drain_ring(&cap.rt_rings[0]), 0);
	assert_int_equal(drain_ring(&cap.rt_rings[1]), 0);
	stop_capture(&cap);
}

/* A chunk that stays inside its block is still read. */
static void test_capture_reads_a_chunk_inside_its_block(void **state)
{
	(void)state;
	struct pw_audio_capture cap;
	start_capture(&cap, false);
	queued_pw_bufs = 0;

	float samples[ARRAY_FLOATS];
	fill(samples, ARRAY_FLOATS, guard, 0.0f);
	fill(samples, 48, 0.0f, 0.01f);

	struct spa_chunk chunk = {
		.offset = 16 * sizeof(float),
		.size = 32 * sizeof(float),
		.stride = (int32_t)(2 * sizeof(float)),
	};
	struct spa_data data = {
		.type = SPA_DATA_MemFd,
		.maxsize = 48 * sizeof(float),
		.data = samples,
		.chunk = &chunk,
	};
	struct spa_buffer sbuf = {.n_datas = 1, .datas = &data};
	struct pw_buffer pbuf = {.buffer = &sbuf};
	next_pw_buf = &pbuf;

	pw_capture_on_process(&cap);
	assert_int_equal(queued_pw_bufs, 1);
	assert_int_equal(drain_ring(&cap.rt_rings[0]), 16);
	assert_int_equal(drain_ring(&cap.rt_rings[1]), 16);
	stop_capture(&cap);
}

/* Plane 0 holds 64 frames, plane 1 only 16. The original sized the write by
 * plane 0 and wrote 48 frames past the end of plane 1. */
static void test_output_writes_no_plane_past_its_block(void **state)
{
	(void)state;
	struct pw_audio_output out;
	memset(&out, 0, sizeof(out));
	out.stream = (struct pw_stream *)0x3;
	out.channels = 2;
	out.sample_rate = 48000;
	out.quantum = 64;
	queued_pw_bufs = 0;

	float left[ARRAY_FLOATS], right[ARRAY_FLOATS];
	fill(left, ARRAY_FLOATS, guard, 0.0f);
	fill(right, ARRAY_FLOATS, guard, 0.0f);

	struct spa_chunk chunks[2] = {{0}, {0}};
	struct spa_data datas[2] = {
		{.type = SPA_DATA_MemFd, .maxsize = 64 * sizeof(float), .data = left, .chunk = &chunks[0]},
		{.type = SPA_DATA_MemFd, .maxsize = 16 * sizeof(float), .data = right, .chunk = &chunks[1]},
	};
	struct spa_buffer sbuf = {.n_datas = 2, .datas = datas};
	struct pw_buffer pbuf = {.buffer = &sbuf};
	next_pw_buf = &pbuf;

	pw_output_on_process(&out);
	assert_int_equal(queued_pw_bufs, 1);
	for (size_t i = 16; i < ARRAY_FLOATS; i++)
		assert_true(right[i] == guard);
	for (size_t i = 0; i < 16; i++) {
		assert_true(left[i] == 0.0f);
		assert_true(right[i] == 0.0f);
	}
	assert_int_equal(chunks[0].size, 16 * sizeof(float));
	assert_int_equal(chunks[1].size, 16 * sizeof(float));
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_capture_reads_no_plane_past_its_block),
		cmocka_unit_test(test_capture_refuses_a_chunk_past_its_block),
		cmocka_unit_test(test_capture_reads_a_chunk_inside_its_block),
		cmocka_unit_test(test_output_writes_no_plane_past_its_block),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
