/* linux-jack: Tier 2 cmocka tests for multi-threaded RT callback decoupling
 * (deferred cycle-time error logging off the RT thread + overrun accounting)
 * and multi-channel jack_output (raw_audio2 + raw_audio_monitoring ->
 * jack_output_process_callback + underrun zero-fill) (#6435).
 *
 * Uses the real plugin code and jack-stubs without touching test_jack_input.c. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <string.h>
#include <cmocka.h>

#include "plugins/linux-jack/jack-input.c.h"
#include "plugins/linux-jack/jack-wrapper.c.h"

const char *obs_module_text(const char *val)
{
	return val;
}

static const char *source_name = "RT-Mic";
static pthread_mutex_t out_mutex = PTHREAD_MUTEX_INITIALIZER;
static int audio_deliveries;
static float delivered_ch0[64];
static float delivered_ch1[64];
static uint32_t delivered_frames;
enum {
	MAX_RECORDED_CHUNKS = 16,
};
static int chunk_count;
static uint32_t chunk_frames[MAX_RECORDED_CHUNKS];
static uint64_t chunk_ts[MAX_RECORDED_CHUNKS];

static void reset_recorded_chunks(void)
{
	pthread_mutex_lock(&out_mutex);
	audio_deliveries = 0;
	delivered_frames = 0;
	chunk_count = 0;
	memset(chunk_frames, 0, sizeof(chunk_frames));
	memset(chunk_ts, 0, sizeof(chunk_ts));
	pthread_mutex_unlock(&out_mutex);
}

const char *__wrap_obs_source_get_name(const obs_source_t *source)
{
	(void)source;
	return source_name;
}

void __wrap_obs_source_set_async_compensation(obs_source_t *source, bool enable)
{
	(void)source;
	(void)enable;
}

void __wrap_obs_source_output_audio(obs_source_t *source, const struct obs_source_audio *audio)
{
	(void)source;
	pthread_mutex_lock(&out_mutex);
	if (audio->frames > 0 && chunk_count < MAX_RECORDED_CHUNKS) {
		chunk_frames[chunk_count] = audio->frames;
		chunk_ts[chunk_count] = audio->timestamp;
		chunk_count++;
	}
	if (audio->frames > 0 && audio->frames <= 64 && audio->data[0] && audio->data[1]) {
		delivered_frames = audio->frames;
		memcpy(delivered_ch0, audio->data[0], audio->frames * sizeof(float));
		memcpy(delivered_ch1, audio->data[1], audio->frames * sizeof(float));
		audio_deliveries++;
	}
	pthread_mutex_unlock(&out_mutex);
}

const char *__wrap_obs_output_get_name(const obs_output_t *output)
{
	(void)output;
	return "JACK-Out";
}

bool __wrap_obs_output_begin_data_capture(obs_output_t *output, uint32_t flags)
{
	(void)output;
	(void)flags;
	return true;
}

void __wrap_obs_output_end_data_capture(obs_output_t *output)
{
	(void)output;
}

static size_t asked_mixers;

void __wrap_obs_output_set_mixers(obs_output_t *output, size_t mixers)
{
	(void)output;
	asked_mixers = mixers;
}

/* libjack stand-ins */

struct _jack_client {
	int unused;
};
struct _jack_port {
	unsigned index;
};

static struct _jack_client fake_client;
static struct _jack_port fake_ports[8];
static float port_buffers[8][2048];
static bool fail_cycle_times;
static JackProcessCallback active_cb;
static void *active_arg;

jack_client_t *jack_client_open(const char *client_name, jack_options_t options, jack_status_t *status, ...)
{
	(void)client_name;
	(void)options;
	(void)status;
	return &fake_client;
}

int jack_client_close(jack_client_t *client)
{
	(void)client;
	active_cb = NULL;
	active_arg = NULL;
	return 0;
}

jack_port_t *jack_port_register(jack_client_t *client, const char *port_name, const char *port_type,
				unsigned long flags, unsigned long buffer_size)
{
	(void)client;
	(void)port_type;
	(void)flags;
	(void)buffer_size;
	unsigned index = 0;
	if (sscanf(port_name, "in_%u", &index) != 1 && sscanf(port_name, "out_%u", &index) != 1) {
		return NULL;
	}
	if (index < 1 || index > 8) {
		return NULL;
	}
	fake_ports[index - 1].index = index - 1;
	return &fake_ports[index - 1];
}

int jack_set_process_callback(jack_client_t *client, JackProcessCallback process_callback, void *arg)
{
	(void)client;
	active_cb = process_callback;
	active_arg = arg;
	return 0;
}

int jack_activate(jack_client_t *client)
{
	(void)client;
	return 0;
}

jack_nframes_t jack_get_sample_rate(jack_client_t *client)
{
	(void)client;
	return 48000;
}

void *jack_port_get_buffer(jack_port_t *port, jack_nframes_t nframes)
{
	(void)nframes;
	return port_buffers[port->index];
}

int jack_get_cycle_times(const jack_client_t *client, jack_nframes_t *current_frames, jack_time_t *current_usecs,
			 jack_time_t *next_usecs, float *period_usecs)
{
	(void)client;
	if (fail_cycle_times) {
		return 1;
	}
	*current_frames = 0;
	*current_usecs = 1000;
	*next_usecs = 2000;
	*period_usecs = 1000.0f;
	return 0;
}

static void *rt_producer_thread(void *arg)
{
	(void)arg;
	/* Invoke JACK RT callback from a separate thread with cycle-time error. */
	for (int i = 0; i < 32; i++) {
		port_buffers[0][i] = (float)(i + 1) * 0.05f;
		port_buffers[1][i] = -(float)(i + 1) * 0.05f;
	}
	active_cb(32, active_arg);
	return NULL;
}

static void test_jack_input_rt_thread_decoupling(void **state)
{
	(void)state;
	fail_cycle_times = true;
	audio_deliveries = 0;
	delivered_frames = 0;

	obs_data_t *settings = obs_data_create();
	obs_data_set_int(settings, "channels", 2);
	obs_data_set_bool(settings, "startjack", false);

	struct jack_data *data = jack_output_capture.create(settings, (obs_source_t *)0x1);
	assert_non_null(data);

	/* Wait for init thread to activate client and start consumer thread. */
	for (int i = 0; i < 100 && !os_atomic_load_bool(&data->rt_running); i++) {
		os_sleep_ms(10);
	}
	assert_true(os_atomic_load_bool(&data->rt_running));
	assert_non_null(active_cb);

	pthread_t rt_tid;
	assert_int_equal(pthread_create(&rt_tid, NULL, rt_producer_thread, NULL), 0);
	pthread_join(rt_tid, NULL);

	for (int i = 0; i < 100; i++) {
		pthread_mutex_lock(&out_mutex);
		int count = audio_deliveries;
		pthread_mutex_unlock(&out_mutex);
		if (count > 0 && os_atomic_load_long(&data->rt_cycle_time_errors) == 0) {
			break;
		}
		os_sleep_ms(10);
	}

	pthread_mutex_lock(&out_mutex);
	assert_true(audio_deliveries > 0);
	assert_int_equal(delivered_frames, 32);
	for (int i = 0; i < 32; i++) {
		assert_true(delivered_ch0[i] == port_buffers[0][i]);
		assert_true(delivered_ch1[i] == port_buffers[1][i]);
	}
	pthread_mutex_unlock(&out_mutex);
	/* Deferred cycle-time warning counter drained off the RT thread by consumer. */
	assert_int_equal(os_atomic_load_long(&data->rt_cycle_time_errors), 0);

	jack_output_capture.destroy(data);
	obs_data_release(settings);
}

static void test_jack_output_monitoring_and_underrun_zerofill(void **state)
{
	(void)state;
	obs_data_t *settings = obs_data_create();
	obs_data_set_int(settings, "channels", 2);
	obs_data_set_bool(settings, "use_monitoring", true);
	obs_data_set_int(settings, "mix_idx", 0);

	struct jack_output_data *out = jack_audio_output.create(settings, (obs_output_t *)0x2);
	assert_non_null(out);
	assert_true(jack_audio_output.start(out));
	assert_non_null(active_cb);

	float ch0[16];
	float ch1[16];
	for (int i = 0; i < 16; i++) {
		ch0[i] = (float)(i + 1) * 0.25f;
		ch1[i] = -(float)(i + 1) * 0.25f;
	}
	struct audio_data pkt = {0};
	pkt.frames = 16;
	pkt.data[0] = (uint8_t *)ch0;
	pkt.data[1] = (uint8_t *)ch1;

	/* raw_audio2 is ignored while use_monitoring=true; raw_audio_monitoring writes. */
	jack_audio_output.raw_audio2(out, 0, &pkt);
	assert_int_equal(spsc_fifo_readable_frames(&out->out_rings[0]), 0);

	jack_audio_output.raw_audio_monitoring(out, &pkt);
	assert_int_equal(spsc_fifo_readable_frames(&out->out_rings[0]), 16);

	/* Pull 24 frames: first 16 match input, trailing 8 zero-filled on underrun. */
	for (int i = 0; i < 24; i++) {
		port_buffers[0][i] = 99.0f;
		port_buffers[1][i] = 99.0f;
	}
	active_cb(24, active_arg);
	for (int i = 0; i < 16; i++) {
		assert_true(port_buffers[0][i] == ch0[i]);
		assert_true(port_buffers[1][i] == ch1[i]);
	}
	for (int i = 16; i < 24; i++) {
		assert_true(port_buffers[0][i] == 0.0f);
		assert_true(port_buffers[1][i] == 0.0f);
	}

	(jack_audio_output.stop)(out, 0);
	jack_audio_output.destroy(out);
	obs_data_release(settings);
}

/* libobs gives an output only the tracks that it asked for. The output never
 * did, so without the monitoring mix it was silent (#8315). */
static void test_jack_output_asks_for_its_track(void **state)
{
	(void)state;
	for (int track = 0; track < MAX_AUDIO_MIXES; track++) {
		obs_data_t *settings = obs_data_create();
		obs_data_set_int(settings, "channels", 2);
		obs_data_set_bool(settings, "use_monitoring", false);
		obs_data_set_int(settings, "mix_idx", track);

		struct jack_output_data *out = jack_audio_output.create(settings, (obs_output_t *)0x2);
		obs_data_release(settings);
		assert_non_null(out);
		asked_mixers = 0;
		assert_true(jack_audio_output.start(out));
		assert_int_equal(asked_mixers, (size_t)1 << track);
		(jack_audio_output.stop)(out, 0);
		jack_audio_output.destroy(out);
	}
}

struct rt_push_spec {
	jack_nframes_t nframes;
	int count;
};

static void *rt_multi_push_thread(void *arg)
{
	const struct rt_push_spec *spec = (const struct rt_push_spec *)arg;
	for (int c = 0; c < spec->count; c++) {
		active_cb(spec->nframes, active_arg);
	}
	return NULL;
}

static bool wait_for_jack_chunks(int expected)
{
	for (int i = 0; i < 200; i++) {
		pthread_mutex_lock(&out_mutex);
		int count = chunk_count;
		pthread_mutex_unlock(&out_mutex);
		if (count >= expected) {
			return true;
		}
		os_sleep_ms(5);
	}
	return false;
}

/* Regression test for #8111: 1024-frame (2x 512f) and 2048-frame (4x 512f)
 * JACK RT callbacks must emit monotonically advancing per-chunk timestamps
 * spaced by 512 frames, both with cycle times and on the fallback clock. */
static void test_jack_input_chunk_timestamps_advance(void **state)
{
	(void)state;
	const uint64_t expected_step = audio_frames_to_ns(48000, 512);

	obs_data_t *settings = obs_data_create();
	obs_data_set_int(settings, "channels", 2);
	obs_data_set_bool(settings, "startjack", false);

	struct jack_data *data = jack_output_capture.create(settings, (obs_source_t *)0x1);
	assert_non_null(data);

	for (int i = 0; i < 100 && !os_atomic_load_bool(&data->rt_running); i++) {
		os_sleep_ms(10);
	}
	assert_true(os_atomic_load_bool(&data->rt_running));
	assert_non_null(active_cb);

	/* 1024-frame callback with jack_get_cycle_times() succeeding. */
	fail_cycle_times = false;
	reset_recorded_chunks();
	struct rt_push_spec spec1024 = {.nframes = 1024, .count = 1};
	pthread_t rt_tid;
	assert_int_equal(pthread_create(&rt_tid, NULL, rt_multi_push_thread, &spec1024), 0);
	pthread_join(rt_tid, NULL);

	bool got1024 = wait_for_jack_chunks(2);
	int count1024 = 0;
	uint32_t frames1024[2] = {0};
	uint64_t ts1024[2] = {0};
	pthread_mutex_lock(&out_mutex);
	count1024 = chunk_count;
	for (int i = 0; i < 2 && i < count1024; i++) {
		frames1024[i] = chunk_frames[i];
		ts1024[i] = chunk_ts[i];
	}
	pthread_mutex_unlock(&out_mutex);

	/* 2048-frame callback on fallback timestamp path. */
	fail_cycle_times = true;
	reset_recorded_chunks();
	struct rt_push_spec spec2048 = {.nframes = 2048, .count = 1};
	assert_int_equal(pthread_create(&rt_tid, NULL, rt_multi_push_thread, &spec2048), 0);
	pthread_join(rt_tid, NULL);

	bool got2048 = wait_for_jack_chunks(4);
	int count2048 = 0;
	uint32_t frames2048[4] = {0};
	uint64_t ts2048[4] = {0};
	pthread_mutex_lock(&out_mutex);
	count2048 = chunk_count;
	for (int i = 0; i < 4 && i < count2048; i++) {
		frames2048[i] = chunk_frames[i];
		ts2048[i] = chunk_ts[i];
	}
	pthread_mutex_unlock(&out_mutex);

	jack_output_capture.destroy(data);
	obs_data_release(settings);

	assert_true(got1024);
	assert_int_equal(count1024, 2);
	assert_int_equal(frames1024[0], 512);
	assert_int_equal(frames1024[1], 512);
	assert_true(ts1024[1] > ts1024[0]);
	const uint64_t step1024 = ts1024[1] - ts1024[0];
	assert_true(step1024 + 1ULL >= expected_step && step1024 <= expected_step + 1ULL);

	assert_true(got2048);
	assert_int_equal(count2048, 4);
	for (int i = 0; i < 4; i++) {
		assert_int_equal(frames2048[i], 512);
	}
	for (int i = 1; i < 4; i++) {
		assert_true(ts2048[i] > ts2048[i - 1]);
		const uint64_t step = ts2048[i] - ts2048[i - 1];
		assert_true(step + 1ULL >= expected_step && step <= expected_step + 1ULL);
	}
}

/* Regression test for #8111: coalesced 512-frame writes drained together and
 * the shared end-timestamp minus remaining-frames formula (used identically by
 * PipeWire, JACK, and CoreAudio HAL consumers). */
static void test_jack_input_coalesced_512f_and_anchor_math(void **state)
{
	(void)state;
	const uint64_t expected_step = audio_frames_to_ns(48000, 512);
	const uint64_t expected_1024 = audio_frames_to_ns(48000, 1024);

	struct jack_data data;
	memset(&data, 0, sizeof(data));
	data.source = (obs_source_t *)0x1;
	data.channels = 2;
	assert_true(spsc_fifo_init(&data.rt_rings[0], 4096));
	assert_true(spsc_fifo_init(&data.rt_rings[1], 4096));
	os_atomic_set_long(&data.rt_sample_rate, 48000);

	/* Two coalesced 512-frame callbacks anchored at end_ts = 5_000_000_000 ns
	 * (identical to CoreAudio's start_ts + frames_to_ns(1024, 48000)). */
	const uint64_t start_ts = 5000000000ULL - expected_1024;
	const uint64_t end_ts = start_ts + expected_1024;
	spsc_fifo_write(&data.rt_rings[0], port_buffers[0], 512);
	spsc_fifo_write(&data.rt_rings[1], port_buffers[1], 512);
	spsc_fifo_write(&data.rt_rings[0], port_buffers[0], 512);
	spsc_fifo_write(&data.rt_rings[1], port_buffers[1], 512);
	__atomic_store_n(&data.rt_last_timestamp, end_ts, __ATOMIC_RELEASE);

	reset_recorded_chunks();
	jack_drain_rt_rings(&data);

	int count_coal = 0;
	uint32_t frames_coal[2] = {0};
	uint64_t ts_coal[2] = {0};
	pthread_mutex_lock(&out_mutex);
	count_coal = chunk_count;
	for (int i = 0; i < 2 && i < count_coal; i++) {
		frames_coal[i] = chunk_frames[i];
		ts_coal[i] = chunk_ts[i];
	}
	pthread_mutex_unlock(&out_mutex);

	/* Near-zero anchor timestamp clamps cleanly without unsigned underflow. */
	spsc_fifo_write(&data.rt_rings[0], port_buffers[0], 1024);
	spsc_fifo_write(&data.rt_rings[1], port_buffers[1], 1024);
	__atomic_store_n(&data.rt_last_timestamp, 500ULL, __ATOMIC_RELEASE);

	reset_recorded_chunks();
	jack_drain_rt_rings(&data);

	int count_zero = 0;
	uint64_t ts_zero[2] = {0};
	pthread_mutex_lock(&out_mutex);
	count_zero = chunk_count;
	for (int i = 0; i < 2 && i < count_zero; i++) {
		ts_zero[i] = chunk_ts[i];
	}
	pthread_mutex_unlock(&out_mutex);

	spsc_fifo_free(&data.rt_rings[0]);
	spsc_fifo_free(&data.rt_rings[1]);

	assert_int_equal(count_coal, 2);
	assert_int_equal(frames_coal[0], 512);
	assert_int_equal(frames_coal[1], 512);
	assert_int_equal(ts_coal[0], start_ts);
	assert_true(ts_coal[1] > ts_coal[0]);
	const uint64_t step = ts_coal[1] - ts_coal[0];
	assert_true(step + 1ULL >= expected_step && step <= expected_step + 1ULL);

	assert_int_equal(count_zero, 2);
	assert_true(ts_zero[0] < 1000000000ULL);
	assert_true(ts_zero[1] > ts_zero[0]);
	assert_true(ts_zero[1] < 1000000000ULL);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_jack_input_rt_thread_decoupling),
		cmocka_unit_test(test_jack_output_monitoring_and_underrun_zerofill),
		cmocka_unit_test(test_jack_output_asks_for_its_track),
		cmocka_unit_test(test_jack_input_chunk_timestamps_advance),
		cmocka_unit_test(test_jack_input_coalesced_512f_and_anchor_math),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
