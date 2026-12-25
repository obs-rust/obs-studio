#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <setjmp.h>
#include <pthread.h>
#include <unistd.h>
#include <cmocka.h>
#include "cmocka-compat.h"

#include <pulse/pulseaudio.h>

#include <obs.h>
#include <util/base.h>
#include <util/platform.h>
#include <util/threading.h>

/* obs-rust/obs-studio#7711: how long audio monitoring takes to play what a
 * source outputs. No other test measures it, so a change of the buffer sizes
 * or of the write path could delay the monitored sound and stay green.
 *
 * Runs libobs audio monitoring against the private PipeWire + WirePlumber +
 * pipewire-pulse stack of test_pulse_monitor_device.py. The source outputs
 * silence and a constant level in turns; a second client records the null
 * sink's monitor. The delay is the time from the output of the first packet
 * of a level to the arrival of its first recorded sample. The recording adds
 * its own delay, which is the same for every build, so compare the printed
 * medians of two builds with each other.
 *
 * The check is an upper bound for the median only: a loaded machine makes
 * single delays longer, or lets a level break up. A round that is late for
 * that reason is measured again, up to ROUNDS times; sound that is always
 * late fails every round. Without that stack the wrapper exits 77. */

#define SOURCE_ID "pulse_latency_test_source"
#define SINK "obs_test_latency"
#define RATE 48000
#define PACKET_FRAMES 480
#define STEPS 21
#define STEP_PACKETS 30
#define LEVEL 0.5f
#define MAX_MEDIAN_MS 400.0
#define ROUNDS 3

static bool obs_up;

/* ---- The recording client ---- */

static pa_mainloop *loop;
static pa_context *client;
static pa_stream *recording;

/* When the recording first held the level after silence, per step. */
static uint64_t heard[STEPS + 1];
static size_t heard_count;
static bool was_loud;

static void finish(pa_operation *op)
{
	assert_non_null(op);
	while (pa_operation_get_state(op) == PA_OPERATION_RUNNING)
		assert_true(pa_mainloop_iterate(loop, 1, NULL) >= 0);
	pa_operation_unref(op);
}

static bool client_connect(void)
{
	loop = pa_mainloop_new();
	client = pa_context_new(pa_mainloop_get_api(loop), "obs-test-latency");
	if (pa_context_connect(client, NULL, PA_CONTEXT_NOFLAGS, NULL) < 0)
		return false;
	for (;;) {
		pa_context_state_t state = pa_context_get_state(client);
		if (state == PA_CONTEXT_READY)
			return true;
		if (!PA_CONTEXT_IS_GOOD(state) || pa_mainloop_iterate(loop, 1, NULL) < 0)
			return false;
	}
}

static void on_index(pa_context *c, uint32_t index, void *userdata)
{
	(void)c;
	*(uint32_t *)userdata = index;
}

static void on_recorded(pa_stream *s, size_t bytes, void *userdata)
{
	(void)bytes;
	(void)userdata;
	const void *data;
	size_t size;
	uint64_t now = os_gettime_ns();
	while (pa_stream_readable_size(s) > 0 && pa_stream_peek(s, &data, &size) == 0 && size) {
		const float *samples = data;
		for (size_t i = 0; data && i < size / sizeof(float); i++) {
			bool loud = samples[i] > LEVEL / 2;
			if (loud && !was_loud && heard_count < STEPS + 1) {
				/* The rest of this fragment came after it. */
				uint64_t after = (size / sizeof(float) - i) * 1000000000ULL / RATE;
				heard[heard_count++] = now - after;
			}
			was_loud = loud;
		}
		pa_stream_drop(s);
	}
}

static void start_recording(void)
{
	static const pa_sample_spec spec = {.format = PA_SAMPLE_FLOAT32NE, .rate = RATE, .channels = 1};
	pa_buffer_attr attr = {
		.maxlength = (uint32_t)-1,
		.fragsize = PACKET_FRAMES * sizeof(float),
	};
	recording = pa_stream_new(client, "latency", &spec, NULL);
	assert_non_null(recording);
	pa_stream_set_read_callback(recording, on_recorded, NULL);
	assert_int_equal(pa_stream_connect_record(recording, SINK ".monitor", &attr, PA_STREAM_ADJUST_LATENCY), 0);
	while (pa_stream_get_state(recording) != PA_STREAM_READY) {
		assert_true(PA_STREAM_IS_GOOD(pa_stream_get_state(recording)));
		assert_true(pa_mainloop_iterate(loop, 1, NULL) >= 0);
	}
}

/* ---- The monitored source ---- */

static const char *source_name(void *type_data)
{
	(void)type_data;
	return "latency test source";
}

static void *source_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void source_destroy(void *data)
{
	(void)data;
}

static uint64_t said[STEPS];
static volatile bool feeding_done;

static void output(obs_source_t *source, const float *plane, uint64_t timestamp)
{
	struct obs_source_audio audio = {
		.data = {(const uint8_t *)plane, (const uint8_t *)plane},
		.frames = PACKET_FRAMES,
		.speakers = SPEAKERS_STEREO,
		.format = AUDIO_FORMAT_FLOAT_PLANAR,
		.samples_per_sec = RATE,
		.timestamp = timestamp,
	};
	obs_source_output_audio(source, &audio);
}

static void *feed(void *source)
{
	static const float silence[PACKET_FRAMES];
	static float level[PACKET_FRAMES];
	for (size_t i = 0; i < PACKET_FRAMES; i++)
		level[i] = LEVEL;

	uint64_t t = os_gettime_ns();
	for (size_t step = 0; step < STEPS; step++) {
		for (int n = 0; n < 2 * STEP_PACKETS; n++) {
			bool loud = n >= STEP_PACKETS;
			os_sleepto_ns(t);
			if (n == STEP_PACKETS)
				said[step] = os_gettime_ns();
			output(source, loud ? level : silence, t);
			t += (uint64_t)PACKET_FRAMES * 1000000000ULL / RATE;
		}
	}
	/* Silence plays the last level out of every buffer. */
	for (int n = 0; n < 2 * STEP_PACKETS; n++) {
		os_sleepto_ns(t);
		output(source, silence, t);
		t += (uint64_t)PACKET_FRAMES * 1000000000ULL / RATE;
	}
	os_atomic_set_bool(&feeding_done, true);
	pa_mainloop_wakeup(loop);
	return NULL;
}

static int by_value(const void *a, const void *b)
{
	double x = *(const double *)a, y = *(const double *)b;
	return x < y ? -1 : x > y;
}

/* One source, monitored for STEPS levels: whether most were heard in time. */
static bool measure_round(void)
{
	heard_count = 0;
	was_loud = false;
	os_atomic_set_bool(&feeding_done, false);

	obs_source_t *source = obs_source_create_private(SOURCE_ID, "monitored", NULL);
	assert_non_null(source);
	obs_source_inc_active(source);
	obs_source_set_monitoring_enabled(source, true);

	pthread_t feeder;
	assert_int_equal(pthread_create(&feeder, NULL, feed, source), 0);
	while (!os_atomic_load_bool(&feeding_done))
		assert_true(pa_mainloop_iterate(loop, 1, NULL) >= 0);
	pthread_join(feeder, NULL);
	obs_source_set_monitoring_enabled(source, false);
	obs_source_dec_active(source);
	obs_source_release(source);

	/* Pair each level with the first one heard after it. A break inside a
	 * level is heard as another one; the next step skips it. */
	double delays[STEPS];
	size_t count = 0, next = 0;
	for (size_t step = 0; step < STEPS; step++) {
		uint64_t end = step + 1 < STEPS ? said[step + 1] : UINT64_MAX;
		while (next < heard_count && heard[next] < said[step])
			next++;
		if (next < heard_count && heard[next] < end)
			delays[count++] = (double)(heard[next] - said[step]) / 1000000.0;
	}
	if (count)
		qsort(delays, count, sizeof(delays[0]), by_value);
	double median = count ? delays[count / 2] : -1.0;
	print_message("monitoring delay: median %.1f ms, min %.1f ms, max %.1f ms, %zu of %d levels\n", median,
		      count ? delays[0] : -1.0, count ? delays[count - 1] : -1.0, count, STEPS);

	return count > STEPS / 2 && median < MAX_MEDIAN_MS;
}

static void monitored_sound_is_not_late(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	assert_true(obs_set_audio_monitoring_device("Latency", SINK));
	start_recording();
	bool in_time = false;
	for (int round = 0; round < ROUNDS && !in_time; round++)
		in_time = measure_round();
	assert_true(in_time);
}

static void quiet_log(int level, const char *format, va_list args, void *param)
{
	(void)param;
	if (level <= LOG_WARNING) {
		vfprintf(stderr, format, args);
		fputc('\n', stderr);
	}
}

static int setup(void **state)
{
	(void)state;
	if (!client_connect()) {
		fprintf(stderr, "could not connect to PULSE_SERVER\n");
		return -1;
	}
	uint32_t module = PA_INVALID_INDEX;
	finish(pa_context_load_module(client, "module-null-sink", "sink_name=" SINK " rate=48000 channels=2", on_index,
				      &module));
	assert_int_not_equal(module, PA_INVALID_INDEX);

	base_set_log_handler(quiet_log, NULL);
	/* obs_startup() needs a display on Linux; the case skips without one. */
	obs_up = obs_startup("en-US", NULL, NULL);
	if (!obs_up) {
		fprintf(stderr, "skipped: obs_startup failed (no display?)\n");
		return 0;
	}
	struct obs_audio_info audio = {.samples_per_sec = RATE, .speakers = SPEAKERS_STEREO};
	if (!obs_reset_audio(&audio)) {
		fprintf(stderr, "obs_reset_audio failed\n");
		return -1;
	}
	struct obs_source_info info = {
		.id = SOURCE_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_AUDIO,
		.get_name = source_name,
		.create = source_create,
		.destroy = source_destroy,
	};
	obs_register_source(&info);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	if (obs_up)
		obs_shutdown();
	if (recording) {
		pa_stream_disconnect(recording);
		pa_stream_unref(recording);
	}
	pa_context_disconnect(client);
	pa_context_unref(client);
	pa_mainloop_free(loop);
	return 0;
}

int main(void)
{
	if (!getenv("PULSE_SERVER")) {
		fprintf(stderr, "PULSE_SERVER is not set: run through test_pulse_monitor_device.py\n");
		return 77;
	}
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(monitored_sound_is_not_late),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
