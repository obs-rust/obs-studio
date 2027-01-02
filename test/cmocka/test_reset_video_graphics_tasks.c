/* Regression test (#7953): graphics tasks that are queued when the video is
 * reset must still run, once and in order.
 *
 * The graphics thread runs its tasks, sleeps until the next frame and then
 * looks whether it should stop. A task that is queued during its last sleep is
 * left in the queue. obs_reset_video() used to free the queue, so the task was
 * lost, and a caller that waited for it waited forever.
 *
 * Public API only. Every wait has a limit; a lost task leaves a thread that
 * cannot be stopped, so the test then ends the process with an error. Core
 * video needs a graphics module and an X display (run under xvfb-run); without
 * them the cases skip.
 */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include <obs.h>
#include <util/platform.h>
#include <util/threading.h>

#define LIMIT_MS 20000
#define SOURCE_ID "reset_video_graphics_tasks_source"
#define WAITING_SOURCE_ID "reset_video_graphics_tasks_waiting_source"
#define OUTPUT_ID "reset_video_graphics_tasks_output"

/* ------------------------------------------------------------------------- */
/* Tasks that write down their order. */

static pthread_mutex_t log_mutex = PTHREAD_MUTEX_INITIALIZER;
static char ran[32];
static bool wrong_thread;

static void note(void *param)
{
	pthread_mutex_lock(&log_mutex);
	size_t len = strlen(ran);
	if (len + 1 < sizeof(ran))
		ran[len] = *(const char *)param;
	if (!obs_in_task_thread(OBS_TASK_GRAPHICS))
		wrong_thread = true;
	pthread_mutex_unlock(&log_mutex);
}

static void assert_ran(const char *expected)
{
	pthread_mutex_lock(&log_mutex);
	char copy[sizeof(ran)];
	memcpy(copy, ran, sizeof(copy));
	bool wrong = wrong_thread;
	pthread_mutex_unlock(&log_mutex);
	assert_string_equal(copy, expected);
	assert_false(wrong);
}

static void wait_or_die(os_event_t *event, const char *what)
{
	if (os_event_timedwait(event, LIMIT_MS) == 0)
		return;
	fprintf(stderr, "FAILED: %s after %d ms\n", what, LIMIT_MS);
	fflush(NULL);
	_exit(1);
}

/* Counts the warnings about a wait without a graphics thread (#7995). */
static volatile long wait_warnings;
static log_handler_t previous_handler;
static void *previous_param;

static void count_wait_warnings(int level, const char *format, va_list args, void *param)
{
	(void)param;
	char line[512];
	va_list copy;
	va_copy(copy, args);
	vsnprintf(line, sizeof(line), format, copy);
	va_end(copy);
	if (level == LOG_WARNING && strstr(line, "obs_queue_task") && strstr(line, "no graphics thread"))
		os_atomic_inc_long(&wait_warnings);
	previous_handler(level, format, args, previous_param);
}

/* What a plugin's delayed destroy does: textures, inside the context and by
 * mistake outside of it. */
static bool made_texture;

static void use_textures(void *param)
{
	obs_enter_graphics();
	gs_texture_t *texture = gs_texture_create(16, 16, GS_RGBA, 1, NULL, 0);
	made_texture = texture != NULL;
	gs_texrender_t *render = gs_texrender_create(GS_RGBA, GS_ZS_NONE);
	gs_texrender_destroy(render);
	gs_texture_destroy(texture);
	obs_leave_graphics();

	gs_texture_destroy(gs_texture_create(16, 16, GS_RGBA, 1, NULL, 0));
	note(param);
}

struct waiter {
	pthread_t thread;
	os_event_t *done;
};

static void *wait_for_task(void *param)
{
	struct waiter *w = param;
	obs_queue_task(OBS_TASK_GRAPHICS, note, (void *)"c", true);
	os_event_signal(w->done);
	return NULL;
}

/* Queues a, b, c and d; a second thread waits for c. */
static void queue_tasks(struct waiter *w)
{
	assert_int_equal(os_event_init(&w->done, OS_EVENT_TYPE_MANUAL), 0);
	obs_queue_task(OBS_TASK_GRAPHICS, note, (void *)"a", false);
	obs_queue_task(OBS_TASK_GRAPHICS, note, (void *)"b", false);
	assert_int_equal(pthread_create(&w->thread, NULL, wait_for_task, w), 0);
	os_sleep_ms(150);
	obs_queue_task(OBS_TASK_GRAPHICS, note, (void *)"d", false);
}

static void join_waiter(struct waiter *w)
{
	wait_or_die(w->done, "obs_queue_task(OBS_TASK_GRAPHICS, wait) did not return");
	pthread_join(w->thread, NULL);
	os_event_destroy(w->done);
}

static void signal_event(void *param)
{
	os_event_signal(param);
}

/* Returns when the graphics thread has run every task before this one. */
static void wait_for_graphics_tasks(void)
{
	os_event_t *event;
	assert_int_equal(os_event_init(&event, OS_EVENT_TYPE_AUTO), 0);
	obs_queue_task(OBS_TASK_GRAPHICS, signal_event, event, false);
	wait_or_die(event, "a graphics task did not run");
	os_event_destroy(event);
}

/* ------------------------------------------------------------------------- */

static struct obs_video_info video_info(uint32_t fps)
{
	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = fps,
		.fps_den = 1,
		.base_width = 64,
		.base_height = 64,
		.output_width = 64,
		.output_height = 64,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	return ovi;
}

static int reset_video(uint32_t fps)
{
	struct obs_video_info ovi = video_info(fps);
	return obs_reset_video(&ovi);
}

/* The largest canvas that obs_reset_video() accepts. Mesa's software renderer
 * has no texture of that size, so the reset fails after it has stopped the
 * graphics thread, and leaves none. */
static void fail_to_reset_video(void)
{
	struct obs_video_info ovi = video_info(30);
	ovi.base_width = 32 * 1024;
	ovi.base_height = 32 * 1024;
	int ret = obs_reset_video(&ovi);
	if (ret == OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "skipped: this device has a texture of 32768x32768\n");
		skip();
	}
	assert_int_equal(ret, OBS_VIDEO_FAIL);
}

static bool obs_up;

#define REQUIRE_OBS()                                                                        \
	do {                                                                                 \
		if (!obs_up) {                                                               \
			fprintf(stderr, "skipped: obs_startup or obs_reset_video failed\n"); \
			skip();                                                              \
		}                                                                            \
	} while (false)

/* One frame per second: the thread sleeps nearly all of that second, and the
 * tasks are queued early in it. */
static void tasks_survive_a_reset(void **state)
{
	(void)state;
	REQUIRE_OBS();

	assert_int_equal(reset_video(1), OBS_VIDEO_SUCCESS);
	wait_for_graphics_tasks();
	struct waiter w;
	queue_tasks(&w);
	assert_int_equal(reset_video(30), OBS_VIDEO_SUCCESS);

	join_waiter(&w);
	wait_for_graphics_tasks();
	assert_ran("abcd");
}

/* No graphics thread is left: the tasks wait for the next one. */
static void tasks_survive_a_failed_reset(void **state)
{
	(void)state;
	REQUIRE_OBS();

	fail_to_reset_video();
	struct waiter w;
	queue_tasks(&w);
	fail_to_reset_video();
	assert_ran("");

	assert_int_equal(reset_video(30), OBS_VIDEO_SUCCESS);
	join_waiter(&w);
	wait_for_graphics_tasks();
	assert_ran("abcd");
}

/* No reset comes any more: obs_shutdown() runs what is left, so that the
 * waiting thread goes on. */
static void tasks_run_at_shutdown(void **state)
{
	(void)state;
	REQUIRE_OBS();

	fail_to_reset_video();
	struct waiter w;
	queue_tasks(&w);

	obs_up = false;
	obs_shutdown();
	join_waiter(&w);
	assert_ran("abcd");
}

static os_event_t *shutdown_done;

static void *shut_down(void *unused)
{
	(void)unused;
	obs_shutdown();
	os_event_signal(shutdown_done);
	return NULL;
}

static void wait_on_destruction_thread(void *param)
{
	os_event_signal(param);
	obs_queue_task(OBS_TASK_GRAPHICS, note, (void *)"a", true);
}

/* obs_shutdown() first waits for the destruction thread, which here waits for
 * a graphics task. */
static void shutdown_does_not_wait_for_a_task_that_waits(void **state)
{
	(void)state;
	REQUIRE_OBS();

	fail_to_reset_video();
	os_event_t *started;
	assert_int_equal(os_event_init(&started, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&shutdown_done, OS_EVENT_TYPE_MANUAL), 0);
	obs_queue_task(OBS_TASK_DESTROY, wait_on_destruction_thread, started, false);
	wait_or_die(started, "the destruction task did not start");
	os_sleep_ms(150);

	pthread_t thread;
	obs_up = false;
	assert_int_equal(pthread_create(&thread, NULL, shut_down, NULL), 0);
	wait_or_die(shutdown_done, "obs_shutdown() did not return");
	pthread_join(thread, NULL);
	os_event_destroy(shutdown_done);
	os_event_destroy(started);
	assert_ran("a");
}

static const char *output_name(void *unused)
{
	(void)unused;
	return "output";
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
	return obs_output_begin_data_capture(data, 0);
}

static void output_stop(void *data, uint64_t ts)
{
	(void)ts;
	obs_queue_task(OBS_TASK_GRAPHICS, note, (void *)"a", false);
	obs_queue_task(OBS_TASK_GRAPHICS, use_textures, (void *)"b", false);
	obs_output_end_data_capture(data);
}

static void output_video(void *data, struct video_data *frame)
{
	(void)data;
	(void)frame;
}

/* An active output is stopped by obs_shutdown() just before the graphics
 * thread: what it queues then falls into that thread's last sleep. */
static void tasks_of_the_last_frame_run_at_shutdown(void **state)
{
	(void)state;
	REQUIRE_OBS();

	assert_int_equal(reset_video(1), OBS_VIDEO_SUCCESS);
	struct obs_output_info info = {
		.id = OUTPUT_ID,
		.flags = OBS_OUTPUT_VIDEO,
		.get_name = output_name,
		.create = output_create,
		.destroy = output_destroy,
		.start = output_start,
		.stop = output_stop,
		.raw_video = output_video,
	};
	obs_register_output(&info);
	obs_output_t *output = obs_output_create(OUTPUT_ID, "output", NULL, NULL);
	assert_non_null(output);
	assert_true(obs_output_start(output));

	obs_up = false;
	obs_shutdown();
	assert_ran("ab");
	assert_true(made_texture);
}

/* No obs_reset_video() at all: the task runs without a graphics device, and
 * its gs_* calls do nothing. */
static void tasks_run_at_shutdown_without_a_device(void **state)
{
	(void)state;
	REQUIRE_OBS();

	made_texture = true;
	obs_queue_task(OBS_TASK_GRAPHICS, use_textures, (void *)"a", false);

	obs_up = false;
	obs_shutdown();
	assert_ran("a");
	assert_false(made_texture);
}

/* The wait goes on, for a thread that may still start the video, but the log
 * says why (#7995). Only the task that is waited for is worth a warning. */
static void a_wait_before_the_first_reset_warns(void **state)
{
	(void)state;
	REQUIRE_OBS();

	struct waiter w;
	queue_tasks(&w);
	assert_ran("");
	const long warnings = os_atomic_load_long(&wait_warnings);

	if (reset_video(30) != OBS_VIDEO_SUCCESS) {
		obs_up = false;
		obs_shutdown();
		join_waiter(&w);
		fprintf(stderr, "skipped: obs_reset_video failed\n");
		skip();
	}
	join_waiter(&w);
	wait_for_graphics_tasks();
	assert_ran("abcd");
	assert_int_equal(warnings, 1);
	assert_int_equal(os_atomic_load_long(&wait_warnings), 1);
}

static void a_wait_after_a_failed_reset_warns(void **state)
{
	(void)state;
	REQUIRE_OBS();

	fail_to_reset_video();
	struct waiter w;
	queue_tasks(&w);
	assert_ran("");
	const long warnings = os_atomic_load_long(&wait_warnings);

	assert_int_equal(reset_video(30), OBS_VIDEO_SUCCESS);
	join_waiter(&w);
	wait_for_graphics_tasks();
	assert_ran("abcd");
	assert_int_equal(warnings, 1);
	assert_int_equal(os_atomic_load_long(&wait_warnings), 1);
}

static void a_wait_with_a_graphics_thread_does_not_warn(void **state)
{
	(void)state;
	REQUIRE_OBS();

	struct waiter w;
	queue_tasks(&w);
	join_waiter(&w);
	wait_for_graphics_tasks();
	assert_ran("abcd");
	assert_int_equal(os_atomic_load_long(&wait_warnings), 0);
}

static const char *source_name(void *unused)
{
	(void)unused;
	return "source";
}

static void *source_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void source_destroy(void *data)
{
	(void)data;
	obs_queue_task(OBS_TASK_GRAPHICS, note, (void *)"x", false);
}

/* A source that is left alive is destroyed by obs_shutdown() after the modules
 * were unloaded. A graphics task that it queues then is dropped: its code may
 * need what the module has given back. */
static void late_tasks_are_dropped_at_shutdown(void **state)
{
	(void)state;
	REQUIRE_OBS();

	struct obs_source_info info = {
		.id = SOURCE_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.get_name = source_name,
		.create = source_create,
		.destroy = source_destroy,
	};
	obs_register_source(&info);
	assert_non_null(obs_source_create_private(SOURCE_ID, "left alive", NULL));

	obs_up = false;
	obs_shutdown();
	assert_ran("");
}

static os_event_t *destroy_returned;

static void source_destroy_waits(void *data)
{
	(void)data;
	obs_queue_task(OBS_TASK_GRAPHICS, note, (void *)"x", true);
	os_event_signal(destroy_returned);
}

/* The same, but the source waits for its task. Nothing will run it, so the
 * call has to return, and the shutdown with it (#7995). */
static void late_tasks_that_wait_are_refused_at_shutdown(void **state)
{
	(void)state;
	REQUIRE_OBS();

	struct obs_source_info info = {
		.id = WAITING_SOURCE_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.get_name = source_name,
		.create = source_create,
		.destroy = source_destroy_waits,
	};
	obs_register_source(&info);
	assert_non_null(obs_source_create_private(WAITING_SOURCE_ID, "left alive", NULL));
	assert_int_equal(os_event_init(&destroy_returned, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&shutdown_done, OS_EVENT_TYPE_MANUAL), 0);

	pthread_t thread;
	obs_up = false;
	assert_int_equal(pthread_create(&thread, NULL, shut_down, NULL), 0);
	wait_or_die(shutdown_done, "obs_shutdown() did not return");
	pthread_join(thread, NULL);
	assert_int_equal(os_event_try(destroy_returned), 0);
	os_event_destroy(shutdown_done);
	os_event_destroy(destroy_returned);
	assert_ran("");
}

static int setup_without_video(void **state)
{
	(void)state;
	memset(ran, 0, sizeof(ran));
	wrong_thread = false;
	made_texture = false;
	os_atomic_set_long(&wait_warnings, 0);
	obs_up = obs_startup("en-US", NULL, NULL);
	if (!obs_up) {
		fprintf(stderr, "skipped: obs_startup failed (no display?)\n");
		return 0;
	}
	return 0;
}

static int setup(void **state)
{
	setup_without_video(state);
	if (!obs_up)
		return 0;
	int ret = reset_video(30);
	if (ret != OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "skipped: obs_reset_video failed: %d\n", ret);
		obs_shutdown();
		obs_up = false;
	}
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	if (obs_up)
		obs_shutdown();
	obs_up = false;
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(tasks_survive_a_reset, setup, teardown),
		cmocka_unit_test_setup_teardown(tasks_survive_a_failed_reset, setup, teardown),
		cmocka_unit_test_setup_teardown(tasks_run_at_shutdown, setup, teardown),
		cmocka_unit_test_setup_teardown(shutdown_does_not_wait_for_a_task_that_waits, setup, teardown),
		cmocka_unit_test_setup_teardown(tasks_of_the_last_frame_run_at_shutdown, setup, teardown),
		cmocka_unit_test_setup_teardown(tasks_run_at_shutdown_without_a_device, setup_without_video, teardown),
		cmocka_unit_test_setup_teardown(a_wait_before_the_first_reset_warns, setup_without_video, teardown),
		cmocka_unit_test_setup_teardown(a_wait_after_a_failed_reset_warns, setup, teardown),
		cmocka_unit_test_setup_teardown(a_wait_with_a_graphics_thread_does_not_warn, setup, teardown),
		cmocka_unit_test_setup_teardown(late_tasks_are_dropped_at_shutdown, setup, teardown),
		cmocka_unit_test_setup_teardown(late_tasks_that_wait_are_refused_at_shutdown, setup, teardown),
	};
	base_get_log_handler(&previous_handler, &previous_param);
	base_set_log_handler(count_wait_warnings, NULL);
	cmocka_set_test_filter(getenv("OBS_TEST_CASE"));
	return cmocka_run_group_tests(tests, NULL, NULL);
}
