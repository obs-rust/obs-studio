/* obs_source_get_color_space() asks a filter, whose callback asks its target
 * in turn. A filter of the chain that another thread removes meanwhile must
 * stay alive until the outermost call has ended (#7703), as for the size of a
 * source (#7921).
 *
 * The case removes the second filter from inside the first one's callback,
 * waits until everything released is destroyed, and looks whether the second
 * one is gone. It never uses the filter after that, so a failure ends cleanly.
 * Needs no video; obs_startup() needs a display on Linux, so the case skips
 * without one. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>

#include <obs.h>
#include <util/threading.h>

#define BOX_ID "color_space_walk_box"
#define FILTER_ID "color_space_walk_filter"

static bool obs_up;
static obs_source_t *box;
static obs_source_t *first;
/* Compared, never used: the case gives its reference up. */
static obs_source_t *second;
static bool remove_second;
static bool first_asked;
static long destroyed_in_callback;
static volatile long destroyed;

static const char *type_name(void *unused)
{
	(void)unused;
	return "color space filter walk";
}

static void *data_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void box_destroy(void *data)
{
	(void)data;
}

static void filter_destroy(void *data)
{
	(void)data;
	os_atomic_inc_long(&destroyed);
}

static uint32_t box_size(void *data)
{
	(void)data;
	return 16;
}

static enum gs_color_space box_space(void *data, size_t count, const enum gs_color_space *preferred)
{
	(void)data;
	(void)count;
	(void)preferred;
	return GS_CS_709_EXTENDED;
}

static void *remove_thread(void *unused)
{
	(void)unused;
	obs_source_filter_remove(box, second);
	while (obs_wait_for_destroy_queue())
		;
	return NULL;
}

/* As a filter plugin does: the color space of its target. */
static enum gs_color_space filter_space(void *data, size_t count, const enum gs_color_space *preferred)
{
	obs_source_t *target = obs_filter_get_target(data);

	if (data == first) {
		first_asked = true;
		if (remove_second) {
			remove_second = false;
			pthread_t thread;
			if (pthread_create(&thread, NULL, remove_thread, NULL) == 0)
				pthread_join(thread, NULL);
			destroyed_in_callback = os_atomic_load_long(&destroyed);
			if (destroyed_in_callback)
				return GS_CS_SRGB;
		}
	}
	return target ? obs_source_get_color_space(target, count, preferred) : GS_CS_SRGB;
}

static void a_removed_filter_outlives_the_query(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	box = obs_source_create_private(BOX_ID, "box", NULL);
	second = obs_source_create_private(FILTER_ID, "second", NULL);
	first = obs_source_create_private(FILTER_ID, "first", NULL);
	/* each goes to the front of the list */
	obs_source_filter_add(box, second);
	obs_source_filter_add(box, first);
	/* now only the list keeps it alive */
	obs_source_release(second);

	const enum gs_color_space whole = obs_source_get_color_space(first, 0, NULL);
	remove_second = true;
	first_asked = false;
	obs_source_get_color_space(first, 0, NULL);
	const long in_callback = destroyed_in_callback;
	while (obs_wait_for_destroy_queue())
		;
	const long after = os_atomic_load_long(&destroyed);
	const enum gs_color_space without = obs_source_get_color_space(first, 0, NULL);

	obs_source_filter_remove(box, first);
	obs_source_release(first);
	obs_source_release(box);
	while (obs_wait_for_destroy_queue())
		;

	fprintf(stderr, "whole %d, without %d, freed during the query %ld, after it %ld\n", (int)whole, (int)without,
		in_callback, after);
	assert_true(first_asked);
	assert_int_equal(whole, GS_CS_709_EXTENDED);
	assert_int_equal(without, GS_CS_709_EXTENDED);
	/* alive during the query, freed after it */
	assert_int_equal(in_callback, 0);
	assert_int_equal(after, 1);
	assert_int_equal(os_atomic_load_long(&destroyed), 2);
}

static int group_setup(void **state)
{
	(void)state;
	obs_up = obs_startup("en-US", NULL, NULL);
	if (!obs_up) {
		fprintf(stderr, "obs_startup failed (no display?), skipping\n");
		return 0;
	}
	struct obs_source_info box_info = {
		.id = BOX_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = type_name,
		.create = data_create,
		.destroy = box_destroy,
		.get_width = box_size,
		.get_height = box_size,
		.video_get_color_space = box_space,
	};
	struct obs_source_info filter_info = {
		.id = FILTER_ID,
		.type = OBS_SOURCE_TYPE_FILTER,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = type_name,
		.create = data_create,
		.destroy = filter_destroy,
		.video_get_color_space = filter_space,
	};
	obs_register_source(&box_info);
	obs_register_source(&filter_info);
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (obs_up)
		obs_shutdown();
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(a_removed_filter_outlives_the_query),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
