/* #8092: a public start must not hold the video reset lock through the wait
 * for a stop in progress. This pauses the old stop in the "deactivate"
 * callback, starts that output again on another thread, and lets the
 * callback start a second output once the restart reaches its service
 * hook. The delayed case configures a delay, clears its active state with a
 * forced stop, and restarts through the delayed branch. With the wait under
 * the reset lock the callback waits for the lock, the old stop waits for the
 * callback, and the restart waits for the signal the stop can no longer send.
 * Timeouts fail the process without hanging the test. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <cmocka.h>

#include <obs.h>
#include <util/threading.h>

#define FIRST_OUTPUT_ID "start_in_deactivate_first"
#define SECOND_OUTPUT_ID "start_in_deactivate_second"
#define SERVICE_ID "start_in_deactivate_service"
#define WAIT_MS 10000

struct fixture {
	obs_output_t *first;
	obs_output_t *second;
	obs_service_t *service;
	os_event_t *parked;
	os_event_t *release;
	os_event_t *service_entered;
	os_event_t *second_done;
	os_event_t *restart_done;
	/* Set before the restart starts; the initial start does not arm it. */
	volatile bool arm_hook;
	volatile bool callback_ran;
	volatile bool second_started;
	volatile bool first_restarted;
};

static struct fixture fixture;
static struct fixture *active_fixture;

static const char *output_name(void *type_data)
{
	(void)type_data;
	return "start in deactivate output";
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
	return obs_output_can_begin_data_capture(data, 0) && obs_output_begin_data_capture(data, 0);
}

static void output_stop(void *data, uint64_t timestamp)
{
	(void)timestamp;
	obs_output_end_data_capture(data);
}

static void output_packet(void *data, struct encoder_packet *packet)
{
	(void)data;
	(void)packet;
}

static const char *service_name(void *type_data)
{
	(void)type_data;
	return "start in deactivate service";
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

static bool service_can_try_to_connect(void *data)
{
	(void)data;
	return true;
}

static const char *service_protocol(void *data)
{
	(void)data;
	return "RTMP";
}

static bool service_initialize(void *data, obs_output_t *output)
{
	(void)data;
	(void)output;
	struct fixture *fx = active_fixture;
	if (fx && os_atomic_load_bool(&fx->arm_hook))
		os_event_signal(fx->service_entered);
	return true;
}

static void quiet_log(int level, const char *message, va_list args, void *data)
{
	(void)level;
	(void)message;
	(void)args;
	(void)data;
}

static void wait_or_fail(os_event_t *event, const char *what)
{
	if (os_event_timedwait(event, WAIT_MS) != 0) {
		fprintf(stderr, "test_output_start_in_deactivate: timed out waiting for %s\n", what);
		fflush(stderr);
		_Exit(EXIT_FAILURE);
	}
}

static void on_deactivate(void *data, calldata_t *params)
{
	(void)params;
	struct fixture *fx = data;
	if (os_atomic_exchange_bool(&fx->callback_ran, true))
		return;

	os_event_signal(fx->parked);
	wait_or_fail(fx->release, "the deactivate callback's release");

	bool started = obs_output_start(fx->second);
	os_atomic_set_bool(&fx->second_started, started);
	os_event_signal(fx->second_done);
}

static void *restart_output(void *data)
{
	struct fixture *fx = data;
	bool started = obs_output_start(fx->first);
	os_atomic_set_bool(&fx->first_restarted, started);
	os_event_signal(fx->restart_done);
	return NULL;
}

static int core_setup(void **state)
{
	(void)state;
	base_set_log_handler(quiet_log, NULL);
	if (!obs_startup("en-US", NULL, NULL))
		return -1;

	const struct obs_output_info first = {
		.id = FIRST_OUTPUT_ID,
		.flags = OBS_OUTPUT_ENCODED | OBS_OUTPUT_SERVICE,
		.protocols = "RTMP",
		.get_name = output_name,
		.create = output_create,
		.destroy = output_destroy,
		.start = output_start,
		.stop = output_stop,
		.encoded_packet = output_packet,
	};
	const struct obs_output_info second = {
		.id = SECOND_OUTPUT_ID,
		.flags = OBS_OUTPUT_ENCODED,
		.get_name = output_name,
		.create = output_create,
		.destroy = output_destroy,
		.start = output_start,
		.stop = output_stop,
		.encoded_packet = output_packet,
	};
	obs_register_output(&first);
	obs_register_output(&second);

	const struct obs_service_info service = {
		.id = SERVICE_ID,
		.get_name = service_name,
		.create = service_create,
		.destroy = service_destroy,
		.initialize = service_initialize,
		.can_try_to_connect = service_can_try_to_connect,
		.get_protocol = service_protocol,
	};
	obs_register_service(&service);
	return 0;
}

static int core_teardown(void **state)
{
	(void)state;
	active_fixture = NULL;
	if (obs_initialized())
		obs_shutdown();
	return 0;
}

static int teardown(void **state);

static int setup(void **state)
{
	(void)state;
	memset(&fixture, 0, sizeof(fixture));
	active_fixture = &fixture;
	if (os_event_init(&fixture.parked, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&fixture.release, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&fixture.service_entered, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&fixture.second_done, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&fixture.restart_done, OS_EVENT_TYPE_MANUAL) != 0) {
		teardown(state);
		return -1;
	}
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	struct fixture *fx = &fixture;
	if (fx->release)
		os_event_signal(fx->release);
	if (fx->first) {
		if (obs_output_active(fx->first))
			obs_output_stop(fx->first);
		obs_output_release(fx->first);
	}
	if (fx->second) {
		if (obs_output_active(fx->second))
			obs_output_stop(fx->second);
		obs_output_release(fx->second);
	}
	if (fx->service)
		obs_service_release(fx->service);
	active_fixture = NULL;
	if (fx->parked)
		os_event_destroy(fx->parked);
	if (fx->release)
		os_event_destroy(fx->release);
	if (fx->service_entered)
		os_event_destroy(fx->service_entered);
	if (fx->second_done)
		os_event_destroy(fx->second_done);
	if (fx->restart_done)
		os_event_destroy(fx->restart_done);
	return 0;
}

static void restart_waits_outside_the_reset_lock(void **state)
{
	(void)state;
	struct fixture *fx = &fixture;
	fx->first = obs_output_create(FIRST_OUTPUT_ID, "first", NULL, NULL);
	assert_non_null(fx->first);
	fx->service = obs_service_create(SERVICE_ID, "service", NULL, NULL);
	assert_non_null(fx->service);
	obs_output_set_service(fx->first, fx->service);
	fx->second = obs_output_create(SECOND_OUTPUT_ID, "second", NULL, NULL);
	assert_non_null(fx->second);
	signal_handler_connect(obs_output_get_signal_handler(fx->first), "deactivate", on_deactivate, fx);

	assert_true(obs_output_start(fx->first));
	assert_true(obs_output_active(fx->first));
	obs_output_stop(fx->first);
	wait_or_fail(fx->parked, "the old stop's deactivate callback");

	os_atomic_set_bool(&fx->arm_hook, true);
	pthread_t restart;
	assert_int_equal(pthread_create(&restart, NULL, restart_output, fx), 0);
	wait_or_fail(fx->service_entered, "the restart's service initialize");

	/* The restart is now past the public gates with the old callback
	 * parked. Let the callback run its start while the restart goes on
	 * to wait for the stop it belongs to. */
	os_event_signal(fx->release);
	wait_or_fail(fx->second_done, "the callback's start of the second output");
	wait_or_fail(fx->restart_done, "the restart of the first output");
	assert_int_equal(pthread_join(restart, NULL), 0);

	assert_true(os_atomic_load_bool(&fx->second_started));
	assert_true(obs_output_active(fx->second));
	assert_true(os_atomic_load_bool(&fx->first_restarted));
	assert_true(obs_output_active(fx->first));
}

static void delayed_restart_waits_outside_the_reset_lock(void **state)
{
	(void)state;
	struct fixture *fx = &fixture;
	fx->first = obs_output_create(FIRST_OUTPUT_ID, "first", NULL, NULL);
	assert_non_null(fx->first);
	fx->service = obs_service_create(SERVICE_ID, "service", NULL, NULL);
	assert_non_null(fx->service);
	obs_output_set_service(fx->first, fx->service);
	obs_output_set_delay(fx->first, 1, 0);
	fx->second = obs_output_create(SECOND_OUTPUT_ID, "second", NULL, NULL);
	assert_non_null(fx->second);
	signal_handler_connect(obs_output_get_signal_handler(fx->first), "deactivate", on_deactivate, fx);

	assert_true(obs_output_start(fx->first));
	assert_true(obs_output_active(fx->first));

	/* The forced stop clears the delay's active state, so the restart takes
	 * the delayed branch with no delay active and joins this end thread. */
	obs_output_force_stop(fx->first);
	wait_or_fail(fx->parked, "the old delayed stop's deactivate callback");

	os_atomic_set_bool(&fx->arm_hook, true);
	pthread_t restart;
	assert_int_equal(pthread_create(&restart, NULL, restart_output, fx), 0);
	wait_or_fail(fx->service_entered, "the delayed restart's service initialize");

	os_event_signal(fx->release);
	wait_or_fail(fx->second_done, "the callback's start of the second output");
	wait_or_fail(fx->restart_done, "the delayed restart of the first output");
	assert_int_equal(pthread_join(restart, NULL), 0);

	assert_true(os_atomic_load_bool(&fx->second_started));
	assert_true(obs_output_active(fx->second));
	assert_true(os_atomic_load_bool(&fx->first_restarted));
	assert_true(obs_output_active(fx->first));
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(restart_waits_outside_the_reset_lock, setup, teardown),
		cmocka_unit_test_setup_teardown(delayed_restart_waits_outside_the_reset_lock, setup, teardown),
	};
	return cmocka_run_group_tests(tests, core_setup, core_teardown);
}
