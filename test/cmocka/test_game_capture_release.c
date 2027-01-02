/* SPDX-License-Identifier: GPL-2.0-or-later */
/* Game Capture, "Capture any fullscreen application": a process that carries
 * the hook but never presents a frame must not keep the source from finding
 * the next game. These cases tick the decision that lets go of it. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include "plugins/win-capture/game-capture-release.h"

#define TARGET_PID 100
#define OTHER_PID 200
#define NO_PID 0

/* Exact in binary, so the tick counts below are exact. */
#define TICK 0.25f
#define TICKS_TO_RELEASE ((int)(OBS_GC_RELEASE_DELAY / TICK))
#define MANY_TICKS (TICKS_TO_RELEASE * 10)

/* A hooked target that never presented, with another process in front. */
static struct obs_gc_release_inputs stuck_target(void)
{
	return (struct obs_gc_release_inputs){
		.any_fullscreen = true,
		.target_pid = TARGET_PID,
		.foreground_pid = OTHER_PID,
	};
}

/* The tick that releases the target, counted from 1, or 0 when none does. */
static int release_tick(const struct obs_gc_release_inputs *in, float *background_time, int ticks)
{
	for (int i = 1; i <= ticks; i++) {
		if (obs_gc_should_release_target(in, TICK, background_time))
			return i;
	}
	return 0;
}

static void releases_a_target_left_in_the_background(void **state)
{
	(void)state;
	const struct obs_gc_release_inputs in = stuck_target();
	float background_time = 0.0f;

	assert_int_equal(TICKS_TO_RELEASE, 8); /* 2 seconds */
	assert_int_equal(release_tick(&in, &background_time, MANY_TICKS), TICKS_TO_RELEASE);
}

static void returning_to_the_target_restarts_the_delay(void **state)
{
	(void)state;
	struct obs_gc_release_inputs in = stuck_target();
	float background_time = 0.0f;

	assert_int_equal(release_tick(&in, &background_time, TICKS_TO_RELEASE - 1), 0);
	in.foreground_pid = TARGET_PID;
	assert_int_equal(release_tick(&in, &background_time, 1), 0);
	in.foreground_pid = OTHER_PID;
	assert_int_equal(release_tick(&in, &background_time, MANY_TICKS), TICKS_TO_RELEASE);
}

static void no_foreground_window_restarts_the_delay(void **state)
{
	(void)state;
	struct obs_gc_release_inputs in = stuck_target();
	float background_time = 0.0f;

	assert_int_equal(release_tick(&in, &background_time, TICKS_TO_RELEASE - 1), 0);
	in.foreground_pid = NO_PID;
	assert_int_equal(release_tick(&in, &background_time, MANY_TICKS), 0);
	in.foreground_pid = OTHER_PID;
	assert_int_equal(release_tick(&in, &background_time, MANY_TICKS), TICKS_TO_RELEASE);
}

static void keeps_a_target_in_the_foreground(void **state)
{
	(void)state;
	struct obs_gc_release_inputs in = stuck_target();
	in.foreground_pid = TARGET_PID;
	float background_time = 0.0f;

	assert_int_equal(release_tick(&in, &background_time, MANY_TICKS), 0);
}

static void keeps_a_target_that_is_captured(void **state)
{
	(void)state;
	struct obs_gc_release_inputs in = stuck_target();
	in.capturing = true;
	float background_time = 0.0f;

	assert_int_equal(release_tick(&in, &background_time, MANY_TICKS), 0);
}

static void waits_for_the_injector(void **state)
{
	(void)state;
	struct obs_gc_release_inputs in = stuck_target();
	in.injector_running = true;
	float background_time = 0.0f;

	assert_int_equal(release_tick(&in, &background_time, MANY_TICKS), 0);
	in.injector_running = false;
	assert_int_equal(release_tick(&in, &background_time, MANY_TICKS), TICKS_TO_RELEASE);
}

static void keeps_a_target_the_user_chose(void **state)
{
	(void)state;
	struct obs_gc_release_inputs in = stuck_target();
	in.any_fullscreen = false;
	float background_time = 0.0f;

	assert_int_equal(release_tick(&in, &background_time, MANY_TICKS), 0);
}

/* The plugin's side of a capture: stopping it signals the event if it is open. */
struct fake_capture {
	void *hook_stop;
	int stops;
	int stop_signals;
};

static void close_fake_event(void **event)
{
	*event = NULL;
}

static void stop_fake_capture(void *data)
{
	struct fake_capture *capture = data;

	capture->stops++;
	if (capture->hook_stop)
		capture->stop_signals++;
	close_fake_event(&capture->hook_stop);
}

static void releasing_does_not_signal_the_stop_event(void **state)
{
	(void)state;
	int event = 0;
	struct fake_capture capture = {.hook_stop = &event};

	obs_gc_release_target(&capture.hook_stop, close_fake_event, stop_fake_capture, &capture);

	assert_int_equal(capture.stops, 1);
	assert_int_equal(capture.stop_signals, 0);
	assert_null(capture.hook_stop);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(releases_a_target_left_in_the_background),
		cmocka_unit_test(returning_to_the_target_restarts_the_delay),
		cmocka_unit_test(no_foreground_window_restarts_the_delay),
		cmocka_unit_test(keeps_a_target_in_the_foreground),
		cmocka_unit_test(keeps_a_target_that_is_captured),
		cmocka_unit_test(waits_for_the_injector),
		cmocka_unit_test(keeps_a_target_the_user_chose),
		cmocka_unit_test(releasing_does_not_signal_the_stop_event),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
