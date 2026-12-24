/* Direct actual-library characterization of obs_output_signal_stop() before
 * its extraction and Rust port (Refs #6244). Preserve these assertions
 * unchanged through the later Rust swap.
 *
 * It pins what the public entry itself decides: the NULL diagnostic; the
 * stop code it stores; the stop route (no reconnect: the delay flags and
 * the reconnecting flag cleared, the capture ended with the "stop" signal)
 * for reconnect turned off, a success code, a code other than a disconnect
 * on an output not yet reconnecting, and a reconnect callback that vetoes;
 * and the reconnect route (the capture ended without the "stop" signal,
 * the reconnect started) for a disconnect and for any failure while already
 * reconnecting, including the delay restart reference and the reconnecting
 * flag set before the capture ends while a delay is active (the intentional
 * difference of #5722).
 *
 * The output is registered here and given its state by setting its flags,
 * as no encoder is needed to reach the entry's branches. A started
 * reconnect waits ten seconds before it retries; each case that starts one
 * stops it before the next.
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

#define OUTPUT_ID "test_signal_stop_output"
#define RETRY_SEC 10

static bool obs_up;

/* The ordered record of one case: the "stop" and "reconnect" signals with
 * their codes, and each question to the reconnect callback. */
static char events[512];

/* What the reconnect callback answers. */
static bool callback_allows;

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
	return "signal stop output";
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
	(void)data;
	(void)ts;
	add_event("plugin-stop");
}

static void output_encoded_packet(void *data, struct encoder_packet *packet)
{
	(void)data;
	(void)packet;
}

static void on_stop(void *param, calldata_t *cd)
{
	(void)param;
	add_event("stop(%lld)", calldata_int(cd, "code"));
}

static void on_reconnect(void *param, calldata_t *cd)
{
	(void)param;
	obs_output_t *output = calldata_ptr(cd, "output");
	add_event("reconnect[%d](%llds)", output->stop_code, calldata_int(cd, "timeout_sec"));
}

static bool reconnect_cb(void *param, obs_output_t *output, int code)
{
	add_event("ask(%d)", code);
	assert_ptr_equal(param, output);
	return callback_allows;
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
	callback_allows = true;
	obs_output_t *output = obs_output_create(OUTPUT_ID, "signal stop", NULL, NULL);
	assert_non_null(output);
	obs_output_set_reconnect_settings(output, 20, RETRY_SEC);
	signal_handler_t *sh = obs_output_get_signal_handler(output);
	signal_handler_connect(sh, "stop", on_stop, NULL);
	signal_handler_connect(sh, "reconnect", on_reconnect, NULL);
	*state = output;
	return 0;
}

static bool reconnect_started(void)
{
	return strstr(events, "reconnect[") != NULL;
}

static int teardown(void **state)
{
	obs_output_t *output = *state;
	if (!output)
		return 0;
	/* Stop a reconnect a case started (its thread waits out the retry
	 * delay on this event, then sees it set and clears reconnecting), and
	 * undo what a case set by hand. The thread detaches itself (#7653), so
	 * it is waited for, as obs_output_destroy() does, not joined: joining a
	 * detached thread crashed once it had already ended (#7671). */
	if (reconnect_started()) {
		os_event_signal(output->reconnect_stop_event);
		while (os_atomic_load_long(&output->reconnect_threads_running) > 0)
			os_sleep_ms(1);
	}
	os_atomic_set_bool(&output->reconnecting, false);
	os_atomic_set_bool(&output->delay_active, false);
	os_atomic_set_bool(&output->delay_capturing, false);
	os_atomic_set_long(&output->delay_restart_refs, 0);
	os_atomic_set_bool(&output->data_active, false);
	os_atomic_set_bool(&output->active, false);
	os_event_signal(output->stopping_event);
	obs_output_release(output);
	*state = NULL;
	return 0;
}

static void null_output_diagnostic(void **state)
{
	(void)state;
	struct captured_log log = {0};
	capture = &log;
	obs_output_signal_stop(NULL, OBS_OUTPUT_DISCONNECTED);
	capture = NULL;
	assert_int_equal(log.calls, 1);
	assert_int_equal(log.level, LOG_DEBUG);
	assert_string_equal(log.message, "obs_output_signal_stop: Null 'output' parameter");
}

/* Reconnect turned off: a disconnect ends the capture with the "stop"
 * signal, which reports the stored code; the code is then reset to
 * success. The callback is not asked. */
static void disconnect_without_reconnect_stops(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	obs_output_set_reconnect_settings(output, 0, RETRY_SEC);
	obs_output_set_reconnect_callback(output, reconnect_cb, output);

	obs_output_signal_stop(output, OBS_OUTPUT_DISCONNECTED);
	assert_string_equal(events, "stop(-5)");
	assert_int_equal(output->stop_code, OBS_OUTPUT_SUCCESS);
	assert_false(os_atomic_load_bool(&output->reconnecting));
}

/* Reconnect on: a success never reconnects; the callback is still asked
 * first, and its answer does not matter. */
static void success_stops(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	obs_output_set_reconnect_callback(output, reconnect_cb, output);

	obs_output_signal_stop(output, OBS_OUTPUT_SUCCESS);
	assert_string_equal(events, "ask(0) stop(0)");
	assert_false(os_atomic_load_bool(&output->reconnecting));
}

/* Reconnect on, not yet reconnecting: only a disconnect reconnects; any
 * other failure stops with its code. */
static void other_failure_stops(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;

	obs_output_signal_stop(output, OBS_OUTPUT_ERROR);
	assert_string_equal(events, "stop(-4)");
	assert_int_equal(output->stop_code, OBS_OUTPUT_SUCCESS);
	assert_false(os_atomic_load_bool(&output->reconnecting));
}

/* Reconnect on: a disconnect ends the capture without the "stop" signal and
 * starts the reconnect, which keeps the disconnect code and waits the first
 * retry delay. Not active, so the start still in progress is cleared. */
static void disconnect_reconnects(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	os_atomic_set_bool(&output->starting, true);

	obs_output_signal_stop(output, OBS_OUTPUT_DISCONNECTED);
	assert_string_equal(events, "reconnect[-5](10s)");
	assert_int_equal(output->stop_code, OBS_OUTPUT_DISCONNECTED);
	assert_true(os_atomic_load_bool(&output->reconnecting));
	assert_false(os_atomic_load_bool(&output->starting));
	assert_int_equal(output->reconnect_retries, 1);
}

/* The callback is asked with the code and can veto the reconnect: the
 * output stops instead, with the code it was given. */
static void callback_veto_stops(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	obs_output_set_reconnect_callback(output, reconnect_cb, output);
	callback_allows = false;

	obs_output_signal_stop(output, OBS_OUTPUT_DISCONNECTED);
	assert_string_equal(events, "ask(-5) stop(-5)");
	assert_false(os_atomic_load_bool(&output->reconnecting));
}

/* An allowing callback leaves the reconnect to go ahead. */
static void callback_allow_reconnects(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	obs_output_set_reconnect_callback(output, reconnect_cb, output);

	obs_output_signal_stop(output, OBS_OUTPUT_DISCONNECTED);
	assert_string_equal(events, "ask(-5) reconnect[-5](10s)");
	assert_true(os_atomic_load_bool(&output->reconnecting));
}

/* Already reconnecting (a failed attempt): any code but success retries,
 * counting on from the reconnect in progress: the next delay grows from its
 * last one by the retry exponent (pinned here; each output draws its own),
 * and the code is replaced by the disconnect. */
static void reconnecting_retries_any_failure(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	os_atomic_set_bool(&output->reconnecting, true);
	output->reconnect_retries = 1;
	output->reconnect_retry_cur_msec = 3000;
	output->reconnect_retry_exp = 2.0f;

	obs_output_signal_stop(output, OBS_OUTPUT_CONNECT_FAILED);
	assert_string_equal(events, "reconnect[-5](6s)");
	assert_int_equal(output->stop_code, OBS_OUTPUT_DISCONNECTED);
	assert_true(os_atomic_load_bool(&output->reconnecting));
	assert_int_equal(output->reconnect_retries, 2);
}

/* Already reconnecting, but that reconnect was told to stop: the retry is
 * dropped and reconnecting cleared, with no signal at all. */
static void stopped_reconnect_is_dropped(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	os_atomic_set_bool(&output->reconnecting, true);
	os_event_signal(output->reconnect_stop_event);

	obs_output_signal_stop(output, OBS_OUTPUT_ERROR);
	assert_string_equal(events, "");
	assert_int_equal(output->stop_code, OBS_OUTPUT_ERROR);
	assert_false(os_atomic_load_bool(&output->reconnecting));
}

/* Already reconnecting: a success stops, clearing reconnecting. */
static void reconnecting_success_stops(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	os_atomic_set_bool(&output->reconnecting, true);

	obs_output_signal_stop(output, OBS_OUTPUT_SUCCESS);
	assert_string_equal(events, "stop(0)");
	assert_false(os_atomic_load_bool(&output->reconnecting));
}

/* An active delay on the stop route: both delay flags are cleared before
 * the capture ends, so the next delayed start signals its start again. */
static void stop_clears_delay_flags(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	obs_output_set_reconnect_settings(output, 0, RETRY_SEC);
	os_atomic_set_bool(&output->delay_active, true);
	os_atomic_set_bool(&output->delay_capturing, true);

	obs_output_signal_stop(output, OBS_OUTPUT_DISCONNECTED);
	assert_string_equal(events, "stop(-5)");
	assert_false(os_atomic_load_bool(&output->delay_active));
	assert_false(os_atomic_load_bool(&output->delay_capturing));
	assert_int_equal(os_atomic_load_long(&output->delay_restart_refs), 0);
}

/* An active capture with an active delay on the reconnect route: the delay
 * restart reference is raised and reconnecting is set before the capture
 * ends (#5722), so the capture end keeps the delay active and only stops
 * capturing; the data capture itself stays on for the delayed restart. */
static void reconnect_holds_active_delay(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	os_atomic_set_bool(&output->active, true);
	os_atomic_set_bool(&output->data_active, true);
	os_atomic_set_bool(&output->delay_active, true);
	os_atomic_set_bool(&output->delay_capturing, true);

	obs_output_signal_stop(output, OBS_OUTPUT_DISCONNECTED);
	assert_string_equal(events, "reconnect[-5](10s)");
	assert_int_equal(os_atomic_load_long(&output->delay_restart_refs), 1);
	assert_true(os_atomic_load_bool(&output->reconnecting));
	assert_true(os_atomic_load_bool(&output->delay_active));
	assert_false(os_atomic_load_bool(&output->delay_capturing));
	assert_true(os_atomic_load_bool(&output->data_active));
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(null_output_diagnostic),
		cmocka_unit_test_setup_teardown(disconnect_without_reconnect_stops, setup, teardown),
		cmocka_unit_test_setup_teardown(success_stops, setup, teardown),
		cmocka_unit_test_setup_teardown(other_failure_stops, setup, teardown),
		cmocka_unit_test_setup_teardown(disconnect_reconnects, setup, teardown),
		cmocka_unit_test_setup_teardown(callback_veto_stops, setup, teardown),
		cmocka_unit_test_setup_teardown(callback_allow_reconnects, setup, teardown),
		cmocka_unit_test_setup_teardown(reconnecting_retries_any_failure, setup, teardown),
		cmocka_unit_test_setup_teardown(stopped_reconnect_is_dropped, setup, teardown),
		cmocka_unit_test_setup_teardown(reconnecting_success_stops, setup, teardown),
		cmocka_unit_test_setup_teardown(stop_clears_delay_flags, setup, teardown),
		cmocka_unit_test_setup_teardown(reconnect_holds_active_delay, setup, teardown),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
