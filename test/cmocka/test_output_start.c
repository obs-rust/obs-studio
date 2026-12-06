/* Direct actual-library characterization of obs_output_start() before its
 * extraction and Rust port (Refs #6242). Preserve these assertions unchanged
 * through the later Rust swap.
 *
 * It pins what the public entry itself decides: the NULL diagnostic, the
 * refusal of an output without plugin data, the refusal of a second start
 * while one is still in progress (with its warning) unless a delay is
 * active, the service gate of a service output (can it try to connect, then
 * initialize, both before the plugin starts), the hand-off to the delayed
 * start when a raw delay is set, and otherwise the actual start, which sends
 * "starting" only when the plugin's start succeeds.
 *
 * The outputs are registered here, encoded so that creating them needs no
 * core video, and no encoder is needed to reach the entry's branches.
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

#define OUTPUT_ID "test_start_output"
#define SERVICE_OUTPUT_ID "test_start_service_output"
#define SERVICE_ID "test_start_service"

static bool obs_up;

/* What the plugin's start and the service's callbacks return. */
static bool start_result;
static bool can_connect_result;
static bool initialize_result;

/* The ordered record of one case: the plugin's starts, the service's
 * callbacks, and the signals with the stop code they saw. */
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
	return "start output";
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
	return start_result;
}

static void output_stop(void *data, uint64_t ts)
{
	obs_output_t *output = data;
	(void)ts;
	os_atomic_set_bool(&output->active, false);
	obs_output_end_data_capture(output);
}

static void output_encoded_packet(void *data, struct encoder_packet *packet)
{
	(void)data;
	(void)packet;
}

static const char *service_name(void *type_data)
{
	(void)type_data;
	return "start service";
}

static void *service_create(obs_data_t *settings, obs_service_t *service)
{
	(void)settings;
	return service;
}

static void service_destroy(void *data)
{
	(void)data;
}

static const char *service_protocol(void *data)
{
	(void)data;
	return "RTMP";
}

static bool service_can_try_to_connect(void *data)
{
	(void)data;
	add_event("can-connect");
	return can_connect_result;
}

static bool service_initialize(void *data, obs_output_t *output)
{
	(void)data;
	(void)output;
	add_event("initialize");
	return initialize_result;
}

static void on_starting(void *param, calldata_t *cd)
{
	(void)param;
	obs_output_t *output = calldata_ptr(cd, "output");
	add_event("starting[%d]", output->stop_code);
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
		.flags = OBS_OUTPUT_ENCODED,
		.get_name = output_name,
		.create = output_create,
		.destroy = output_destroy,
		.start = output_start,
		.stop = output_stop,
		.encoded_packet = output_encoded_packet,
	};
	obs_register_output(&info);
	info.id = SERVICE_OUTPUT_ID;
	info.flags = OBS_OUTPUT_ENCODED | OBS_OUTPUT_SERVICE;
	info.protocols = "RTMP";
	obs_register_output(&info);

	struct obs_service_info service = {
		.id = SERVICE_ID,
		.get_name = service_name,
		.create = service_create,
		.destroy = service_destroy,
		.initialize = service_initialize,
		.can_try_to_connect = service_can_try_to_connect,
		.get_protocol = service_protocol,
	};
	obs_register_service(&service);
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

struct fixture {
	obs_output_t *output;
	obs_service_t *service;
};
static struct fixture fx;

static void reset_case(void)
{
	events[0] = '\0';
	start_result = true;
	can_connect_result = true;
	initialize_result = true;
}

static void connect_signals(obs_output_t *output)
{
	signal_handler_connect(obs_output_get_signal_handler(output), "starting", on_starting, NULL);
}

static int setup(void **state)
{
	if (!obs_up)
		return 0;
	reset_case();
	fx.service = NULL;
	fx.output = obs_output_create(OUTPUT_ID, "start", NULL, NULL);
	assert_non_null(fx.output);
	connect_signals(fx.output);
	*state = &fx;
	return 0;
}

/* A service output, with the test service set unless a case clears it. */
static int setup_service(void **state)
{
	if (!obs_up)
		return 0;
	reset_case();
	fx.output = obs_output_create(SERVICE_OUTPUT_ID, "service start", NULL, NULL);
	assert_non_null(fx.output);
	fx.service = obs_service_create(SERVICE_ID, "service", NULL, NULL);
	assert_non_null(fx.service);
	obs_output_set_service(fx.output, fx.service);
	assert_ptr_equal(fx.output->service, fx.service);
	connect_signals(fx.output);
	*state = &fx;
	return 0;
}

static size_t queued_delay_messages(obs_output_t *output)
{
	return output->delay_data.size / sizeof(struct delay_data);
}

static int teardown(void **state)
{
	struct fixture *f = *state;
	if (!f || !f->output)
		return 0;
	obs_output_t *output = f->output;
	/* Undo what a case set by hand, then end a start a case left in
	 * progress, or destroy waits. */
	os_atomic_set_bool(&output->delay_active, false);
	output->delay_sec = 0;
	deque_pop_front(&output->delay_data, NULL, output->delay_data.size);
	os_atomic_set_long(&output->delay_restart_refs, 0);
	if (os_atomic_load_bool(&output->starting) || os_atomic_load_bool(&output->active))
		obs_output_force_stop(output);
	obs_output_release(output);
	obs_service_release(f->service);
	f->output = NULL;
	f->service = NULL;
	*state = NULL;
	return 0;
}

static void null_output_diagnostic(void **state)
{
	(void)state;
	struct captured_log log = {0};
	capture = &log;
	bool started = obs_output_start(NULL);
	capture = NULL;
	assert_false(started);
	assert_int_equal(log.calls, 1);
	assert_int_equal(log.level, LOG_DEBUG);
	assert_string_equal(log.message, "obs_output_start: Null 'output' parameter");
}

/* An output without plugin data is refused before anything else: the stop
 * code and last error are kept, nothing starts. */
static void output_without_data_is_refused(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = ((struct fixture *)*state)->output;
	void *data = output->context.data;
	output->stop_code = OBS_OUTPUT_ERROR;
	obs_output_set_last_error(output, "old error");

	output->context.data = NULL;
	bool started = obs_output_start(output);
	output->context.data = data;

	assert_false(started);
	assert_string_equal(events, "");
	assert_int_equal(output->stop_code, OBS_OUTPUT_ERROR);
	assert_string_equal(obs_output_get_last_error(output), "old error");
	assert_false(os_atomic_load_bool(&output->starting));
}

/* The plain start: the old stop code and last error are cleared before the
 * plugin starts, then one "starting" signal; the output stays starting until
 * its data capture begins. */
static void start_runs_plugin_then_signals(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = ((struct fixture *)*state)->output;
	output->stop_code = OBS_OUTPUT_DISCONNECTED;
	obs_output_set_last_error(output, "old error");

	assert_true(obs_output_start(output));
	assert_string_equal(events, "start starting[0]");
	assert_int_equal(output->stop_code, OBS_OUTPUT_SUCCESS);
	assert_null(obs_output_get_last_error(output));
	assert_true(os_atomic_load_bool(&output->starting));
}

/* A plugin start that fails: no "starting" signal and the output is not left
 * starting, but the old stop code and last error are already cleared. */
static void failed_start_sends_no_signal(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = ((struct fixture *)*state)->output;
	start_result = false;
	output->stop_code = OBS_OUTPUT_DISCONNECTED;
	obs_output_set_last_error(output, "old error");

	assert_false(obs_output_start(output));
	assert_string_equal(events, "start");
	assert_int_equal(output->stop_code, OBS_OUTPUT_SUCCESS);
	assert_null(obs_output_get_last_error(output));
	assert_false(os_atomic_load_bool(&output->starting));
}

/* A start still in progress: a second start is refused with a warning, and
 * neither the plugin's start nor the signal runs again. */
static void second_start_is_refused(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = ((struct fixture *)*state)->output;
	assert_true(obs_output_start(output));
	events[0] = '\0';
	output->stop_code = OBS_OUTPUT_ERROR;

	struct captured_log log = {0};
	capture = &log;
	bool started = obs_output_start(output);
	capture = NULL;

	assert_false(started);
	assert_string_equal(events, "");
	assert_int_equal(log.calls, 1);
	assert_int_equal(log.level, LOG_WARNING);
	assert_string_equal(log.message, "Output 'start' is already starting");
	assert_int_equal(output->stop_code, OBS_OUTPUT_ERROR);
	assert_true(os_atomic_load_bool(&output->starting));
}

/* With a delay active, a start in progress does not refuse: a delayed output
 * handles its own restarts. Here the active delay queues a start message
 * stamped with the current time, takes a restart reference and signals
 * "starting"; the plugin's start does not run. */
static void active_delay_restarts_while_starting(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = ((struct fixture *)*state)->output;
	assert_true(obs_output_start(output));
	events[0] = '\0';
	os_atomic_set_bool(&output->delay_active, true);
	output->delay_sec = 10;

	uint64_t before = os_gettime_ns();
	assert_true(obs_output_start(output));
	uint64_t after = os_gettime_ns();

	assert_string_equal(events, "starting[0]");
	assert_int_equal(queued_delay_messages(output), 1);
	struct delay_data dd;
	deque_peek_front(&output->delay_data, &dd, sizeof(dd));
	assert_int_equal(dd.msg, DELAY_MSG_START);
	if (dd.ts < before || dd.ts > after) {
		fprintf(stderr, "delay start timestamp %llu outside [%llu, %llu]\n", (unsigned long long)dd.ts,
			(unsigned long long)before, (unsigned long long)after);
		fail();
	}
	assert_int_equal(os_atomic_load_long(&output->delay_restart_refs), 1);
}

/* With a delay active but no raw delay set, the start in progress is not
 * refused either: the actual start runs again. */
static void active_delay_without_raw_delay_starts_again(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = ((struct fixture *)*state)->output;
	assert_true(obs_output_start(output));
	events[0] = '\0';
	os_atomic_set_bool(&output->delay_active, true);

	assert_true(obs_output_start(output));
	assert_string_equal(events, "start starting[0]");
	assert_int_equal(queued_delay_messages(output), 0);
}

/* A raw delay set and no delay active yet: the delayed start runs instead of
 * the plugin's start. It begins the (encoder-less) data capture, which makes
 * the delay active and sends "starting", and queues a start message stamped
 * with the current time with one restart reference. The plugin's start does
 * not run and, unlike the actual start, the old stop code is kept. */
static void raw_delay_hands_off_to_delayed_start(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = ((struct fixture *)*state)->output;
	output->delay_sec = 10;
	output->stop_code = OBS_OUTPUT_DISCONNECTED;

	uint64_t before = os_gettime_ns();
	assert_true(obs_output_start(output));
	uint64_t after = os_gettime_ns();

	assert_string_equal(events, "starting[-5]");
	assert_int_equal(output->stop_code, OBS_OUTPUT_DISCONNECTED);
	assert_int_equal(queued_delay_messages(output), 1);
	struct delay_data dd;
	deque_peek_front(&output->delay_data, &dd, sizeof(dd));
	assert_int_equal(dd.msg, DELAY_MSG_START);
	if (dd.ts < before || dd.ts > after) {
		fprintf(stderr, "delay start timestamp %llu outside [%llu, %llu]\n", (unsigned long long)dd.ts,
			(unsigned long long)before, (unsigned long long)after);
		fail();
	}
	assert_int_equal(os_atomic_load_long(&output->delay_restart_refs), 1);
	assert_true(os_atomic_load_bool(&output->delay_active));
	assert_true(os_atomic_load_bool(&output->active));
	assert_false(os_atomic_load_bool(&output->starting));
}

/* A service output without a service is refused at the service gate, with
 * the service's NULL diagnostic, before the plugin starts. */
static void service_output_without_service_is_refused(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = obs_output_create(SERVICE_OUTPUT_ID, "no service", NULL, NULL);
	assert_non_null(output);
	struct fixture *f = *state;
	f->output = output;
	connect_signals(output);
	output->stop_code = OBS_OUTPUT_DISCONNECTED;

	struct captured_log log = {0};
	capture = &log;
	bool started = obs_output_start(output);
	capture = NULL;

	assert_false(started);
	assert_string_equal(events, "");
	assert_int_equal(log.calls, 1);
	assert_int_equal(log.level, LOG_DEBUG);
	assert_string_equal(log.message, "obs_service_can_connect: Null 'service' parameter");
	assert_int_equal(output->stop_code, OBS_OUTPUT_DISCONNECTED);
}

static int setup_no_service(void **state)
{
	if (!obs_up)
		return 0;
	reset_case();
	fx.output = NULL;
	fx.service = NULL;
	*state = &fx;
	return 0;
}

/* The service gate passes: the service may try to connect and initializes,
 * then the plugin starts and "starting" is sent. */
static void service_gate_then_start(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = ((struct fixture *)*state)->output;
	assert_true(obs_output_start(output));
	assert_string_equal(events, "can-connect initialize start starting[0]");
}

/* A service that cannot try to connect refuses the start; it is not
 * initialized and the plugin does not start. */
static void service_cannot_connect_refuses(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = ((struct fixture *)*state)->output;
	can_connect_result = false;
	output->stop_code = OBS_OUTPUT_DISCONNECTED;

	assert_false(obs_output_start(output));
	assert_string_equal(events, "can-connect");
	assert_int_equal(output->stop_code, OBS_OUTPUT_DISCONNECTED);
	assert_false(os_atomic_load_bool(&output->starting));
}

/* A service that fails to initialize refuses the start. */
static void service_initialize_failure_refuses(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = ((struct fixture *)*state)->output;
	initialize_result = false;

	assert_false(obs_output_start(output));
	assert_string_equal(events, "can-connect initialize");
	assert_false(os_atomic_load_bool(&output->starting));
}

/* The service gate comes before the delayed start: a refusing service with a
 * raw delay set queues nothing. */
static void service_gate_before_delayed_start(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = ((struct fixture *)*state)->output;
	can_connect_result = false;
	os_atomic_set_bool(&output->delay_active, true);
	output->delay_sec = 10;

	assert_false(obs_output_start(output));
	assert_string_equal(events, "can-connect");
	assert_int_equal(queued_delay_messages(output), 0);
	assert_int_equal(os_atomic_load_long(&output->delay_restart_refs), 0);
}

/* The in-progress refusal comes before the service gate: the service is not
 * asked again. */
static void starting_refusal_before_service_gate(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = ((struct fixture *)*state)->output;
	assert_true(obs_output_start(output));
	events[0] = '\0';

	struct captured_log log = {0};
	capture = &log;
	bool started = obs_output_start(output);
	capture = NULL;

	assert_false(started);
	assert_string_equal(events, "");
	assert_string_equal(log.message, "Output 'service start' is already starting");
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(null_output_diagnostic),
		cmocka_unit_test_setup_teardown(output_without_data_is_refused, setup, teardown),
		cmocka_unit_test_setup_teardown(start_runs_plugin_then_signals, setup, teardown),
		cmocka_unit_test_setup_teardown(failed_start_sends_no_signal, setup, teardown),
		cmocka_unit_test_setup_teardown(second_start_is_refused, setup, teardown),
		cmocka_unit_test_setup_teardown(active_delay_restarts_while_starting, setup, teardown),
		cmocka_unit_test_setup_teardown(active_delay_without_raw_delay_starts_again, setup, teardown),
		cmocka_unit_test_setup_teardown(raw_delay_hands_off_to_delayed_start, setup, teardown),
		cmocka_unit_test_setup_teardown(service_output_without_service_is_refused, setup_no_service, teardown),
		cmocka_unit_test_setup_teardown(service_gate_then_start, setup_service, teardown),
		cmocka_unit_test_setup_teardown(service_cannot_connect_refuses, setup_service, teardown),
		cmocka_unit_test_setup_teardown(service_initialize_failure_refuses, setup_service, teardown),
		cmocka_unit_test_setup_teardown(service_gate_before_delayed_start, setup_service, teardown),
		cmocka_unit_test_setup_teardown(starting_refusal_before_service_gate, setup_service, teardown),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
