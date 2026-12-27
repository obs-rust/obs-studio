/* linux-pipewire: Tier 2 cmocka tests for pipewire_audio_capture and
 * pipewire_audio_output (SPA_DATA_MemFd / SPA_AUDIO_FORMAT_F32P planar
 * zero-copy pass-through, quantum clamping, raw_audio2 vs raw_audio_monitoring,
 * and underrun zero-fill) (#6435).
 *
 * Includes plugins/linux-pipewire/pipewire-audio.c.h directly and stubs
 * pw_stream dequeue/queue so both capture and output data planes run cleanly
 * in Linux Tier 2 CI without touching existing PipeWire screencast tests. */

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

static pthread_mutex_t cap_mutex = PTHREAD_MUTEX_INITIALIZER;
static int cap_deliveries;
static enum audio_format cap_format;
static uint32_t cap_frames;
static float cap_ch0[64];
static float cap_ch1[64];
enum {
	MAX_RECORDED_CHUNKS = 16,
};
static int cap_chunk_count;
static uint32_t cap_chunk_frames[MAX_RECORDED_CHUNKS];
static uint64_t cap_chunk_ts[MAX_RECORDED_CHUNKS];

static void reset_cap_chunks(void)
{
	pthread_mutex_lock(&cap_mutex);
	cap_deliveries = 0;
	cap_format = AUDIO_FORMAT_UNKNOWN;
	cap_frames = 0;
	cap_chunk_count = 0;
	memset(cap_chunk_frames, 0, sizeof(cap_chunk_frames));
	memset(cap_chunk_ts, 0, sizeof(cap_chunk_ts));
	pthread_mutex_unlock(&cap_mutex);
}

void __wrap_obs_source_set_async_compensation(obs_source_t *source, bool enable)
{
	(void)source;
	(void)enable;
}

void __wrap_obs_source_output_audio(obs_source_t *source, const struct obs_source_audio *audio)
{
	(void)source;
	pthread_mutex_lock(&cap_mutex);
	if (audio->frames > 0 && cap_chunk_count < MAX_RECORDED_CHUNKS) {
		cap_chunk_frames[cap_chunk_count] = audio->frames;
		cap_chunk_ts[cap_chunk_count] = audio->timestamp;
		cap_chunk_count++;
	}
	if (audio->frames > 0 && audio->frames <= 64 && audio->data[0] && audio->data[1]) {
		cap_format = audio->format;
		cap_frames = audio->frames;
		memcpy(cap_ch0, audio->data[0], audio->frames * sizeof(float));
		memcpy(cap_ch1, audio->data[1], audio->frames * sizeof(float));
		cap_deliveries++;
	}
	pthread_mutex_unlock(&cap_mutex);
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

static int32_t asked_buffer_size;

int __wrap_pw_stream_update_params(struct pw_stream *stream, const struct spa_pod **params, uint32_t n_params)
{
	(void)stream;
	for (uint32_t i = 0; i < n_params; i++) {
		const struct spa_pod_prop *prop = spa_pod_find_prop(params[i], NULL, SPA_PARAM_BUFFERS_size);
		if (!prop)
			continue;
		uint32_t n_values, choice;
		const struct spa_pod *value = spa_pod_get_values(&prop->value, &n_values, &choice);
		/* the first value of a range is the preferred one */
		assert_int_equal(spa_pod_get_int(value, &asked_buffer_size), 0);
	}
	return 0;
}

/* The server decides how many frames it hands over at once, up to its quantum
 * limit of 8192, whatever quantum OBS asks for. PipeWire 1.6 crashes when a
 * capture's buffers are smaller than that (#7669). */
static void test_pipewire_capture_buffers_hold_any_server_quantum(void **state)
{
	(void)state;
	static const uint32_t quanta[] = {32, 128, 1024};
	for (size_t i = 0; i < sizeof(quanta) / sizeof(quanta[0]); i++) {
		struct pw_audio_capture cap = {
			.stream = (struct pw_stream *)0x2,
			.channels = 2,
			.sample_rate = 48000,
			.quantum = quanta[i],
		};
		uint8_t pod[512];
		struct spa_pod_builder b = SPA_POD_BUILDER_INIT(pod, sizeof(pod));
		struct spa_audio_info_raw info =
			SPA_AUDIO_INFO_RAW_INIT(.format = SPA_AUDIO_FORMAT_F32P, .rate = 48000, .channels = 2);

		asked_buffer_size = 0;
		pw_capture_on_param_changed(&cap, SPA_PARAM_Format,
					    spa_format_audio_raw_build(&b, SPA_PARAM_Format, &info));
		assert_int_equal(asked_buffer_size, 8192 * sizeof(float));
	}
}

static void test_pipewire_quantum_clamping(void **state)
{
	(void)state;
	assert_int_equal(pw_audio_clamp_quantum(32), 32);
	assert_int_equal(pw_audio_clamp_quantum(64), 64);
	assert_int_equal(pw_audio_clamp_quantum(128), 128);
	assert_int_equal(pw_audio_clamp_quantum(256), 256);
	assert_int_equal(pw_audio_clamp_quantum(512), 512);
	assert_int_equal(pw_audio_clamp_quantum(1024), 1024);
	assert_int_equal(pw_audio_clamp_quantum(0), PW_AUDIO_DEFAULT_QUANTUM);
	assert_int_equal(pw_audio_clamp_quantum(99), PW_AUDIO_DEFAULT_QUANTUM);
}

static void test_pipewire_capture_planar_f32p_memfd_round_trip(void **state)
{
	(void)state;
	cap_deliveries = 0;
	queued_pw_bufs = 0;

	struct pw_audio_capture cap;
	memset(&cap, 0, sizeof(cap));
	cap.source = (obs_source_t *)0x1;
	cap.stream = (struct pw_stream *)0x2;
	cap.channels = 2;
	cap.sample_rate = 48000;
	cap.quantum = 64;
	os_atomic_set_bool(&cap.negotiated_planar, true);
	os_atomic_set_long(&cap.negotiated_channels, 2);
	os_atomic_set_long(&cap.negotiated_rate, 48000);
	assert_true(spsc_fifo_init(&cap.rt_rings[0], 1024));
	assert_true(spsc_fifo_init(&cap.rt_rings[1], 1024));
	assert_int_equal(os_sem_init(&cap.rt_sem, 0), 0);
	os_atomic_set_bool(&cap.rt_running, true);

	float src_l[32];
	float src_r[32];
	for (int i = 0; i < 32; i++) {
		src_l[i] = (float)(i + 1) * 0.02f;
		src_r[i] = -(float)(i + 1) * 0.02f;
	}

	struct spa_chunk chunks[2] = {
		{.offset = 0, .size = sizeof(src_l), .stride = (int32_t)sizeof(float)},
		{.offset = 0, .size = sizeof(src_r), .stride = (int32_t)sizeof(float)},
	};
	struct spa_data datas[2] = {
		{.type = SPA_DATA_MemFd, .maxsize = sizeof(src_l), .data = src_l, .chunk = &chunks[0]},
		{.type = SPA_DATA_MemFd, .maxsize = sizeof(src_r), .data = src_r, .chunk = &chunks[1]},
	};
	struct spa_buffer sbuf = {.n_datas = 2, .datas = datas};
	struct pw_buffer pbuf = {.buffer = &sbuf};
	next_pw_buf = &pbuf;

	pthread_t consumer_tid;
	assert_int_equal(pthread_create(&consumer_tid, NULL, pw_capture_consumer_thread, &cap), 0);

	pw_capture_on_process(&cap);
	assert_int_equal(queued_pw_bufs, 1);

	for (int i = 0; i < 100; i++) {
		pthread_mutex_lock(&cap_mutex);
		int deliveries = cap_deliveries;
		pthread_mutex_unlock(&cap_mutex);
		if (deliveries > 0) {
			break;
		}
		os_sleep_ms(10);
	}

	os_atomic_set_bool(&cap.rt_running, false);
	os_sem_post(cap.rt_sem);
	pthread_join(consumer_tid, NULL);

	pthread_mutex_lock(&cap_mutex);
	assert_int_equal(cap_deliveries, 1);
	assert_int_equal(cap_format, AUDIO_FORMAT_FLOAT_PLANAR);
	assert_int_equal(cap_frames, 32);
	for (int i = 0; i < 32; i++) {
		assert_true(cap_ch0[i] == src_l[i]);
		assert_true(cap_ch1[i] == src_r[i]);
	}
	pthread_mutex_unlock(&cap_mutex);

	os_sem_destroy(cap.rt_sem);
	spsc_fifo_free(&cap.rt_rings[0]);
	spsc_fifo_free(&cap.rt_rings[1]);
}

static void test_pipewire_output_monitoring_and_zerofill(void **state)
{
	(void)state;
	queued_pw_bufs = 0;

	struct pw_audio_output out;
	memset(&out, 0, sizeof(out));
	out.stream = (struct pw_stream *)0x3;
	out.channels = 2;
	out.sample_rate = 48000;
	out.quantum = 24;
	out.use_monitoring = true;
	assert_true(spsc_fifo_init(&out.out_rings[0], 1024));
	assert_true(spsc_fifo_init(&out.out_rings[1], 1024));
	os_atomic_set_bool(&out.active, true);

	float in_l[16];
	float in_r[16];
	for (int i = 0; i < 16; i++) {
		in_l[i] = (float)(i + 1) * 0.1f;
		in_r[i] = -(float)(i + 1) * 0.1f;
	}
	struct audio_data pkt = {0};
	pkt.frames = 16;
	pkt.data[0] = (uint8_t *)in_l;
	pkt.data[1] = (uint8_t *)in_r;

	/* raw_audio2 skipped when use_monitoring=true; raw_audio_monitoring writes. */
	pw_output_raw_audio2(&out, 0, &pkt);
	assert_int_equal(spsc_fifo_readable_frames(&out.out_rings[0]), 0);
	pw_output_raw_audio_monitoring(&out, &pkt);
	assert_int_equal(spsc_fifo_readable_frames(&out.out_rings[0]), 16);

	float dst_l[24];
	float dst_r[24];
	for (int i = 0; i < 24; i++) {
		dst_l[i] = 42.0f;
		dst_r[i] = 42.0f;
	}
	struct spa_chunk chunks[2] = {{0}, {0}};
	struct spa_data datas[2] = {
		{.type = SPA_DATA_MemFd, .maxsize = sizeof(dst_l), .data = dst_l, .chunk = &chunks[0]},
		{.type = SPA_DATA_MemFd, .maxsize = sizeof(dst_r), .data = dst_r, .chunk = &chunks[1]},
	};
	struct spa_buffer sbuf = {.n_datas = 2, .datas = datas};
	struct pw_buffer pbuf = {.buffer = &sbuf};
	next_pw_buf = &pbuf;

	pw_output_on_process(&out);
	assert_int_equal(queued_pw_bufs, 1);
	assert_int_equal(chunks[0].size, 24u * sizeof(float));
	assert_int_equal(chunks[1].size, 24u * sizeof(float));
	for (int i = 0; i < 16; i++) {
		assert_true(dst_l[i] == in_l[i]);
		assert_true(dst_r[i] == in_r[i]);
	}
	for (int i = 16; i < 24; i++) {
		assert_true(dst_l[i] == 0.0f);
		assert_true(dst_r[i] == 0.0f);
	}

	spsc_fifo_free(&out.out_rings[0]);
	spsc_fifo_free(&out.out_rings[1]);
}

static bool wait_for_cap_chunks(int expected)
{
	for (int i = 0; i < 200; i++) {
		pthread_mutex_lock(&cap_mutex);
		int count = cap_chunk_count;
		pthread_mutex_unlock(&cap_mutex);
		if (count >= expected) {
			return true;
		}
		os_sleep_ms(5);
	}
	return false;
}

/* Regression test for #8111: a 1024-frame callback drained as 512 + 512 must
 * emit monotonically advancing timestamps spaced by 512 frames (~10.67 ms at
 * 48 kHz), not duplicate timestamps on both chunks. */
static void test_pipewire_capture_1024f_advances_chunk_timestamps(void **state)
{
	(void)state;
	reset_cap_chunks();
	queued_pw_bufs = 0;

	struct pw_audio_capture cap;
	memset(&cap, 0, sizeof(cap));
	cap.source = (obs_source_t *)0x1;
	cap.stream = (struct pw_stream *)0x2;
	cap.channels = 2;
	cap.sample_rate = 48000;
	cap.quantum = 1024;
	os_atomic_set_bool(&cap.negotiated_planar, true);
	os_atomic_set_long(&cap.negotiated_channels, 2);
	os_atomic_set_long(&cap.negotiated_rate, 48000);
	assert_true(spsc_fifo_init(&cap.rt_rings[0], 4096));
	assert_true(spsc_fifo_init(&cap.rt_rings[1], 4096));
	assert_int_equal(os_sem_init(&cap.rt_sem, 0), 0);
	os_atomic_set_bool(&cap.rt_running, true);

	float src_l[1024];
	float src_r[1024];
	memset(src_l, 0, sizeof(src_l));
	memset(src_r, 0, sizeof(src_r));

	struct spa_chunk chunks[2] = {
		{.offset = 0, .size = sizeof(src_l), .stride = (int32_t)sizeof(float)},
		{.offset = 0, .size = sizeof(src_r), .stride = (int32_t)sizeof(float)},
	};
	struct spa_data datas[2] = {
		{.type = SPA_DATA_MemFd, .maxsize = sizeof(src_l), .data = src_l, .chunk = &chunks[0]},
		{.type = SPA_DATA_MemFd, .maxsize = sizeof(src_r), .data = src_r, .chunk = &chunks[1]},
	};
	struct spa_buffer sbuf = {.n_datas = 2, .datas = datas};
	struct pw_buffer pbuf = {.buffer = &sbuf};
	next_pw_buf = &pbuf;

	pthread_t consumer_tid;
	assert_int_equal(pthread_create(&consumer_tid, NULL, pw_capture_consumer_thread, &cap), 0);

	const uint64_t before = os_gettime_ns();
	pw_capture_on_process(&cap);
	const uint64_t after = os_gettime_ns();

	assert_true(wait_for_cap_chunks(2));

	os_atomic_set_bool(&cap.rt_running, false);
	os_sem_post(cap.rt_sem);
	pthread_join(consumer_tid, NULL);

	const uint64_t expected_step = audio_frames_to_ns(48000, 512);
	const uint64_t expected_total = audio_frames_to_ns(48000, 1024);

	int count = 0;
	uint32_t frames[2] = {0, 0};
	uint64_t ts[2] = {0, 0};
	pthread_mutex_lock(&cap_mutex);
	count = cap_chunk_count;
	if (count >= 2) {
		frames[0] = cap_chunk_frames[0];
		frames[1] = cap_chunk_frames[1];
		ts[0] = cap_chunk_ts[0];
		ts[1] = cap_chunk_ts[1];
	}
	pthread_mutex_unlock(&cap_mutex);

	os_sem_destroy(cap.rt_sem);
	spsc_fifo_free(&cap.rt_rings[0]);
	spsc_fifo_free(&cap.rt_rings[1]);

	assert_int_equal(count, 2);
	assert_int_equal(frames[0], 512);
	assert_int_equal(frames[1], 512);
	assert_true(ts[1] > ts[0]);
	const uint64_t step = ts[1] - ts[0];
	assert_true(step + 1ULL >= expected_step && step <= expected_step + 1ULL);
	assert_true(ts[0] + expected_total >= before);
	assert_true(ts[0] + expected_total <= after);
}

/* Regression test for #8111: 2048-frame callback (4x 512f) and two coalesced
 * 512-frame callbacks must both emit strictly increasing chunk timestamps
 * spaced by 512 frames, and near-zero timestamps must clamp without underflow. */
static void test_pipewire_capture_2048f_and_coalesced_512f_timestamps(void **state)
{
	(void)state;
	const uint64_t expected_step = audio_frames_to_ns(48000, 512);

	/* Part 1: single 2048-frame callback drained as 4x 512f. */
	reset_cap_chunks();
	queued_pw_bufs = 0;

	struct pw_audio_capture cap;
	memset(&cap, 0, sizeof(cap));
	cap.source = (obs_source_t *)0x1;
	cap.stream = (struct pw_stream *)0x2;
	cap.channels = 2;
	cap.sample_rate = 48000;
	cap.quantum = 1024;
	os_atomic_set_bool(&cap.negotiated_planar, true);
	os_atomic_set_long(&cap.negotiated_channels, 2);
	os_atomic_set_long(&cap.negotiated_rate, 48000);
	assert_true(spsc_fifo_init(&cap.rt_rings[0], 4096));
	assert_true(spsc_fifo_init(&cap.rt_rings[1], 4096));
	assert_int_equal(os_sem_init(&cap.rt_sem, 0), 0);
	os_atomic_set_bool(&cap.rt_running, true);

	float src_l[2048];
	float src_r[2048];
	memset(src_l, 0, sizeof(src_l));
	memset(src_r, 0, sizeof(src_r));

	struct spa_chunk chunks[2] = {
		{.offset = 0, .size = sizeof(src_l), .stride = (int32_t)sizeof(float)},
		{.offset = 0, .size = sizeof(src_r), .stride = (int32_t)sizeof(float)},
	};
	struct spa_data datas[2] = {
		{.type = SPA_DATA_MemFd, .maxsize = sizeof(src_l), .data = src_l, .chunk = &chunks[0]},
		{.type = SPA_DATA_MemFd, .maxsize = sizeof(src_r), .data = src_r, .chunk = &chunks[1]},
	};
	struct spa_buffer sbuf = {.n_datas = 2, .datas = datas};
	struct pw_buffer pbuf = {.buffer = &sbuf};
	next_pw_buf = &pbuf;

	pthread_t consumer_tid;
	assert_int_equal(pthread_create(&consumer_tid, NULL, pw_capture_consumer_thread, &cap), 0);

	pw_capture_on_process(&cap);
	assert_true(wait_for_cap_chunks(4));

	os_atomic_set_bool(&cap.rt_running, false);
	os_sem_post(cap.rt_sem);
	pthread_join(consumer_tid, NULL);

	int count2048 = 0;
	uint32_t frames2048[4] = {0};
	uint64_t ts2048[4] = {0};
	pthread_mutex_lock(&cap_mutex);
	count2048 = cap_chunk_count;
	for (int i = 0; i < 4 && i < count2048; i++) {
		frames2048[i] = cap_chunk_frames[i];
		ts2048[i] = cap_chunk_ts[i];
	}
	pthread_mutex_unlock(&cap_mutex);

	/* Part 2: two coalesced 512-frame callbacks pushed before consumer wakes. */
	reset_cap_chunks();
	os_atomic_set_bool(&cap.rt_running, true);

	chunks[0].size = 512u * sizeof(float);
	chunks[1].size = 512u * sizeof(float);
	next_pw_buf = &pbuf;
	pw_capture_on_process(&cap);
	next_pw_buf = &pbuf;
	pw_capture_on_process(&cap);

	assert_int_equal(pthread_create(&consumer_tid, NULL, pw_capture_consumer_thread, &cap), 0);
	assert_true(wait_for_cap_chunks(2));

	os_atomic_set_bool(&cap.rt_running, false);
	os_sem_post(cap.rt_sem);
	pthread_join(consumer_tid, NULL);

	int count_coal = 0;
	uint32_t frames_coal[2] = {0};
	uint64_t ts_coal[2] = {0};
	pthread_mutex_lock(&cap_mutex);
	count_coal = cap_chunk_count;
	for (int i = 0; i < 2 && i < count_coal; i++) {
		frames_coal[i] = cap_chunk_frames[i];
		ts_coal[i] = cap_chunk_ts[i];
	}
	pthread_mutex_unlock(&cap_mutex);

	/* Part 3: near-zero anchor timestamp clamps cleanly without underflow
	 * while keeping consecutive drained chunks strictly monotonic. */
	reset_cap_chunks();
	os_atomic_set_bool(&cap.rt_running, true);
	spsc_fifo_write(&cap.rt_rings[0], src_l, 1024);
	spsc_fifo_write(&cap.rt_rings[1], src_r, 1024);
	__atomic_store_n(&cap.rt_last_timestamp, 1000ULL, __ATOMIC_RELEASE);
	os_sem_post(cap.rt_sem);

	assert_int_equal(pthread_create(&consumer_tid, NULL, pw_capture_consumer_thread, &cap), 0);
	assert_true(wait_for_cap_chunks(2));

	os_atomic_set_bool(&cap.rt_running, false);
	os_sem_post(cap.rt_sem);
	pthread_join(consumer_tid, NULL);

	int count_zero = 0;
	uint64_t ts_zero[2] = {0};
	pthread_mutex_lock(&cap_mutex);
	count_zero = cap_chunk_count;
	for (int i = 0; i < 2 && i < count_zero; i++) {
		ts_zero[i] = cap_chunk_ts[i];
	}
	pthread_mutex_unlock(&cap_mutex);

	os_sem_destroy(cap.rt_sem);
	spsc_fifo_free(&cap.rt_rings[0]);
	spsc_fifo_free(&cap.rt_rings[1]);

	assert_int_equal(count2048, 4);
	for (int i = 0; i < 4; i++) {
		assert_int_equal(frames2048[i], 512);
	}
	for (int i = 1; i < 4; i++) {
		assert_true(ts2048[i] > ts2048[i - 1]);
		const uint64_t step = ts2048[i] - ts2048[i - 1];
		assert_true(step + 1ULL >= expected_step && step <= expected_step + 1ULL);
	}

	assert_int_equal(count_coal, 2);
	assert_int_equal(frames_coal[0], 512);
	assert_int_equal(frames_coal[1], 512);
	assert_true(ts_coal[1] > ts_coal[0]);
	const uint64_t coalesced_step = ts_coal[1] - ts_coal[0];
	assert_true(coalesced_step + 1ULL >= expected_step && coalesced_step <= expected_step + 1ULL);

	assert_int_equal(count_zero, 2);
	assert_true(ts_zero[0] < 1000000000ULL);
	assert_true(ts_zero[1] > ts_zero[0]);
	assert_true(ts_zero[1] < 1000000000ULL);
}

/* Regression test for #8111: PipeWire negotiating more channels than cap->channels
 * must clamp negotiated_channels so pw_capture_on_process never touches
 * uninitialized rt_rings[cap->channels..]. */
static void test_pipewire_capture_clamps_negotiated_channels_to_initialized_rings(void **state)
{
	(void)state;
	queued_pw_bufs = 0;

	struct pw_audio_capture cap;
	memset(&cap, 0, sizeof(cap));
	cap.source = (obs_source_t *)0x1;
	cap.stream = (struct pw_stream *)0x2;
	cap.channels = 2;
	cap.sample_rate = 48000;
	cap.quantum = 128;
	assert_true(spsc_fifo_init(&cap.rt_rings[0], 1024));
	assert_true(spsc_fifo_init(&cap.rt_rings[1], 1024));
	os_atomic_set_bool(&cap.rt_running, true);

	uint8_t pod[512];
	struct spa_pod_builder b = SPA_POD_BUILDER_INIT(pod, sizeof(pod));
	struct spa_audio_info_raw info =
		SPA_AUDIO_INFO_RAW_INIT(.format = SPA_AUDIO_FORMAT_F32P, .rate = 48000, .channels = 6);

	pw_capture_on_param_changed(&cap, SPA_PARAM_Format, spa_format_audio_raw_build(&b, SPA_PARAM_Format, &info));
	assert_int_equal(os_atomic_load_long(&cap.negotiated_channels), 2);

	float planes[6][32];
	memset(planes, 0, sizeof(planes));
	struct spa_chunk chunks[6];
	struct spa_data datas[6];
	for (int i = 0; i < 6; i++) {
		chunks[i] =
			(struct spa_chunk){.offset = 0, .size = sizeof(planes[i]), .stride = (int32_t)sizeof(float)};
		datas[i] = (struct spa_data){.type = SPA_DATA_MemFd,
					     .maxsize = sizeof(planes[i]),
					     .data = planes[i],
					     .chunk = &chunks[i]};
	}
	struct spa_buffer sbuf = {.n_datas = 6, .datas = datas};
	struct pw_buffer pbuf = {.buffer = &sbuf};
	next_pw_buf = &pbuf;

	pw_capture_on_process(&cap);
	assert_int_equal(queued_pw_bufs, 1);
	assert_int_equal(os_atomic_load_long(&cap.rt_overruns), 0);
	assert_int_equal(spsc_fifo_readable_frames(&cap.rt_rings[0]), 32);
	assert_int_equal(spsc_fifo_readable_frames(&cap.rt_rings[1]), 32);

	spsc_fifo_free(&cap.rt_rings[0]);
	spsc_fifo_free(&cap.rt_rings[1]);
}

/* Regression test for #8111: pw_output_on_param_changed must size buffers to
 * PW_AUDIO_MAX_SERVER_QUANTUM (8192) like capture (#7669). */
static void test_pipewire_output_buffers_hold_any_server_quantum(void **state)
{
	(void)state;
	static const uint32_t quanta[] = {32, 128, 1024};
	for (size_t i = 0; i < sizeof(quanta) / sizeof(quanta[0]); i++) {
		struct pw_audio_output out = {
			.stream = (struct pw_stream *)0x3,
			.channels = 2,
			.sample_rate = 48000,
			.quantum = quanta[i],
		};
		uint8_t pod[512];
		struct spa_pod_builder b = SPA_POD_BUILDER_INIT(pod, sizeof(pod));
		struct spa_audio_info_raw info =
			SPA_AUDIO_INFO_RAW_INIT(.format = SPA_AUDIO_FORMAT_F32P, .rate = 48000, .channels = 2);

		asked_buffer_size = 0;
		pw_output_on_param_changed(&out, SPA_PARAM_Format,
					   spa_format_audio_raw_build(&b, SPA_PARAM_Format, &info));
		assert_int_equal(asked_buffer_size, 8192 * sizeof(float));
	}
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_pipewire_quantum_clamping),
		cmocka_unit_test(test_pipewire_capture_buffers_hold_any_server_quantum),
		cmocka_unit_test(test_pipewire_capture_planar_f32p_memfd_round_trip),
		cmocka_unit_test(test_pipewire_output_monitoring_and_zerofill),
		cmocka_unit_test(test_pipewire_capture_1024f_advances_chunk_timestamps),
		cmocka_unit_test(test_pipewire_capture_2048f_and_coalesced_512f_timestamps),
		cmocka_unit_test(test_pipewire_capture_clamps_negotiated_channels_to_initialized_rings),
		cmocka_unit_test(test_pipewire_output_buffers_hold_any_server_quantum),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
