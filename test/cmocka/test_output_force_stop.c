/* Direct actual-library characterization of obs_output_force_stop() before
 * its extraction and Rust port (Refs #6221). Preserve these assertions
 * unchanged through the later Rust swap.
 *
 * It pins what the public entry itself decides: the NULL diagnostic, that
 * the stop code is cleared and the "stopping" signal sent only when no stop
 * is already in progress, and that the plugin's stop always runs, forced,
 * with timestamp 0 (obs_output_stop() passes the current time). The output
 * is registered here; its stop either ends the (never begun) data capture,
 * as rtmp_output does before it connects, or leaves the stop in progress.
 *
 * obs_startup() needs a display on Linux, so there the cases skip without
 * one (run under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>
#include "obs-internal.h"

#define OUTPUT_ID "test_force_stop_output"

static bool obs_up;

/* What the plugin's stop does. */
static bool stop_ends_capture;

/* The ordered record of one case: the signals with the stop code they saw,
 * and each call of the plugin's stop with its timestamp. */
static char events[512];

static void add_event(const char *fmt, ...)
{
	size_t len = strlen(events);
	va_list args;
	if (len)
		len += (size_t)snprintf(events + len, sizeof(events) - len, " ");
	va_start(args, fmt);
	vsnprintf(events + len, sizeof(events) - len, fmt, args);
	va_end(args);
}

static const char *output_name(void *type_data)
{
	(void)type_data;
	return "force stop output";
}

static void *output_create(obs_data_t *settings, obs_output_t *output)
{
	(void)settings;
	return output;
}

static void output_destroy(void *data)
{
	(void)data;
}

static bool output_start(void *data)
{
	(void)data;
	add_event("start");
	return true;
}

static void output_stop(void *data, uint64_t ts)
{
	obs_output_t *output = data;
	add_event("plugin-stop(%llu)", (unsigned long long)ts);
	if (stop_ends_capture)
		obs_output_end_data_capture(output);
}

static void output_encoded_packet(void *data, struct encoder_packet *packet)
{
	(void)data;
	(void)packet;
}

static void on_stopping(void *param, calldata_t *cd)
{
	(void)param;
	obs_output_t *output = calldata_ptr(cd, "output");
	add_event("stopping[%d]", output->stop_code);
}

static void on_stop(void *param, calldata_t *cd)
{
	(void)param;
	add_event("stop(%lld)", calldata_int(cd, "code"));
}

/* Keep warnings and errors only, and every message while a case captures. */
struct captured_log {
	unsigned calls;
	int level;
	char message[256];
};
static struct captured_log *capture;

#if defined(__GNUC__) || defined(__clang__)
__attribute__((format(printf, 2, 0)))
#endif
static void log_handler(int lvl, const char *msg, va_list args, void *p)
{
	(void)p;
	if (capture) {
		capture->calls++;
		capture->level = lvl;
		vsnprintf(capture->message, sizeof(capture->message), msg, args);
		return;
	}
	if (lvl > LOG_WARNING)
		return;
	vfprintf(stderr, msg, args);
	fprintf(stderr, "\n");
}

static int group_setup(void **state)
{
	(void)state;
	base_set_log_handler(log_handler, NULL);
	if (!obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "obs_startup failed (no display?): cases skip\n");
		return 0;
	}
	struct obs_output_info info = {
		.id = OUTPUT_ID,
		/* Encoded, so creating it needs no core video. */
		.flags = OBS_OUTPUT_ENCODED,
		.get_name = output_name,
		.create = output_create,
		.destroy = output_destroy,
		.start = output_start,
		.stop = output_stop,
		.encoded_packet = output_encoded_packet,
	};
	obs_register_output(&info);
	obs_up = true;
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (obs_up)
		obs_shutdown();
	return 0;
}

static int setup(void **state)
{
	if (!obs_up)
		return 0;
	events[0] = '\0';
	stop_ends_capture = true;
	obs_output_t *output = obs_output_create(OUTPUT_ID, "force-stop", NULL, NULL);
	assert_non_null(output);
	signal_handler_t *sh = obs_output_get_signal_handler(output);
	signal_handler_connect(sh, "stopping", on_stopping, NULL);
	signal_handler_connect(sh, "stop", on_stop, NULL);
	*state = output;
	return 0;
}

static bool stop_in_progress(obs_output_t *output)
{
	return os_event_try(output->stopping_event) == EAGAIN;
}

static int teardown(void **state)
{
	obs_output_t *output = *state;
	if (!output)
		return 0;
	/* A case may leave a stop in progress; end it, or destroy waits. */
	if (stop_in_progress(output))
		obs_output_end_data_capture(output);
	obs_output_release(output);
	*state = NULL;
	return 0;
}

static void null_output_diagnostic(void **state)
{
	(void)state;
	struct captured_log log = {0};
	capture = &log;
	obs_output_force_stop(NULL);
	capture = NULL;
	assert_int_equal(log.calls, 1);
	assert_int_equal(log.level, LOG_DEBUG);
	assert_string_equal(log.message, "obs_output_force_stop: Null 'output' parameter");
}

/* Never started: the stop code is cleared before the "stopping" signal, the
 * plugin's stop runs with timestamp 0, and its end of the capture reports
 * success and ends the stop. */
static void idle_output_clears_code_and_stops(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	output->stop_code = OBS_OUTPUT_DISCONNECTED;

	obs_output_force_stop(output);
	assert_string_equal(events, "stopping[0] plugin-stop(0) stop(0)");
	assert_int_equal(output->stop_code, OBS_OUTPUT_SUCCESS);
	assert_false(stop_in_progress(output));
	assert_false(obs_output_active(output));
}

/* Started but not yet capturing (a stream still connecting): the same. */
static void starting_output_clears_code_and_stops(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	assert_true(obs_output_start(output));
	output->stop_code = OBS_OUTPUT_CONNECT_FAILED;

	obs_output_force_stop(output);
	assert_string_equal(events, "start stopping[0] plugin-stop(0) stop(0)");
	assert_false(stop_in_progress(output));
	assert_false(os_atomic_load_bool(&output->starting));

	/* It starts again normally afterwards. */
	events[0] = '\0';
	assert_true(obs_output_start(output));
	assert_string_equal(events, "start");
}

/* A stop already in progress: no second "stopping" signal and the stop code
 * is kept, but the forced stop still reaches the plugin, again with 0. */
static void stop_in_progress_keeps_code_and_signal(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	stop_ends_capture = false;

	obs_output_force_stop(output);
	assert_string_equal(events, "stopping[0] plugin-stop(0)");
	assert_true(stop_in_progress(output));

	events[0] = '\0';
	output->stop_code = OBS_OUTPUT_ERROR;
	obs_output_force_stop(output);
	assert_string_equal(events, "plugin-stop(0)");
	assert_int_equal(output->stop_code, OBS_OUTPUT_ERROR);
	assert_true(stop_in_progress(output));

	/* The plugin ends the stop on the next forced stop. */
	events[0] = '\0';
	stop_ends_capture = true;
	obs_output_force_stop(output);
	assert_string_equal(events, "plugin-stop(0) stop(-4)");
	assert_false(stop_in_progress(output));
}

/* Each forced stop of a stopped output repeats the whole sequence. */
static void repeated_force_stop_repeats(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;

	for (int i = 0; i < 3; i++) {
		events[0] = '\0';
		output->stop_code = OBS_OUTPUT_BAD_PATH;
		obs_output_force_stop(output);
		assert_string_equal(events, "stopping[0] plugin-stop(0) stop(0)");
		assert_false(stop_in_progress(output));
	}
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(null_output_diagnostic),
		cmocka_unit_test_setup_teardown(idle_output_clears_code_and_stops, setup, teardown),
		cmocka_unit_test_setup_teardown(starting_output_clears_code_and_stops, setup, teardown),
		cmocka_unit_test_setup_teardown(stop_in_progress_keeps_code_and_signal, setup, teardown),
		cmocka_unit_test_setup_teardown(repeated_force_stop_repeats, setup, teardown),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
