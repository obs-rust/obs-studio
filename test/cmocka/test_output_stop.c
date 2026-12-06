/* Direct actual-library characterization of obs_output_stop() before its
 * extraction and Rust port (Refs #6239). Preserve these assertions unchanged
 * through the later Rust swap.
 *
 * It pins what the public entry itself decides: the NULL diagnostic, the
 * refusal of an output without plugin data, the no-op for an output that is
 * neither active nor reconnecting (a start still connecting included), the
 * hand-off of a reconnecting output to the forced stop (timestamp 0, stop
 * code cleared), the delayed stop of an encoded output with an active delay
 * (a queued stop message and the "stopping" signal, no plugin stop), and
 * otherwise one "stopping" signal and a plugin stop with the current time,
 * which a stop already in progress does not repeat.
 *
 * The output is registered here and made active by setting its flags, as no
 * encoder is needed to reach the entry's branches; its stop either clears
 * the active flag and ends the (never begun) data capture, or leaves the
 * stop in progress.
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

#define OUTPUT_ID "test_stop_output"

static bool obs_up;

/* What the plugin's stop does. */
static bool stop_ends_capture;

/* The timestamp of the plugin's last stop. */
static uint64_t last_stop_ts;

/* The ordered record of one case: the signals with the stop code they saw,
 * and each call of the plugin's start and stop (a stop with a nonzero
 * timestamp is recorded as "plugin-stop(now)"; last_stop_ts keeps it). */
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
	return "stop output";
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
	last_stop_ts = ts;
	if (ts)
		add_event("plugin-stop(now)");
	else
		add_event("plugin-stop(0)");
	if (stop_ends_capture) {
		os_atomic_set_bool(&output->active, false);
		obs_output_end_data_capture(output);
	}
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
	last_stop_ts = UINT64_MAX;
	stop_ends_capture = true;
	obs_output_t *output = obs_output_create(OUTPUT_ID, "stop", NULL, NULL);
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

static size_t queued_delay_messages(obs_output_t *output)
{
	return output->delay_data.size / sizeof(struct delay_data);
}

static int teardown(void **state)
{
	obs_output_t *output = *state;
	if (!output)
		return 0;
	/* Undo what a case set by hand, then end a stop or start a case left
	 * in progress, or destroy waits. */
	output->active_delay_ns = 0;
	deque_pop_front(&output->delay_data, NULL, output->delay_data.size);
	os_atomic_set_bool(&output->reconnecting, false);
	os_atomic_set_bool(&output->active, false);
	if (os_atomic_load_bool(&output->starting) || stop_in_progress(output)) {
		stop_ends_capture = true;
		obs_output_force_stop(output);
	}
	obs_output_release(output);
	*state = NULL;
	return 0;
}

static void null_output_diagnostic(void **state)
{
	(void)state;
	struct captured_log log = {0};
	capture = &log;
	obs_output_stop(NULL);
	capture = NULL;
	assert_int_equal(log.calls, 1);
	assert_int_equal(log.level, LOG_DEBUG);
	assert_string_equal(log.message, "obs_output_stop: Null 'output' parameter");
}

/* An output without plugin data is refused before any other check, even
 * when it is active and reconnecting. */
static void output_without_data_is_refused(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	void *data = output->context.data;
	os_atomic_set_bool(&output->active, true);
	os_atomic_set_bool(&output->reconnecting, true);
	output->stop_code = OBS_OUTPUT_ERROR;

	output->context.data = NULL;
	obs_output_stop(output);
	output->context.data = data;

	assert_string_equal(events, "");
	assert_int_equal(output->stop_code, OBS_OUTPUT_ERROR);
	assert_false(stop_in_progress(output));
	assert_true(os_atomic_load_bool(&output->reconnecting));
}

/* Neither active nor reconnecting: nothing happens, the stop code is kept. */
static void idle_output_is_a_no_op(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	output->stop_code = OBS_OUTPUT_DISCONNECTED;

	obs_output_stop(output);
	assert_string_equal(events, "");
	assert_int_equal(output->stop_code, OBS_OUTPUT_DISCONNECTED);
	assert_false(stop_in_progress(output));
}

/* A start still connecting is not active: the plain stop leaves it alone
 * (the frontend force-stops a connecting stream). */
static void starting_output_is_left_alone(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	assert_true(obs_output_start(output));

	obs_output_stop(output);
	assert_string_equal(events, "start");
	assert_true(os_atomic_load_bool(&output->starting));
	assert_false(stop_in_progress(output));
}

/* Active: one "stopping" signal, then the plugin's stop with the current
 * time. Unlike the forced stop, the old stop code is kept: the "stop" signal
 * reports it, and only then is it reset to success. */
static void active_output_stops_with_current_time(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	os_atomic_set_bool(&output->active, true);
	output->stop_code = OBS_OUTPUT_DISCONNECTED;

	uint64_t before = os_gettime_ns();
	obs_output_stop(output);
	uint64_t after = os_gettime_ns();

	assert_string_equal(events, "stopping[-5] plugin-stop(now) stop(-5)");
	if (last_stop_ts < before || last_stop_ts > after) {
		fprintf(stderr, "plugin stop timestamp %llu outside [%llu, %llu]\n", (unsigned long long)last_stop_ts,
			(unsigned long long)before, (unsigned long long)after);
		fail();
	}
	assert_int_equal(output->stop_code, OBS_OUTPUT_SUCCESS);
	assert_false(stop_in_progress(output));
	assert_false(obs_output_active(output));
}

/* A stop already in progress: a second plain stop does nothing at all, no
 * signal and no plugin stop (the forced stop would call the plugin again). */
static void stop_in_progress_is_not_repeated(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	os_atomic_set_bool(&output->active, true);
	stop_ends_capture = false;

	obs_output_stop(output);
	assert_string_equal(events, "stopping[0] plugin-stop(now)");
	assert_true(stop_in_progress(output));

	events[0] = '\0';
	output->stop_code = OBS_OUTPUT_ERROR;
	obs_output_stop(output);
	assert_string_equal(events, "");
	assert_int_equal(output->stop_code, OBS_OUTPUT_ERROR);
	assert_true(stop_in_progress(output));
}

/* Reconnecting (here not active, waiting to retry): handed to the forced
 * stop, which clears the stop code, signals "stopping" and stops the plugin
 * with timestamp 0. */
static void reconnecting_output_is_force_stopped(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	os_atomic_set_bool(&output->reconnecting, true);
	output->stop_code = OBS_OUTPUT_DISCONNECTED;

	obs_output_stop(output);
	assert_string_equal(events, "stopping[0] plugin-stop(0) stop(0)");
	assert_int_equal(last_stop_ts, 0);
	assert_false(stop_in_progress(output));
}

/* Reconnecting wins over active and over an active delay. */
static void reconnecting_wins_over_active_delay(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	os_atomic_set_bool(&output->active, true);
	os_atomic_set_bool(&output->reconnecting, true);
	output->active_delay_ns = 1000000000ULL;

	obs_output_stop(output);
	assert_string_equal(events, "stopping[0] plugin-stop(0) stop(0)");
	assert_int_equal(queued_delay_messages(output), 0);
}

/* An encoded output with an active delay queues a stop message stamped with
 * the current time and signals "stopping"; the plugin's stop does not run
 * and the stop code is kept. Each call queues another, even while one waits. */
static void delayed_output_queues_stop(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	os_atomic_set_bool(&output->active, true);
	output->active_delay_ns = 1000000000ULL;
	output->stop_code = OBS_OUTPUT_DISCONNECTED;

	uint64_t before = os_gettime_ns();
	obs_output_stop(output);
	uint64_t after = os_gettime_ns();

	assert_string_equal(events, "stopping[-5]");
	assert_int_equal(output->stop_code, OBS_OUTPUT_DISCONNECTED);
	assert_false(stop_in_progress(output));
	assert_int_equal(queued_delay_messages(output), 1);
	struct delay_data dd;
	deque_peek_front(&output->delay_data, &dd, sizeof(dd));
	assert_int_equal(dd.msg, DELAY_MSG_STOP);
	if (dd.ts < before || dd.ts > after) {
		fprintf(stderr, "delay stop timestamp %llu outside [%llu, %llu]\n", (unsigned long long)dd.ts,
			(unsigned long long)before, (unsigned long long)after);
		fail();
	}

	events[0] = '\0';
	obs_output_stop(output);
	assert_string_equal(events, "stopping[-5]");
	assert_int_equal(queued_delay_messages(output), 2);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(null_output_diagnostic),
		cmocka_unit_test_setup_teardown(output_without_data_is_refused, setup, teardown),
		cmocka_unit_test_setup_teardown(idle_output_is_a_no_op, setup, teardown),
		cmocka_unit_test_setup_teardown(starting_output_is_left_alone, setup, teardown),
		cmocka_unit_test_setup_teardown(active_output_stops_with_current_time, setup, teardown),
		cmocka_unit_test_setup_teardown(stop_in_progress_is_not_repeated, setup, teardown),
		cmocka_unit_test_setup_teardown(reconnecting_output_is_force_stopped, setup, teardown),
		cmocka_unit_test_setup_teardown(reconnecting_wins_over_active_delay, setup, teardown),
		cmocka_unit_test_setup_teardown(delayed_output_queues_stop, setup, teardown),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
