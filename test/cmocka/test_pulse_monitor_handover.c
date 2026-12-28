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

/* obs-rust/obs-studio#7905: one source stops being monitored while another one
 * starts. libobs destroys a source on its own thread, so the old monitor can
 * leave while the new one is open but not listed yet. The queue that opens lost
 * streams again must then stay: without it the new monitor falls silent for
 * good as soon as the server ends its stream or its sink goes away.
 *
 * The log handler runs between the two steps of the new monitor and lets the
 * old one leave right there. Runs against the private PipeWire + WirePlumber +
 * pipewire-pulse stack of test_pulse_monitor_device.py; without it the wrapper
 * exits 77 and ctest reports a skip. */

#define SOURCE_ID "pulse_handover_test_source"
#define SINK "obs_test_handover"

/* A new stream must be there within this time. It takes milliseconds; the
 * rest is for a loaded runner. */
#define REOPEN_TIMEOUT_NS 10000000000ULL

static bool obs_up;

/* ---- The second client ---- */

static pa_mainloop *loop;
static pa_context *client;

struct stream_info {
	unsigned count;
	uint32_t index;
	uint32_t sink;
	char sink_name[128];
};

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
	client = pa_context_new(pa_mainloop_get_api(loop), "obs-test-handover");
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

static void on_stream(pa_context *c, const pa_sink_input_info *info, int eol, void *userdata)
{
	(void)c;
	struct stream_info *stream = userdata;
	if (eol)
		return;
	stream->count++;
	stream->index = info->index;
	stream->sink = info->sink;
}

static void on_sink(pa_context *c, const pa_sink_info *info, int eol, void *userdata)
{
	(void)c;
	struct stream_info *stream = userdata;
	if (!eol)
		snprintf(stream->sink_name, sizeof(stream->sink_name), "%s", info->name);
}

static struct stream_info monitoring_stream(void)
{
	struct stream_info stream = {.index = PA_INVALID_INDEX, .sink_name = "(no stream)"};
	finish(pa_context_get_sink_input_info_list(client, on_stream, &stream));
	if (stream.count && stream.sink == PA_INVALID_INDEX) {
		/* PipeWire accepts a stream before it links it to a sink, and
		 * answers a lookup of this index with the default sink (#7931). */
		snprintf(stream.sink_name, sizeof(stream.sink_name), "(not linked to a sink)");
	} else if (stream.count) {
		finish(pa_context_get_sink_info_by_index(client, stream.sink, on_sink, &stream));
	}
	return stream;
}

/* Waits for the one stream to play on `sink`, as another one than `lost`, and
 * to stay for a while: a stream the server is about to end does not count. */
static uint32_t expect_stream(const char *sink, uint32_t lost, const char *when)
{
	struct stream_info stream;
	uint32_t index = PA_INVALID_INDEX;
	uint64_t since = 0;
	uint64_t start = os_gettime_ns();
	uint64_t now = start;

	do {
		stream = monitoring_stream();
		now = os_gettime_ns();
		if (stream.count != 1 || stream.index == lost || strcmp(stream.sink_name, sink) != 0) {
			index = PA_INVALID_INDEX;
		} else if (stream.index != index) {
			index = stream.index;
			since = now;
		} else if (now - since >= 200000000ULL) {
			return index;
		}
		usleep(10000);
	} while (now - start < REOPEN_TIMEOUT_NS);

	fprintf(stderr, "%s: %u streams, monitoring plays on '%s', expected a new stream on '%s'\n", when, stream.count,
		stream.sink_name, sink);
	fail();
	return PA_INVALID_INDEX;
}

/* ---- The monitored source ---- */

static const char *source_name(void *type_data)
{
	(void)type_data;
	return "handover test source";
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

static volatile bool stop_feeding;
static pthread_t feeder;
static obs_source_t *source;

/* The source to release when the next monitor has opened its stream. */
static obs_source_t *leaving;

/* 10 ms of silence every 10 ms: monitoring writes, so it can notice. */
static void *feed(void *param)
{
	(void)param;
	static const float silence[480];
	while (!os_atomic_load_bool(&stop_feeding)) {
		struct obs_source_audio audio = {
			.data = {(const uint8_t *)silence, (const uint8_t *)silence},
			.frames = 480,
			.speakers = SPEAKERS_STEREO,
			.format = AUDIO_FORMAT_FLOAT_PLANAR,
			.samples_per_sec = 48000,
			.timestamp = os_gettime_ns(),
		};
		obs_source_output_audio(source, &audio);
		os_sleep_ms(10);
	}
	return NULL;
}

static void start_monitoring(void)
{
	source = obs_source_create_private(SOURCE_ID, "monitored", NULL);
	assert_non_null(source);
	obs_source_set_monitoring_enabled(source, true);
	os_atomic_set_bool(&stop_feeding, false);
	assert_int_equal(pthread_create(&feeder, NULL, feed, NULL), 0);
}

static void stop_feeder(void)
{
	os_atomic_set_bool(&stop_feeding, true);
	pthread_join(feeder, NULL);
}

static int stop_monitoring(void **state)
{
	(void)state;
	if (!source)
		return 0;
	stop_feeder();
	obs_source_release(source);
	source = NULL;
	return 0;
}

static void a_monitor_that_replaces_the_last_one_recovers(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	assert_true(obs_set_audio_monitoring_device("Sink", SINK));
	start_monitoring();
	uint32_t stream = expect_stream(SINK, PA_INVALID_INDEX, "monitoring started");

	stop_feeder();
	leaving = source;
	start_monitoring();
	assert_null(leaving);
	stream = expect_stream(SINK, stream, "after another source took over");

	finish(pa_context_kill_sink_input(client, stream, NULL, NULL));
	expect_stream(SINK, stream, "after the server ended the stream");
}

static void log_handler(int level, const char *format, va_list args, void *param)
{
	(void)param;
	if (leaving && strstr(format, "Started Monitoring in")) {
		obs_source_t *old = leaving;
		leaving = NULL;
		obs_source_release(old);
		obs_wait_for_destroy_queue();
	}
	if (level <= LOG_ERROR) {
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
	finish(pa_context_load_module(client, "module-null-sink", "sink_name=" SINK, on_index, &module));
	assert_int_not_equal(module, PA_INVALID_INDEX);

	base_set_log_handler(log_handler, NULL);
	/* obs_startup() needs a display on Linux; the case skips without one. */
	obs_up = obs_startup("en-US", NULL, NULL);
	if (!obs_up) {
		fprintf(stderr, "skipped: obs_startup failed (no display?)\n");
		return 0;
	}

	struct obs_audio_info audio = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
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
		cmocka_unit_test_teardown(a_monitor_that_replaces_the_last_one_recovers, stop_monitoring),
	};

	return cmocka_run_group_tests(tests, setup, teardown);
}
