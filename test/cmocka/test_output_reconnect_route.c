/* The reconnect route of obs_output_signal_stop() through real libobs: an
 * output registered here, started with obs_output_start(), reports a stop
 * the way a plugin does. test_output_reconnect_steps compiles
 * obs-output-reconnect.c.h into itself, so it never runs the policy that
 * libobs (or libobs-with-rust) ships, nor the C that keeps the callback, the
 * reconnect thread and the stop event around it; this test does.
 *
 * It pins:
 * - a disconnect with reconnecting on asks the reconnect callback, and a
 *   refusal stops the output with the disconnect's code;
 * - with a retry count of 0 the callback is not asked and a disconnect
 *   stops the output;
 * - with reconnecting on, a code other than a disconnect (an error, or a
 *   clean stop) still asks the callback and stops the output;
 * - an agreed disconnect starts reconnecting (the "reconnect" signal with
 *   the first wait, no "stop"), and a stop while the reconnect thread waits
 *   ends it before any attempt: the thread is joined, reconnecting is
 *   cleared and the output's own stop runs;
 * - a reconnect waits for the end of the last capture (upstream
 *   obs-studio#14326). The end of a capture runs on a thread that stops the
 *   encoders and deactivates the service, and the output counts as active
 *   until it returns, so obs_output_can_begin_data_capture() refuses a start
 *   before then. With an encoder slow to stop (an SRT listener whose
 *   encoding lags) the reconnect, Retry Delay later, came first: the
 *   output's start was refused, nothing retried, and the output stayed
 *   "reconnecting" for good. Here the service's deactivate holds the end of
 *   the capture past a retry delay of 0 s; the restart must still begin.
 *
 * Only counts the settings dialog offers are used (a negative one is an
 * intentional difference of the port, in its parity test). Outside the
 * slow-stop case every signal here runs on the caller's thread. The one
 * wait is for the reconnect thread to mark itself active
 * (reconnect_thread_active, read through obs-internal.h): a stop joins the
 * thread only once it has, so stopping earlier would leave it running
 * against the output.
 *
 * obs_startup() needs a display on Linux, so there the cases skip without
 * one (run under xvfb-run). No video, audio, graphics or network is
 * needed. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <string.h>

#include <obs.h>
#include <obs-internal.h>
#include <util/platform.h>

#define OUTPUT_ID "test_output_reconnect_route_output"
#define SLOW_OUTPUT_ID "test_output_reconnect_route_slow_output"
#define PARK_OUTPUT_ID "test_output_reconnect_route_park_output"
#define SERVICE_ID "test_output_reconnect_route_service"
#define SERVICE_PROTOCOL "TESTRECONNECT"
#define LONG_DELAY_SEC 60
#define WAIT_MS 10000

/* What the output and its signals saw. Every one of them runs on the test's
 * own thread (obs_output_signal_stop() and obs_output_stop() call them
 * inline, and a stop joins the reconnect thread first). */
static struct {
	long start_calls;
	long stop_calls;
	long stop_signals;
	long long stop_code;
	long reconnect_signals;
	long long reconnect_timeout_sec;
	long cb_calls;
	int cb_code;
	bool cb_answer;
} rec;

static bool obs_up;
static obs_output_t *output;

static const char *output_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "output reconnect route test";
}

static void *output_create(obs_data_t *settings, obs_output_t *out)
{
	UNUSED_PARAMETER(settings);
	return out;
}

static void output_destroy(void *data)
{
	UNUSED_PARAMETER(data);
}

/* Connects nothing: the test reports the outcome with
 * obs_output_signal_stop(), as a plugin's connect thread does. */
static bool output_start(void *data)
{
	UNUSED_PARAMETER(data);
	rec.start_calls++;
	return true;
}

/* Ends the capture as a clean stop, as a plugin's stop does. */
static void output_stop(void *data, uint64_t ts)
{
	UNUSED_PARAMETER(ts);
	rec.stop_calls++;
	obs_output_signal_stop(data, OBS_OUTPUT_SUCCESS);
}

static void output_raw_audio(void *data, struct audio_data *frames)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(frames);
}

static void on_stop(void *param, calldata_t *cd)
{
	UNUSED_PARAMETER(param);
	rec.stop_signals++;
	rec.stop_code = calldata_int(cd, "code");
}

static void on_reconnect(void *param, calldata_t *cd)
{
	UNUSED_PARAMETER(param);
	rec.reconnect_signals++;
	rec.reconnect_timeout_sec = calldata_int(cd, "timeout_sec");
}

static bool reconnect_cb(void *param, obs_output_t *out, int code)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(out);
	rec.cb_calls++;
	rec.cb_code = code;
	return rec.cb_answer;
}

/* The output of the slow-stop case: a stream whose start, as
 * ffmpeg_mpegts_start() does, begins only when
 * obs_output_can_begin_data_capture() agrees. */
static struct {
	os_event_t *deactivating;
	os_event_t *release;
	volatile long starts;
	volatile long refused;
	volatile long begun;
} slow;

static void *slow_output_create(obs_data_t *settings, obs_output_t *out)
{
	UNUSED_PARAMETER(settings);
	return out;
}

static bool slow_output_start(void *data)
{
	obs_output_t *out = data;
	os_atomic_inc_long(&slow.starts);
	if (!obs_output_can_begin_data_capture(out, 0)) {
		os_atomic_inc_long(&slow.refused);
		return false;
	}
	if (!obs_output_begin_data_capture(out, 0))
		return false;
	os_atomic_inc_long(&slow.begun);
	return true;
}

static void slow_output_stop(void *data, uint64_t ts)
{
	UNUSED_PARAMETER(ts);
	obs_output_end_data_capture(data);
}

/* The output of the release-after-reconnect case: its first start begins
 * the capture; the start the reconnect thread runs begins it too (which
 * ends the reconnecting state), then stays in the plugin until the
 * output's stop and a while longer, as a connect that returns late does. */
static struct {
	os_event_t *parked;
	os_event_t *stopped;
	volatile long starts;
	volatile bool start_returned;
} park;

static bool park_output_start(void *data)
{
	obs_output_t *out = data;
	if (os_atomic_inc_long(&park.starts) == 1)
		return obs_output_begin_data_capture(out, 0);

	if (!obs_output_begin_data_capture(out, 0))
		return false;
	os_event_signal(park.parked);
	os_event_timedwait(park.stopped, WAIT_MS);
	os_sleep_ms(200);
	os_atomic_set_bool(&park.start_returned, true);
	return true;
}

static void park_output_stop(void *data, uint64_t ts)
{
	UNUSED_PARAMETER(ts);
	os_event_signal(park.stopped);
	obs_output_end_data_capture(data);
}

static const char *service_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "output reconnect route test service";
}

static void *service_create(obs_data_t *settings, obs_service_t *service)
{
	UNUSED_PARAMETER(settings);
	return service;
}

static void service_destroy(void *data)
{
	UNUSED_PARAMETER(data);
}

static const char *service_protocol(void *data)
{
	UNUSED_PARAMETER(data);
	return SERVICE_PROTOCOL;
}

/* Runs on the end-capture thread: holds the end of the capture until the
 * case lets it go, as an encoder slow to stop does. */
static void service_deactivate(void *data)
{
	UNUSED_PARAMETER(data);
	os_event_signal(slow.deactivating);
	os_event_timedwait(slow.release, WAIT_MS);
}

/* Keep warnings and errors only. */
static void log_handler(int lvl, const char *msg, va_list args, void *p)
{
	UNUSED_PARAMETER(p);
	if (lvl > LOG_WARNING)
		return;
	vfprintf(stderr, msg, args);
	fprintf(stderr, "\n");
}

static int group_setup(void **state)
{
	UNUSED_PARAMETER(state);
	base_set_log_handler(log_handler, NULL);
	if (!obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "obs_startup failed (no display?): cases skip\n");
		return 0;
	}

	struct obs_output_info info = {
		.id = OUTPUT_ID,
		.flags = OBS_OUTPUT_AUDIO,
		.get_name = output_name,
		.create = output_create,
		.destroy = output_destroy,
		.start = output_start,
		.stop = output_stop,
		.raw_audio = output_raw_audio,
	};
	obs_register_output(&info);

	struct obs_output_info slow_info = {
		.id = SLOW_OUTPUT_ID,
		.flags = OBS_OUTPUT_SERVICE,
		.protocols = SERVICE_PROTOCOL,
		.get_name = output_name,
		.create = slow_output_create,
		.destroy = output_destroy,
		.start = slow_output_start,
		.stop = slow_output_stop,
	};
	obs_register_output(&slow_info);

	struct obs_output_info park_info = {
		.id = PARK_OUTPUT_ID,
		.flags = OBS_OUTPUT_SERVICE,
		.protocols = SERVICE_PROTOCOL,
		.get_name = output_name,
		.create = slow_output_create,
		.destroy = output_destroy,
		.start = park_output_start,
		.stop = park_output_stop,
	};
	obs_register_output(&park_info);

	struct obs_service_info service_info = {
		.id = SERVICE_ID,
		.get_name = service_name,
		.create = service_create,
		.destroy = service_destroy,
		.deactivate = service_deactivate,
		.get_protocol = service_protocol,
	};
	obs_register_service(&service_info);
	obs_up = true;
	return 0;
}

static int group_teardown(void **state)
{
	UNUSED_PARAMETER(state);
	if (obs_up)
		obs_shutdown();
	return 0;
}

static int setup(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up)
		return 0;

	memset(&rec, 0, sizeof(rec));
	rec.stop_code = -1000;
	rec.cb_code = -1000;
	output = obs_output_create(OUTPUT_ID, "reconnect route test output", NULL, NULL);
	assert_non_null(output);

	signal_handler_t *sh = obs_output_get_signal_handler(output);
	signal_handler_connect(sh, "stop", on_stop, NULL);
	signal_handler_connect(sh, "reconnect", on_reconnect, NULL);
	return 0;
}

static int teardown(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up)
		return 0;
	if (obs_output_active(output))
		obs_output_force_stop(output);
	obs_output_release(output);
	output = NULL;
	return 0;
}

/* Starts the output with retry_count retries LONG_DELAY_SEC apart, with
 * the reconnect callback answering answer when with_cb. */
static void start(int retry_count, bool with_cb, bool answer)
{
	obs_output_set_reconnect_settings(output, retry_count, LONG_DELAY_SEC);
	if (with_cb)
		obs_output_set_reconnect_callback(output, reconnect_cb, NULL);
	rec.cb_answer = answer;
	assert_true(obs_output_start(output));
	assert_int_equal(rec.start_calls, 1);
}

/* Waits until the reconnect thread runs, so that a stop joins it. */
static void wait_reconnect_thread(void)
{
	for (int ms = 0; ms < WAIT_MS; ms++) {
		if (output->reconnect_thread_active)
			return;
		os_sleep_ms(1);
	}
	fprintf(stderr, "the reconnect thread did not start in %d ms\n", WAIT_MS);
	fail();
}

static void assert_stopped_with(int code)
{
	assert_false(obs_output_reconnecting(output));
	assert_int_equal(rec.reconnect_signals, 0);
	assert_int_equal(rec.stop_signals, 1);
	assert_int_equal(rec.stop_code, code);
	assert_int_equal(rec.start_calls, 1);
}

static void callback_refusing_a_disconnect_stops(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up)
		skip();
	start(20, true, false);

	obs_output_signal_stop(output, OBS_OUTPUT_DISCONNECTED);

	assert_int_equal(rec.cb_calls, 1);
	assert_int_equal(rec.cb_code, OBS_OUTPUT_DISCONNECTED);
	assert_stopped_with(OBS_OUTPUT_DISCONNECTED);
}

static void no_callback_with_reconnecting_off(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up)
		skip();
	start(0, true, true);

	obs_output_signal_stop(output, OBS_OUTPUT_DISCONNECTED);

	assert_int_equal(rec.cb_calls, 0);
	assert_stopped_with(OBS_OUTPUT_DISCONNECTED);
}

static void an_error_asks_the_callback_and_stops(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up)
		skip();
	start(20, true, true);

	obs_output_signal_stop(output, OBS_OUTPUT_CONNECT_FAILED);

	assert_int_equal(rec.cb_calls, 1);
	assert_int_equal(rec.cb_code, OBS_OUTPUT_CONNECT_FAILED);
	assert_stopped_with(OBS_OUTPUT_CONNECT_FAILED);
}

static void a_clean_stop_asks_the_callback_and_stops(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up)
		skip();
	start(20, true, true);

	obs_output_signal_stop(output, OBS_OUTPUT_SUCCESS);

	/* Characterized, not endorsed: asked even for a clean stop. */
	assert_int_equal(rec.cb_calls, 1);
	assert_int_equal(rec.cb_code, OBS_OUTPUT_SUCCESS);
	assert_stopped_with(OBS_OUTPUT_SUCCESS);
}

static void a_stop_while_reconnecting_ends_it(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up)
		skip();
	start(20, true, true);

	obs_output_signal_stop(output, OBS_OUTPUT_DISCONNECTED);

	assert_int_equal(rec.cb_calls, 1);
	assert_true(obs_output_reconnecting(output));
	assert_true(obs_output_active(output));
	assert_int_equal(rec.reconnect_signals, 1);
	assert_int_equal(rec.reconnect_timeout_sec, LONG_DELAY_SEC);
	assert_int_equal(rec.stop_signals, 0);

	/* The reconnect thread waits its 60 s: once it runs, the stop wakes
	 * and joins it, then the output's stop ends the capture as a clean
	 * stop. */
	wait_reconnect_thread();
	obs_output_stop(output);
	assert_false(output->reconnect_thread_active);

	assert_false(obs_output_reconnecting(output));
	assert_false(obs_output_active(output));
	assert_int_equal(rec.start_calls, 1);
	assert_int_equal(rec.stop_calls, 1);
	assert_int_equal(rec.stop_signals, 1);
	assert_int_equal(rec.stop_code, OBS_OUTPUT_SUCCESS);
	assert_int_equal(rec.reconnect_signals, 1);
	/* The output's clean stop asks the callback again, with its code. */
	assert_int_equal(rec.cb_calls, 2);
	assert_int_equal(rec.cb_code, OBS_OUTPUT_SUCCESS);
}

static void a_reconnect_waits_for_the_capture_to_end(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up)
		skip();

	memset(&slow, 0, sizeof(slow));
	assert_int_equal(os_event_init(&slow.deactivating, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&slow.release, OS_EVENT_TYPE_MANUAL), 0);
	obs_service_t *service = obs_service_create(SERVICE_ID, "reconnect route test service", NULL, NULL);
	assert_non_null(service);
	obs_output_t *out = obs_output_create(SLOW_OUTPUT_ID, "reconnect route slow output", NULL, NULL);
	assert_non_null(out);
	obs_output_set_service(out, service);
	/* Reconnect at once: the end of the capture is still held. */
	obs_output_set_reconnect_settings(out, 20, 0);

	assert_true(obs_output_start(out));
	assert_int_equal(slow.begun, 1);

	/* The connection breaks: the capture ends on its thread, which waits
	 * in the service's deactivate, and the reconnect thread starts. */
	obs_output_signal_stop(out, OBS_OUTPUT_DISCONNECTED);
	assert_int_equal(os_event_timedwait(slow.deactivating, WAIT_MS), 0);
	assert_true(obs_output_reconnecting(out));

	/* Time for a reconnect that does not wait to try, and be refused. */
	os_sleep_ms(200);
	os_event_signal(slow.release);

	for (int ms = 0;
	     ms < WAIT_MS && os_atomic_load_long(&slow.begun) < 2 && os_atomic_load_long(&slow.refused) == 0; ms++)
		os_sleep_ms(1);
	/* The thread of a refused restart still returns: let it. */
	for (int ms = 0; ms < WAIT_MS && os_atomic_load_bool(&out->reconnect_thread_active); ms++)
		os_sleep_ms(1);

	long starts = os_atomic_load_long(&slow.starts);
	long refused = os_atomic_load_long(&slow.refused);
	long begun = os_atomic_load_long(&slow.begun);
	bool still_reconnecting = obs_output_reconnecting(out);
	bool active = obs_output_active(out);
	fprintf(stderr, "starts %ld, refused %ld, begun %ld, reconnecting %d\n", starts, refused, begun,
		still_reconnecting);

	/* Stopped and freed before the checks, so a failure leaves nothing
	 * running into the next case. */
	obs_output_force_stop(out);
	obs_output_release(out);
	obs_service_release(service);
	os_event_destroy(slow.deactivating);
	os_event_destroy(slow.release);

	assert_int_equal(refused, 0);
	assert_int_equal(starts, 2);
	assert_int_equal(begun, 2);
	assert_false(still_reconnecting);
	assert_true(active);
}

/* A reconnect that succeeded is over for a stop: the start's capture
 * ended the reconnecting state, so the stop no longer joins the reconnect
 * thread, which then detaches itself. That thread still runs the rest of
 * the start (the plugin's start, the frame counts) and its own tail, which
 * reads and clears fields of the output. A release in between freed the
 * output under it (TSan: obs_output_destroy against
 * obs_output_reconnect_thread_is_current; at shutdown, the core's frame
 * counts against the same thread, #7015). The release must wait for the
 * thread. */
static void a_release_after_a_reconnect_waits_for_its_thread(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up)
		skip();

	memset(&slow, 0, sizeof(slow));
	memset(&park, 0, sizeof(park));
	assert_int_equal(os_event_init(&slow.deactivating, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&slow.release, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&park.parked, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&park.stopped, OS_EVENT_TYPE_MANUAL), 0);
	/* The service's deactivate does not hold the end of the capture. */
	os_event_signal(slow.release);
	obs_service_t *service = obs_service_create(SERVICE_ID, "reconnect route test service", NULL, NULL);
	assert_non_null(service);
	obs_output_t *out = obs_output_create(PARK_OUTPUT_ID, "reconnect route park output", NULL, NULL);
	assert_non_null(out);
	obs_output_set_service(out, service);
	obs_output_set_reconnect_settings(out, 20, 0);

	assert_true(obs_output_start(out));
	obs_output_signal_stop(out, OBS_OUTPUT_DISCONNECTED);

	/* The reconnect thread's start has begun the capture: reconnecting is
	 * over, the thread is still in the plugin. */
	int parked = os_event_timedwait(park.parked, WAIT_MS);
	bool reconnecting = obs_output_reconnecting(out);

	obs_output_release(out);
	bool returned = os_atomic_load_bool(&park.start_returned);
	if (!returned) {
		/* Let the thread finish against the freed output before the
		 * next case, so its report stays with this one. */
		fprintf(stderr,
			"obs_output_release() returned with the reconnect thread still in the output's start\n");
		os_sleep_ms(500);
	}
	obs_service_release(service);
	os_event_destroy(slow.deactivating);
	os_event_destroy(slow.release);
	os_event_destroy(park.parked);
	os_event_destroy(park.stopped);

	assert_int_equal(parked, 0);
	assert_false(reconnecting);
	assert_int_equal(os_atomic_load_long(&park.starts), 2);
	assert_true(returned);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(callback_refusing_a_disconnect_stops, setup, teardown),
		cmocka_unit_test_setup_teardown(no_callback_with_reconnecting_off, setup, teardown),
		cmocka_unit_test_setup_teardown(an_error_asks_the_callback_and_stops, setup, teardown),
		cmocka_unit_test_setup_teardown(a_clean_stop_asks_the_callback_and_stops, setup, teardown),
		cmocka_unit_test_setup_teardown(a_stop_while_reconnecting_ends_it, setup, teardown),
		cmocka_unit_test_setup_teardown(a_reconnect_waits_for_the_capture_to_end, setup, teardown),
		cmocka_unit_test_setup_teardown(a_release_after_a_reconnect_waits_for_its_thread, setup, teardown),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
