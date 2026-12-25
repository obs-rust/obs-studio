#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <setjmp.h>
#include <inttypes.h>
#include <pthread.h>
#include <unistd.h>
#include <cmocka.h>
#include "cmocka-compat.h"

#include <pulse/pulseaudio.h>

#include <obs.h>
#include <util/base.h>
#include <util/platform.h>
#include <util/threading.h>

/* End to end for obs-rust/obs-studio#4753: the sound server ends the audio
 * monitoring stream while the connection to it stays up. Connecting a stream
 * only sends the request, so libobs learns of the failure later; monitoring
 * must open the stream again by itself instead of staying silent.
 *
 * Runs libobs audio monitoring against the private PipeWire + WirePlumber +
 * pipewire-pulse stack of test_pulse_monitor_device.py, with two null sinks.
 * A second client kills the monitoring stream, the only sink input there.
 * Without that stack the wrapper exits 77 and ctest reports a skip. */

#define SOURCE_ID "pulse_stream_lost_test_source"
#define SINK_A "obs_test_sink_a"
#define SINK_B "obs_test_sink_b"

/* A new stream must be there within this time. It takes milliseconds after a
 * first failure and about a second after repeated ones; the rest is for a
 * loaded runner. */
#define REOPEN_TIMEOUT_NS 10000000000ULL

/* Failed streams are opened again at most once per this time. */
#define RETRY_NS 1000000000ULL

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
	client = pa_context_new(pa_mainloop_get_api(loop), "obs-test-stream-killer");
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

static uint32_t load_sink(const char *name)
{
	char args[64];
	uint32_t module = PA_INVALID_INDEX;
	snprintf(args, sizeof(args), "sink_name=%s", name);
	finish(pa_context_load_module(client, "module-null-sink", args, on_index, &module));
	assert_int_not_equal(module, PA_INVALID_INDEX);
	return module;
}

static void unload_sink(uint32_t module)
{
	finish(pa_context_unload_module(client, module, NULL, NULL));
}

static void on_server(pa_context *c, const pa_server_info *info, void *userdata)
{
	(void)c;
	snprintf(userdata, 128, "%s", info && info->default_sink_name ? info->default_sink_name : "");
}

/* pipewire-pulse acknowledges a new default before connected clients see it. */
static void set_default_sink(const char *name)
{
	char seen[128] = "";
	finish(pa_context_set_default_sink(client, name, NULL, NULL));
	for (int i = 0; i < 300; i++) {
		finish(pa_context_get_server_info(client, on_server, seen));
		if (strcmp(seen, name) == 0)
			return;
		usleep(10000);
	}
	fprintf(stderr, "the default sink is still '%s', expected '%s'\n", seen, name);
	fail();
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

/* Waits for a stream other than `lost`, however short it lives. */
static uint32_t next_stream(uint32_t lost)
{
	uint64_t start = os_gettime_ns();
	do {
		struct stream_info stream = monitoring_stream();
		if (stream.count && stream.index != lost)
			return stream.index;
		usleep(5000);
	} while (os_gettime_ns() - start < REOPEN_TIMEOUT_NS);

	fprintf(stderr, "no stream was opened again after the server ended one\n");
	fail();
	return PA_INVALID_INDEX;
}

static void kill_stream(uint32_t index)
{
	finish(pa_context_kill_sink_input(client, index, NULL, NULL));
}

/* ---- The monitored source ---- */

static const char *source_name(void *type_data)
{
	(void)type_data;
	return "stream lost test source";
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

static int start_monitoring(void **state)
{
	(void)state;
	if (!obs_up)
		return 0;
	assert_true(obs_set_audio_monitoring_device("Sink A", SINK_A));
	source = obs_source_create_private(SOURCE_ID, "monitored", NULL);
	assert_non_null(source);
	obs_source_set_monitoring_enabled(source, true);
	os_atomic_set_bool(&stop_feeding, false);
	assert_int_equal(pthread_create(&feeder, NULL, feed, NULL), 0);
	return 0;
}

static int stop_monitoring(void **state)
{
	(void)state;
	if (!source)
		return 0;
	os_atomic_set_bool(&stop_feeding, true);
	pthread_join(feeder, NULL);
	obs_source_release(source);
	source = NULL;
	return 0;
}

/* ---- Cases ---- */

static uint32_t module_a;

static void a_killed_stream_comes_back(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	uint32_t stream = expect_stream(SINK_A, PA_INVALID_INDEX, "monitoring started");

	kill_stream(stream);
	expect_stream(SINK_A, stream, "after the server ended the stream");
}

static void a_server_that_ends_every_stream_is_not_flooded(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	uint32_t stream = expect_stream(SINK_A, PA_INVALID_INDEX, "monitoring started");

	/* End each stream as soon as it is there. One is opened at once, and one
	 * per second after it: a slow server or machine only adds to that. */
	uint64_t start = os_gettime_ns();
	kill_stream(stream);
	for (unsigned reopened = 1; reopened <= 3; reopened++) {
		stream = next_stream(stream);
		uint64_t elapsed = os_gettime_ns() - start;
		if (elapsed < (reopened - 1) * RETRY_NS) {
			fprintf(stderr, "%u streams were opened again within %" PRIu64 " ms\n", reopened,
				elapsed / 1000000);
			fail();
		}
		kill_stream(stream);
	}
	expect_stream(SINK_A, stream, "after the server let a stream live");
}

static void a_killed_fallback_stream_comes_back(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	uint32_t stream = expect_stream(SINK_A, PA_INVALID_INDEX, "monitoring started");

	unload_sink(module_a);
	stream = expect_stream(SINK_B, stream, "after the chosen sink was unplugged");
	kill_stream(stream);
	stream = expect_stream(SINK_B, stream, "after the server ended the fallback stream");

	/* It is still the fallback: the chosen sink gets monitoring back. */
	module_a = load_sink(SINK_A);
	expect_stream(SINK_A, stream, "after the chosen sink came back");
}

/* obs-rust/obs-studio#7639: the second reset replaces a stream the server is
 * still creating. That one must end too, instead of staying on the server. */
static void a_stream_replaced_while_connecting_ends(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	uint32_t stream = expect_stream(SINK_A, PA_INVALID_INDEX, "monitoring started");

	for (int i = 0; i < 3; i++) {
		obs_reset_audio_monitoring();
		obs_reset_audio_monitoring();
		stream = expect_stream(SINK_A, stream, "after two resets in a row");
	}
}

static void quiet_log(int level, const char *format, va_list args, void *param)
{
	(void)param;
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
	module_a = load_sink(SINK_A);
	load_sink(SINK_B);
	set_default_sink(SINK_B);

	base_set_log_handler(quiet_log, NULL);
	/* obs_startup() needs a display on Linux; the cases skip without one. */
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
		cmocka_unit_test_setup_teardown(a_killed_stream_comes_back, start_monitoring, stop_monitoring),
		cmocka_unit_test_setup_teardown(a_server_that_ends_every_stream_is_not_flooded, start_monitoring,
						stop_monitoring),
		cmocka_unit_test_setup_teardown(a_killed_fallback_stream_comes_back, start_monitoring, stop_monitoring),
		cmocka_unit_test_setup_teardown(a_stream_replaced_while_connecting_ends, start_monitoring,
						stop_monitoring),
	};

	return cmocka_run_group_tests(tests, setup, teardown);
}
