/* libobs: a reconnect thread that a stop ended must be released (#7653).
 *
 * output_reconnect() starts a thread for each reconnect attempt. The thread
 * detached itself unless it saw a stop: then the stop was to join it. The
 * stop signals the stop event and then looks at reconnect_thread_active, so
 * a thread that woke up and cleared the flag before that look was neither
 * joined nor detached, and its stack stayed until the process ended (TSan:
 * thread leak in obs_output_reconnect_attempt_create_thread). A thread whose
 * start failed at once had the same end: the next attempt's thread was
 * already the one a stop joins, and nothing joined the older one.
 *
 * It pins, for each reconnect thread, that it is joined or detached exactly
 * once, and that the stop returns:
 * - a thread that ended on the stop event before the stop looked at it. The
 *   case takes the stop's first step itself (it signals the event) and calls
 *   the stop when the thread is done;
 * - an older thread that is still in the output's start when the stop comes;
 * - an older thread that stops the output itself, from a "reconnect" signal
 *   handler: the stop must not wait for the thread it runs on;
 * - a "reconnect" handler that stops the output while an older thread is
 *   about to send that signal too. Handlers run under the signal's lock, so
 *   a stop that waited for the older thread would never return;
 * - a flag that a thread left set and is gone.
 *
 * libobs is a shared library here, so --wrap cannot reach its calls: this
 * executable defines pthread_join and pthread_detach itself, which the
 * dynamic linker binds libobs to, records them and forwards to the next
 * definition. The first case checks that libobs reaches them, on a thread
 * that libobs joins in any version: without that, every count stays 0 and the
 * other cases would fail whatever libobs does. obs_startup() needs a display on Linux, so the cases skip
 * without one (run under xvfb-run). No video, audio or graphics is needed. */

#define _GNU_SOURCE
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <dlfcn.h>
#include <errno.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>

#include <obs.h>
#include <obs-internal.h>
#include <util/platform.h>
#include <util/task.h>

#define OUTPUT_ID "test_output_reconnect_thread_end_output"
#define LONG_DELAY_MSEC 60000
#define LONG_DELAY_SEC 60
#define WAIT_MS 10000

/* ------------------------------------------------------------------------- */
/* pthread interposition */

#define MAX_RELEASES 256
static pthread_mutex_t releases_mutex = PTHREAD_MUTEX_INITIALIZER;
static pthread_t releases[MAX_RELEASES];
static size_t num_releases;

static void record_release(pthread_t thread)
{
	pthread_mutex_lock(&releases_mutex);
	if (num_releases < MAX_RELEASES)
		releases[num_releases++] = thread;
	pthread_mutex_unlock(&releases_mutex);
}

__attribute__((visibility("default"))) int pthread_join(pthread_t thread, void **result)
{
	static int (*real)(pthread_t, void **);
	if (!real)
		real = (int (*)(pthread_t, void **))dlsym(RTLD_NEXT, "pthread_join");
	int err = real(thread, result);
	if (err == 0)
		record_release(thread);
	return err;
}

__attribute__((visibility("default"))) int pthread_detach(pthread_t thread)
{
	static int (*real)(pthread_t);
	if (!real)
		real = (int (*)(pthread_t))dlsym(RTLD_NEXT, "pthread_detach");
	int err = real(thread);
	if (err == 0)
		record_release(thread);
	return err;
}

/* How often a thread was joined or detached since the case began. A thread
 * id is used again once its thread is gone; the cases ask for threads that
 * run at the same time, and start no other thread before they ask. */
static int times_released(pthread_t thread)
{
	int times = 0;
	pthread_mutex_lock(&releases_mutex);
	for (size_t i = 0; i < num_releases; i++) {
		if (pthread_equal(releases[i], thread))
			times++;
	}
	pthread_mutex_unlock(&releases_mutex);
	return times;
}

/* ------------------------------------------------------------------------- */
/* an output whose first attempt to reconnect fails before its start returns */

static struct {
	/* the start of the first attempt starts the second one */
	bool fail_fast;
	/* the "reconnect" signal of the first or the second attempt stops the
	 * output */
	bool stop_in_first_handler;
	bool stop_in_second_handler;
	pthread_t older_thread;
	os_event_t *in_start;
	volatile long starts;
	volatile bool handler_returned;
} rec;

/* This is the reconnect thread of the first attempt. */
static __thread bool on_older_thread;

static bool obs_up;
static obs_output_t *output;

static const char *output_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "output reconnect thread end test";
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

/* The first start connects. The second one, on the reconnect thread, loses
 * its connection before it returns, as an output with its own connect thread
 * can: libobs starts the next reconnect thread from here. It then stays in
 * the plugin until a stop comes and a while longer. */
static bool output_start(void *data)
{
	obs_output_t *out = data;
	if (os_atomic_inc_long(&rec.starts) == 1)
		return true;
	if (!rec.fail_fast)
		return false;

	rec.older_thread = pthread_self();
	on_older_thread = true;
	/* the next attempt waits until the stop */
	out->reconnect_retry_cur_msec = LONG_DELAY_MSEC;
	obs_output_signal_stop(out, OBS_OUTPUT_DISCONNECTED);
	os_event_signal(rec.in_start);
	/* Polled, not waited on: the newer thread waits on this event, and a
	 * signal wakes one thread only. */
	for (int ms = 0; ms < WAIT_MS && os_event_try(out->reconnect_stop_event) == EAGAIN; ms++)
		os_sleep_ms(1);
	os_sleep_ms(200);
	return false;
}

static void output_stop(void *data, uint64_t ts)
{
	UNUSED_PARAMETER(ts);
	obs_output_signal_stop(data, OBS_OUTPUT_SUCCESS);
}

static void output_raw_audio(void *data, struct audio_data *frames)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(frames);
}

/* Runs on the thread that made the attempt: the test's own for the first
 * one, the older reconnect thread for the second one. */
static void on_reconnect(void *param, calldata_t *cd)
{
	UNUSED_PARAMETER(param);
	obs_output_t *out = calldata_ptr(cd, "output");
	if (!(on_older_thread ? rec.stop_in_second_handler : rec.stop_in_first_handler))
		return;
	/* The older thread started the next one and sends its signal next. */
	for (int ms = 0; ms < WAIT_MS && os_atomic_load_long(&out->reconnect_threads_running) < 2; ms++)
		os_sleep_ms(1);
	obs_output_stop(out);
	os_atomic_set_bool(&rec.handler_returned, true);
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
	pthread_mutex_lock(&releases_mutex);
	num_releases = 0;
	pthread_mutex_unlock(&releases_mutex);
	assert_int_equal(os_event_init(&rec.in_start, OS_EVENT_TYPE_MANUAL), 0);
	output = obs_output_create(OUTPUT_ID, "reconnect thread end test output", NULL, NULL);
	assert_non_null(output);
	signal_handler_connect(obs_output_get_signal_handler(output), "reconnect", on_reconnect, NULL);
	return 0;
}

static int teardown(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up)
		return 0;
	obs_output_release(output);
	output = NULL;
	os_event_destroy(rec.in_start);
	return 0;
}

/* Waits until no reconnect thread uses the output any more. */
static void wait_threads_done(void)
{
	for (int ms = 0; ms < WAIT_MS && os_atomic_load_long(&output->reconnect_threads_running) > 0; ms++)
		os_sleep_ms(1);
	assert_int_equal(os_atomic_load_long(&output->reconnect_threads_running), 0);
}

/* os_task_queue_destroy() joins the queue's thread. */
static void libobs_calls_the_recording_functions(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up)
		skip();

	size_t before = num_releases;
	os_task_queue_t *queue = os_task_queue_create();
	assert_non_null(queue);
	os_task_queue_destroy(queue);
	assert_int_equal(num_releases, before + 1);
}

static void a_thread_done_before_the_stop_looks_is_released(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up)
		skip();

	obs_output_set_reconnect_settings(output, 20, LONG_DELAY_SEC);
	assert_true(obs_output_start(output));
	obs_output_signal_stop(output, OBS_OUTPUT_DISCONNECTED);
	assert_true(obs_output_reconnecting(output));
	pthread_t thread = output->reconnect_thread;
	assert_int_equal(times_released(thread), 0);

	/* The stop's first step; the thread is faster than its second. */
	os_event_signal(output->reconnect_stop_event);
	wait_threads_done();
	assert_false(output->reconnect_thread_active);
	obs_output_stop(output);

	assert_int_equal(os_atomic_load_long(&rec.starts), 1);
	assert_int_equal(times_released(thread), 1);
}

/* Starts the output, loses its connection and waits until the first attempt
 * to reconnect has started the second one. */
static void start_two_attempts(void)
{
	/* the first attempt comes at once */
	obs_output_set_reconnect_settings(output, 20, 0);
	assert_true(obs_output_start(output));
	obs_output_signal_stop(output, OBS_OUTPUT_DISCONNECTED);
	assert_int_equal(os_event_timedwait(rec.in_start, WAIT_MS), 0);
}

static void an_older_thread_in_its_start_is_released(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up)
		skip();

	rec.fail_fast = true;
	start_two_attempts();
	pthread_t older = rec.older_thread;
	pthread_t newer = output->reconnect_thread;
	assert_false(pthread_equal(older, newer));

	obs_output_stop(output);
	assert_false(output->reconnect_thread_active);
	wait_threads_done();

	/* the second attempt was still waiting: it never started the output */
	assert_int_equal(os_atomic_load_long(&rec.starts), 2);
	assert_int_equal(times_released(newer), 1);
	assert_int_equal(times_released(older), 1);
}

static void a_stop_on_an_older_thread_does_not_wait_for_itself(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up)
		skip();

	rec.fail_fast = true;
	rec.stop_in_second_handler = true;
	/* Returns only once the handler, and the stop in it, returned. */
	start_two_attempts();
	assert_true(os_atomic_load_bool(&rec.handler_returned));
	pthread_t older = rec.older_thread;
	wait_threads_done();

	assert_int_equal(os_atomic_load_long(&rec.starts), 2);
	assert_false(obs_output_reconnecting(output));
	assert_int_equal(times_released(older), 1);
}

static void a_stop_in_a_handler_does_not_wait_for_an_older_thread(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up)
		skip();

	rec.fail_fast = true;
	rec.stop_in_first_handler = true;
	start_two_attempts();
	assert_true(os_atomic_load_bool(&rec.handler_returned));
	pthread_t older = rec.older_thread;
	wait_threads_done();

	assert_int_equal(os_atomic_load_long(&rec.starts), 2);
	assert_false(obs_output_reconnecting(output));
	assert_int_equal(times_released(older), 1);
}

/* The flag of a thread that is gone: w32-pthreads stores the new thread's
 * handle after that thread runs, so one that ends at once does not find
 * itself in output->reconnect_thread and leaves its flag set. */
static void a_flag_that_a_gone_thread_left_does_not_hold_the_stop(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up)
		skip();

	obs_output_set_reconnect_settings(output, 20, LONG_DELAY_SEC);
	assert_true(obs_output_start(output));
	obs_output_signal_stop(output, OBS_OUTPUT_DISCONNECTED);
	os_event_signal(output->reconnect_stop_event);
	wait_threads_done();
	os_atomic_set_bool(&output->reconnect_thread_active, true);
	os_atomic_set_bool(&output->reconnecting, true);

	obs_output_stop(output);

	assert_int_equal(os_atomic_load_long(&rec.starts), 1);
	/* No thread is left to clear them before the release. */
	os_atomic_set_bool(&output->reconnecting, false);
	os_atomic_set_bool(&output->reconnect_thread_active, false);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(libobs_calls_the_recording_functions, setup, teardown),
		cmocka_unit_test_setup_teardown(a_thread_done_before_the_stop_looks_is_released, setup, teardown),
		cmocka_unit_test_setup_teardown(an_older_thread_in_its_start_is_released, setup, teardown),
		cmocka_unit_test_setup_teardown(a_stop_on_an_older_thread_does_not_wait_for_itself, setup, teardown),
		cmocka_unit_test_setup_teardown(a_stop_in_a_handler_does_not_wait_for_an_older_thread, setup, teardown),
		cmocka_unit_test_setup_teardown(a_flag_that_a_gone_thread_left_does_not_hold_the_stop, setup, teardown),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
