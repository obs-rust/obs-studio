/* C-source characterization of obs_video_query_idle_frame_state(), the
 * snapshot of the display and callback state that output_frames() takes once
 * per graphics tick before it locks mixes_mutex (#7439). Preserve these
 * assertions unchanged through the Rust port.
 *
 * The extracted fragment is compiled here over a fixture core (the `obs` it
 * reads) with recording doubles for the two mutexes and obs_display_enabled().
 * No OBS startup, graphics or video thread.
 *
 * Each case checks the exact call sequence and the returned state:
 * - with invalid core data the display list is not read, displays_mutex is
 *   not taken, *saw_display is not written and display_managed is false;
 * - with valid core data the display walk runs under displays_mutex, from
 *   first_display along next, and counts the enabled displays;
 * - *saw_display becomes true when the list is non-empty and is never
 *   cleared, so display_managed stays true after the last display is gone;
 *   a NULL saw_display is not written and leaves display_managed false;
 * - displays_mutex is released before draw_callbacks_mutex is taken, and the
 *   two callback counts are read under draw_callbacks_mutex in every case;
 * - both mutexes are released on return. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>
#include <errno.h>
#include <stdio.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"

#define DISPLAYS 4
#define CALLBACKS 4
#define LOG_SIZE 256

static struct obs_core core;
static struct obs_display displays[DISPLAYS];
static struct draw_callback draw_storage[CALLBACKS];
static struct rendered_callback rendered_storage[CALLBACKS];
static bool displays_locked;
static bool callbacks_locked;
static char events[LOG_SIZE];

/* Appends one event: a letter, then the index when it is not negative. */
static void record(char kind, int index)
{
	size_t len = strlen(events);
	if (index < 0)
		snprintf(events + len, sizeof(events) - len, "%s%c", len ? " " : "", kind);
	else
		snprintf(events + len, sizeof(events) - len, "%s%c%d", len ? " " : "", kind, index);
}

static int record_lock(pthread_mutex_t *mutex)
{
	/* Never nested: one of the two at a time. */
	assert_false(displays_locked);
	assert_false(callbacks_locked);
	if (mutex == &core.data.displays_mutex) {
		displays_locked = true;
		record('D', -1);
	} else {
		assert_ptr_equal(mutex, &core.data.draw_callbacks_mutex);
		callbacks_locked = true;
		record('C', -1);
	}
	return pthread_mutex_lock(mutex);
}

static int record_unlock(pthread_mutex_t *mutex)
{
	if (mutex == &core.data.displays_mutex) {
		assert_true(displays_locked);
		displays_locked = false;
		record('d', -1);
	} else {
		assert_ptr_equal(mutex, &core.data.draw_callbacks_mutex);
		assert_true(callbacks_locked);
		callbacks_locked = false;
		record('c', -1);
	}
	return pthread_mutex_unlock(mutex);
}

static bool record_enabled(obs_display_t *display)
{
	/* The list is walked only under displays_mutex. */
	assert_true(displays_locked);
	int index = (int)(display - displays);
	assert_true(index >= 0 && index < DISPLAYS);
	record('e', index);
	return display->enabled;
}

#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock record_lock
#define pthread_mutex_unlock record_unlock
#define obs_display_enabled record_enabled
#define obs (&core)
#include "libobs/obs-video-query-idle-frame-state.c.h"
#undef obs
#undef obs_display_enabled
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

static int setup(void **unused)
{
	(void)unused;
	memset(&core, 0, sizeof(core));
	memset(displays, 0, sizeof(displays));
	assert_int_equal(pthread_mutex_init(&core.data.displays_mutex, NULL), 0);
	assert_int_equal(pthread_mutex_init(&core.data.draw_callbacks_mutex, NULL), 0);
	core.data.draw_callbacks.array = draw_storage;
	core.data.draw_callbacks.capacity = CALLBACKS;
	core.data.rendered_callbacks.array = rendered_storage;
	core.data.rendered_callbacks.capacity = CALLBACKS;
	core.data.valid = true;
	displays_locked = false;
	callbacks_locked = false;
	events[0] = '\0';
	return 0;
}

static int teardown(void **unused)
{
	(void)unused;
	pthread_mutex_destroy(&core.data.displays_mutex);
	pthread_mutex_destroy(&core.data.draw_callbacks_mutex);
	return 0;
}

/* Links the given displays, in order, from first_display. */
static void link_displays(const int *order, size_t count, const bool *enabled)
{
	core.data.first_display = count ? &displays[order[0]] : NULL;
	for (size_t i = 0; i < count; i++) {
		struct obs_display *display = &displays[order[i]];
		display->enabled = enabled[i];
		display->next = i + 1 < count ? &displays[order[i + 1]] : NULL;
	}
}

/* Runs the query and checks the trace, that both mutexes are free, and that
 * the core's lists are unchanged. */
static struct obs_video_idle_frame_state query(bool *saw_display, const char *expected)
{
	struct obs_display *first = core.data.first_display;
	size_t draws = core.data.draw_callbacks.num;
	size_t rendereds = core.data.rendered_callbacks.num;

	struct obs_video_idle_frame_state state = obs_video_query_idle_frame_state(saw_display);

	assert_string_equal(events, expected);
	assert_false(displays_locked);
	assert_false(callbacks_locked);
	assert_int_equal(pthread_mutex_trylock(&core.data.displays_mutex), 0);
	pthread_mutex_unlock(&core.data.displays_mutex);
	assert_int_equal(pthread_mutex_trylock(&core.data.draw_callbacks_mutex), 0);
	pthread_mutex_unlock(&core.data.draw_callbacks_mutex);
	assert_ptr_equal(core.data.first_display, first);
	assert_int_equal(core.data.draw_callbacks.num, draws);
	assert_int_equal(core.data.rendered_callbacks.num, rendereds);
	return state;
}

static void test_no_displays_no_callbacks(void **state)
{
	(void)state;
	bool saw = false;
	struct obs_video_idle_frame_state s = query(&saw, "D d C c");
	assert_false(saw);
	assert_false(s.display_managed);
	assert_int_equal(s.enabled_displays, 0);
	assert_int_equal(s.draw_callbacks, 0);
	assert_int_equal(s.rendered_callbacks, 0);
}

static void test_enabled_displays_are_counted_in_list_order(void **state)
{
	(void)state;
	/* Linked in an order that differs from the array, so a walk that reads
	 * the array instead of next is visible. */
	const int order[] = {2, 0, 3, 1};
	const bool enabled[] = {true, false, true, true};
	link_displays(order, 4, enabled);
	bool saw = false;
	struct obs_video_idle_frame_state s = query(&saw, "D e2 e0 e3 e1 d C c");
	assert_true(saw);
	assert_true(s.display_managed);
	assert_int_equal(s.enabled_displays, 3);
}

static void test_only_disabled_displays_are_managed_with_none_enabled(void **state)
{
	(void)state;
	const int order[] = {1, 0};
	const bool enabled[] = {false, false};
	link_displays(order, 2, enabled);
	bool saw = false;
	struct obs_video_idle_frame_state s = query(&saw, "D e1 e0 d C c");
	assert_true(saw);
	assert_true(s.display_managed);
	assert_int_equal(s.enabled_displays, 0);
}

static void test_saw_display_is_sticky_after_the_last_display_goes(void **state)
{
	(void)state;
	const int order[] = {0};
	const bool enabled[] = {true};
	link_displays(order, 1, enabled);
	bool saw = false;
	struct obs_video_idle_frame_state s = query(&saw, "D e0 d C c");
	assert_true(saw);
	assert_true(s.display_managed);
	assert_int_equal(s.enabled_displays, 1);

	core.data.first_display = NULL;
	events[0] = '\0';
	s = query(&saw, "D d C c");
	assert_true(saw);
	assert_true(s.display_managed);
	assert_int_equal(s.enabled_displays, 0);
}

static void test_null_saw_display_is_not_written(void **state)
{
	(void)state;
	const int order[] = {0, 1};
	const bool enabled[] = {true, false};
	link_displays(order, 2, enabled);
	struct obs_video_idle_frame_state s = query(NULL, "D e0 e1 d C c");
	assert_false(s.display_managed);
	assert_int_equal(s.enabled_displays, 1);
}

static void test_invalid_data_skips_the_displays(void **state)
{
	(void)state;
	const int order[] = {0, 1};
	const bool enabled[] = {true, true};
	link_displays(order, 2, enabled);
	core.data.valid = false;
	core.data.draw_callbacks.num = 2;
	core.data.rendered_callbacks.num = 1;

	bool saw = false;
	struct obs_video_idle_frame_state s = query(&saw, "C c");
	assert_false(saw);
	assert_false(s.display_managed);
	assert_int_equal(s.enabled_displays, 0);
	assert_int_equal(s.draw_callbacks, 2);
	assert_int_equal(s.rendered_callbacks, 1);

	/* An earlier sighting is kept but not reported while the data is
	 * invalid. */
	saw = true;
	events[0] = '\0';
	s = query(&saw, "C c");
	assert_true(saw);
	assert_false(s.display_managed);
}

static void test_callback_counts_are_read(void **state)
{
	(void)state;
	core.data.draw_callbacks.num = 3;
	core.data.rendered_callbacks.num = 4;
	bool saw = true;
	struct obs_video_idle_frame_state s = query(&saw, "D d C c");
	assert_true(saw);
	assert_true(s.display_managed);
	assert_int_equal(s.enabled_displays, 0);
	assert_int_equal(s.draw_callbacks, 3);
	assert_int_equal(s.rendered_callbacks, 4);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(test_no_displays_no_callbacks, setup, teardown),
		cmocka_unit_test_setup_teardown(test_enabled_displays_are_counted_in_list_order, setup, teardown),
		cmocka_unit_test_setup_teardown(test_only_disabled_displays_are_managed_with_none_enabled, setup,
						teardown),
		cmocka_unit_test_setup_teardown(test_saw_display_is_sticky_after_the_last_display_goes, setup,
						teardown),
		cmocka_unit_test_setup_teardown(test_null_saw_display_is_not_written, setup, teardown),
		cmocka_unit_test_setup_teardown(test_invalid_data_skips_the_displays, setup, teardown),
		cmocka_unit_test_setup_teardown(test_callback_counts_are_read, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
