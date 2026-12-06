/* Direct actual-library characterization of obs_output_end_data_capture()
 * before its extraction and Rust port (Refs #6248). Preserve these
 * assertions unchanged through the later Rust swap.
 *
 * It pins what the public entry itself decides: the NULL diagnostic; the
 * "starting" flag cleared on every route; an output that is not active, or
 * whose data is not active, gets one "stop" signal with the stop code and
 * last error it had, its code reset to success and its stopping event set,
 * and only a stopped encoded output with no end-capture thread running
 * starts the thread that shuts its unstarted encoders down; an active delay
 * with restart references keeps the delay and the data active, sets the
 * stopping event and signals nothing; otherwise the delay ends, the data is
 * no longer active, a video output logs its frame counts, the end-capture
 * thread runs (it clears "active" and sets the stopping event) and "stop"
 * is signalled with the code it had.
 *
 * The output is registered here with no encoders and made active by setting
 * its flags, as no capture is needed to reach the entry's branches.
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

#define OUTPUT_ID "test_end_data_capture_output"

static bool obs_up;

/* The "stop" signals of one case, with their code and last error. */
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
	return "end data capture output";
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
	return true;
}

static void output_stop(void *data, uint64_t ts)
{
	(void)data;
	(void)ts;
}

static void output_encoded_packet(void *data, struct encoder_packet *packet)
{
	(void)data;
	(void)packet;
}

static void on_stop(void *param, calldata_t *cd)
{
	(void)param;
	const char *last_error = calldata_string(cd, "last_error");
	add_event("stop(%lld,%s)", calldata_int(cd, "code"), last_error ? last_error : "null");
}

/* Keep warnings and errors only, and record every message while a case
 * captures. */
struct captured_log {
	unsigned calls;
	int level;
	char first[256];
	unsigned stopping_lines;
};
static struct captured_log *capture;

#if defined(__GNUC__) || defined(__clang__)
__attribute__((format(printf, 2, 0)))
#endif
static void log_handler(int lvl, const char *msg, va_list args, void *p)
{
	(void)p;
	if (capture) {
		char line[256];
		vsnprintf(line, sizeof(line), msg, args);
		if (!capture->calls) {
			capture->level = lvl;
			snprintf(capture->first, sizeof(capture->first), "%s", line);
		}
		capture->calls++;
		if (strcmp(line, "Output 'end': stopping") == 0)
			capture->stopping_lines++;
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
	obs_output_t *output = obs_output_create(OUTPUT_ID, "end", NULL, NULL);
	assert_non_null(output);
	signal_handler_t *sh = obs_output_get_signal_handler(output);
	signal_handler_connect(sh, "stop", on_stop, NULL);
	*state = output;
	return 0;
}

static bool stopping_event_set(obs_output_t *output)
{
	return os_event_try(output->stopping_event) == 0;
}

static bool thread_joinable(obs_output_t *output)
{
	return os_atomic_load_bool(&output->end_data_capture_thread_joinable);
}

/* As obs_output_actual_stop() leaves it before the plugin ends the capture. */
static void stop_in_progress(obs_output_t *output)
{
	os_event_reset(output->stopping_event);
}

static int teardown(void **state)
{
	obs_output_t *output = *state;
	if (!output)
		return 0;
	/* Undo what a case set by hand, so the destroy neither stops nor waits;
	 * it joins an end-capture thread a case started. */
	os_atomic_set_bool(&output->end_data_capture_thread_active, false);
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
	obs_output_end_data_capture(NULL);
	capture = NULL;
	assert_int_equal(log.calls, 1);
	assert_int_equal(log.level, LOG_DEBUG);
	assert_string_equal(log.first, "obs_output_end_data_capture: Null 'output' parameter");
}

/* Not active: "starting" is cleared, one "stop" signal reports the code and
 * last error the output had, then the code is reset to success and the
 * stopping event set. A stopped encoded output starts the thread that shuts
 * its unstarted encoders down; the destroy joins it. */
static void inactive_output_signals_stop(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	os_atomic_set_bool(&output->starting, true);
	output->stop_code = OBS_OUTPUT_CONNECT_FAILED;
	obs_output_set_last_error(output, "no route");
	stop_in_progress(output);

	obs_output_end_data_capture(output);

	assert_string_equal(events, "stop(-2,no route)");
	assert_int_equal(output->stop_code, OBS_OUTPUT_SUCCESS);
	assert_false(os_atomic_load_bool(&output->starting));
	assert_true(stopping_event_set(output));
	assert_true(thread_joinable(output));
	assert_false(obs_output_active(output));
}

/* Each end of a stopped output signals again, and joins the previous
 * unstarted-encoder thread before it starts the next. */
static void inactive_output_signals_each_time(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	output->stop_code = OBS_OUTPUT_DISCONNECTED;

	obs_output_end_data_capture(output);
	obs_output_end_data_capture(output);

	assert_string_equal(events, "stop(-5,null) stop(0,null)");
	assert_true(thread_joinable(output));
}

/* An end-capture thread still running: no second thread, but the "stop"
 * signal and the code reset still happen. */
static void inactive_output_with_thread_running(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	os_atomic_set_bool(&output->end_data_capture_thread_active, true);
	output->stop_code = OBS_OUTPUT_ERROR;
	stop_in_progress(output);

	obs_output_end_data_capture(output);

	assert_string_equal(events, "stop(-4,null)");
	assert_int_equal(output->stop_code, OBS_OUTPUT_SUCCESS);
	assert_true(stopping_event_set(output));
	assert_false(thread_joinable(output));
	assert_true(os_atomic_load_bool(&output->end_data_capture_thread_active));
}

/* A raw output that is not active starts no thread. */
static void inactive_raw_output_starts_no_thread(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	uint32_t flags = output->info.flags;
	output->info.flags = 0;

	obs_output_end_data_capture(output);
	output->info.flags = flags;

	assert_string_equal(events, "stop(0,null)");
	assert_false(thread_joinable(output));
}

/* Active, but its data is not: the same "stop" signal, and no thread (the
 * output is still active). "active" is left as it was. */
static void data_inactive_output_signals_stop(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	os_atomic_set_bool(&output->active, true);
	os_atomic_set_bool(&output->starting, true);
	output->stop_code = OBS_OUTPUT_DISCONNECTED;
	stop_in_progress(output);

	obs_output_end_data_capture(output);

	assert_string_equal(events, "stop(-5,null)");
	assert_int_equal(output->stop_code, OBS_OUTPUT_SUCCESS);
	assert_false(os_atomic_load_bool(&output->starting));
	assert_true(stopping_event_set(output));
	assert_false(thread_joinable(output));
	assert_true(obs_output_active(output));
}

/* Active with an active delay that a restart still holds: "delay_capturing"
 * is cleared, the delay and the data stay active, the stopping event is set
 * and nothing is signalled; the stop code is kept. */
static void delay_restart_holds_capture(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	os_atomic_set_bool(&output->active, true);
	os_atomic_set_bool(&output->data_active, true);
	os_atomic_set_bool(&output->delay_active, true);
	os_atomic_set_bool(&output->delay_capturing, true);
	os_atomic_set_long(&output->delay_restart_refs, 1);
	os_atomic_set_bool(&output->starting, true);
	output->stop_code = OBS_OUTPUT_DISCONNECTED;
	stop_in_progress(output);

	obs_output_end_data_capture(output);

	assert_string_equal(events, "");
	assert_false(os_atomic_load_bool(&output->delay_capturing));
	assert_true(os_atomic_load_bool(&output->delay_active));
	assert_true(os_atomic_load_bool(&output->data_active));
	assert_false(os_atomic_load_bool(&output->starting));
	assert_int_equal(output->stop_code, OBS_OUTPUT_DISCONNECTED);
	assert_true(stopping_event_set(output));
	assert_false(thread_joinable(output));
	assert_true(obs_output_active(output));
}

/* Active with data: the data is no longer active, the end-capture thread
 * clears "active" and sets the stopping event, and "stop" reports the code
 * and last error copied before it started; then the code is reset. An
 * encoded output without video logs no frame counts. */
static void active_output_ends_capture(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	os_atomic_set_bool(&output->active, true);
	os_atomic_set_bool(&output->data_active, true);
	output->stop_code = OBS_OUTPUT_DISCONNECTED;
	obs_output_set_last_error(output, "peer closed");
	stop_in_progress(output);

	struct captured_log log = {0};
	capture = &log;
	obs_output_end_data_capture(output);
	capture = NULL;
	os_event_wait(output->stopping_event);

	assert_string_equal(events, "stop(-5,peer closed)");
	assert_int_equal(output->stop_code, OBS_OUTPUT_SUCCESS);
	assert_false(os_atomic_load_bool(&output->data_active));
	assert_true(thread_joinable(output));
	assert_false(obs_output_active(output));
	assert_int_equal(log.stopping_lines, 0);
}

/* An active delay with no restart references ends with the capture. */
static void delay_ends_with_capture(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	os_atomic_set_bool(&output->active, true);
	os_atomic_set_bool(&output->data_active, true);
	os_atomic_set_bool(&output->delay_active, true);
	os_atomic_set_bool(&output->delay_capturing, true);
	stop_in_progress(output);

	obs_output_end_data_capture(output);
	os_event_wait(output->stopping_event);

	assert_string_equal(events, "stop(0,null)");
	assert_false(os_atomic_load_bool(&output->delay_capturing));
	assert_false(os_atomic_load_bool(&output->delay_active));
	assert_false(os_atomic_load_bool(&output->data_active));
	assert_false(obs_output_active(output));
}

/* A video output logs its frame counts before the thread starts. */
static void video_output_logs_frames(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	uint32_t flags = output->info.flags;
	output->info.flags = OBS_OUTPUT_ENCODED | OBS_OUTPUT_VIDEO;
	os_atomic_set_bool(&output->active, true);
	os_atomic_set_bool(&output->data_active, true);
	stop_in_progress(output);

	struct captured_log log = {0};
	capture = &log;
	obs_output_end_data_capture(output);
	os_event_wait(output->stopping_event);
	capture = NULL;
	output->info.flags = flags;

	assert_int_equal(log.level, LOG_INFO);
	assert_string_equal(log.first, "Output 'end': stopping");
	assert_int_equal(log.stopping_lines, 1);
	assert_string_equal(events, "stop(0,null)");
	assert_false(obs_output_active(output));
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(null_output_diagnostic),
		cmocka_unit_test_setup_teardown(inactive_output_signals_stop, setup, teardown),
		cmocka_unit_test_setup_teardown(inactive_output_signals_each_time, setup, teardown),
		cmocka_unit_test_setup_teardown(inactive_output_with_thread_running, setup, teardown),
		cmocka_unit_test_setup_teardown(inactive_raw_output_starts_no_thread, setup, teardown),
		cmocka_unit_test_setup_teardown(data_inactive_output_signals_stop, setup, teardown),
		cmocka_unit_test_setup_teardown(delay_restart_holds_capture, setup, teardown),
		cmocka_unit_test_setup_teardown(active_output_ends_capture, setup, teardown),
		cmocka_unit_test_setup_teardown(delay_ends_with_capture, setup, teardown),
		cmocka_unit_test_setup_teardown(video_output_logs_frames, setup, teardown),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
