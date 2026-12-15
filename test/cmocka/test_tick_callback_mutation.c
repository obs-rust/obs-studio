/* A tick callback that adds or removes a tick callback on the graphics thread
 * must not make the video thread skip or repeat another callback in that
 * frame (obs-rust/obs-studio#6898, upstream obsproject/obs-studio#14338).
 *
 * The callbacks log one letter per call; `a`, registered first, runs first in
 * each pass and starts a new space-separated group, so the log reads one
 * group per frame. A callback added during a pass first runs in the next
 * frame; one removed before its turn does not run. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <string.h>
#include <obs.h>
#include <util/threading.h>

#define PASSES 4

enum action { ADD_C, REMOVE_C };

static struct {
	pthread_mutex_t mutex;
	os_event_t *done;
	enum action action;
	bool armed;
	bool logging;
	int passes;
	char log[64];
	size_t len;
} trace;

static void append(char c)
{
	if (trace.len + 1 < sizeof(trace.log)) {
		trace.log[trace.len++] = c;
		trace.log[trace.len] = '\0';
	}
}

static void tick_c(void *param, float seconds);

static void tick_a(void *param, float seconds)
{
	(void)param;
	(void)seconds;
	pthread_mutex_lock(&trace.mutex);
	if (!trace.armed || trace.passes >= PASSES) {
		/* The pass after the last one logs nothing. */
		trace.logging = false;
		pthread_mutex_unlock(&trace.mutex);
		return;
	}
	trace.logging = true;
	trace.passes++;
	if (trace.len)
		append(' ');
	append('a');
	const bool act = trace.passes == 3;
	const bool last = trace.passes == PASSES;
	const enum action action = trace.action;
	pthread_mutex_unlock(&trace.mutex);

	/* The video thread already holds the recursive draw-callbacks mutex. */
	if (act && action == ADD_C)
		obs_add_tick_callback(tick_c, NULL);
	else if (act && action == REMOVE_C)
		obs_remove_tick_callback(tick_c, NULL);
	if (last)
		os_event_signal(trace.done);
}

static void log_call(char letter)
{
	pthread_mutex_lock(&trace.mutex);
	if (trace.logging)
		append(letter);
	pthread_mutex_unlock(&trace.mutex);
}

static void tick_b(void *param, float seconds)
{
	(void)param;
	(void)seconds;
	log_call('b');
}

static void tick_c(void *param, float seconds)
{
	(void)param;
	(void)seconds;
	log_call('c');
}

static void run(enum action action, bool with_c, const char *expected)
{
	pthread_mutex_lock(&trace.mutex);
	trace.action = action;
	trace.armed = false;
	trace.logging = false;
	trace.passes = 0;
	trace.len = 0;
	trace.log[0] = '\0';
	pthread_mutex_unlock(&trace.mutex);
	os_event_reset(trace.done);

	/* Newest first in the array, so `a` (oldest) runs first in each pass. */
	obs_add_tick_callback(tick_a, NULL);
	obs_add_tick_callback(tick_b, NULL);
	if (with_c)
		obs_add_tick_callback(tick_c, NULL);

	pthread_mutex_lock(&trace.mutex);
	trace.armed = true;
	pthread_mutex_unlock(&trace.mutex);

	/* The bound only turns a hang into a failure. */
	assert_int_equal(os_event_timedwait(trace.done, 30000), 0);

	/* Removing waits for the pass in progress, so the log is final after. */
	obs_remove_tick_callback(tick_a, NULL);
	obs_remove_tick_callback(tick_b, NULL);
	obs_remove_tick_callback(tick_c, NULL);

	pthread_mutex_lock(&trace.mutex);
	char log[sizeof(trace.log)];
	memcpy(log, trace.log, sizeof(log));
	pthread_mutex_unlock(&trace.mutex);
	fprintf(stderr, "tick log: \"%s\"\n", log);
	assert_string_equal(log, expected);
}

static void add_from_callback_skips_nothing(void **state)
{
	(void)state;
	/* Upstream skipped `b` in pass 3 and ran `c` in its place: "ab ab ac abc". */
	run(ADD_C, false, "ab ab ab abc");
}

static void remove_from_callback_repeats_nothing(void **state)
{
	(void)state;
	/* Upstream ran `a` again in pass 3 after it removed `c`. */
	run(REMOVE_C, true, "abc abc ab ab");
}

static int setup(void **state)
{
	(void)state;
	assert_int_equal(pthread_mutex_init(&trace.mutex, NULL), 0);
	assert_int_equal(os_event_init(&trace.done, OS_EVENT_TYPE_MANUAL), 0);
	/* A startup failure is a failing test, never a passing skip. */
	assert_true(obs_startup("en-US", NULL, NULL));

	struct obs_video_info video = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 30,
		.fps_den = 1,
		.base_width = 32,
		.base_height = 32,
		.output_width = 32,
		.output_height = 32,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	assert_int_equal(obs_reset_video(&video), OBS_VIDEO_SUCCESS);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	obs_shutdown();
	os_event_destroy(trace.done);
	pthread_mutex_destroy(&trace.mutex);
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(add_from_callback_skips_nothing),
		cmocka_unit_test(remove_from_callback_repeats_nothing),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
