/* Regression test for obs-rust/obs-studio#6497: when a source changed
 * between shown and hidden (or active and inactive), obs_source_video_tick()
 * walked the source's filter list on the video thread without
 * filter_mutex and without a reference on each filter, and called each
 * filter's show (hide, activate, deactivate) callback in the middle of the
 * walk. A filter removed or added on another thread meanwhile (the UI, a
 * script, an obs-websocket RemoveSourceFilter) changed the array under the
 * walk: the walk then read a moved array, stepped the wrong filter, or used
 * a filter whose last reference was already gone.
 *
 * The test parks the walk inside the first filter's show callback, removes
 * the filter the walk would step next from the test thread, and lets the
 * walk go on. The walk must step every filter it found when it began, each
 * once: on the unfixed code the array has shrunk under it, so it shows the
 * parked filter a second time and never shows the removed one. The test
 * holds its own reference on both filters, so nothing is freed in either
 * case and a failure ends cleanly.
 *
 * The core runs video on libobs-opengl, so the test is built on Linux only
 * and runs under xvfb-run; without a display the case skips. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>

#include "obs-internal.h"
#include <util/platform.h>
#include <util/threading.h>

#define SOURCE_ID "test_filter_walk_source"
#define FILTER_ID "test_filter_walk_filter"

static bool obs_up;

/* The filter whose show callback parks the walk once, and the counts. */
static obs_source_t *park_filter;
static obs_source_t *other_filter;
static volatile long park_shows;
static volatile long other_shows;
static volatile bool parked_once;
static os_event_t *parked;
static os_event_t *resume;

static const char *source_name(void *unused)
{
	(void)unused;
	return "filter walk";
}

static void *source_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void source_destroy(void *data)
{
	(void)data;
}

static void source_render(void *data, gs_effect_t *effect)
{
	(void)data;
	(void)effect;
}

static void filter_show(void *data)
{
	obs_source_t *filter = data;
	if (filter == park_filter) {
		os_atomic_inc_long(&park_shows);
		if (!os_atomic_set_bool(&parked_once, true)) {
			os_event_signal(parked);
			os_event_timedwait(resume, 5000);
		}
	} else if (filter == other_filter) {
		os_atomic_inc_long(&other_shows);
	}
}

static struct obs_source_info walk_source = {
	.id = SOURCE_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_VIDEO,
	.get_name = source_name,
	.create = source_create,
	.destroy = source_destroy,
	.video_render = source_render,
};

static struct obs_source_info walk_filter = {
	.id = FILTER_ID,
	.type = OBS_SOURCE_TYPE_FILTER,
	.output_flags = OBS_SOURCE_VIDEO,
	.get_name = source_name,
	.create = source_create,
	.destroy = source_destroy,
	.video_render = source_render,
	.show = filter_show,
};

static void filter_removed_mid_walk_is_still_stepped_once(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	assert_int_equal(os_event_init(&parked, OS_EVENT_TYPE_AUTO), 0);
	assert_int_equal(os_event_init(&resume, OS_EVENT_TYPE_AUTO), 0);

	obs_source_t *source = obs_source_create(SOURCE_ID, "walk source", NULL, NULL);
	assert_non_null(source);
	obs_source_t *a = obs_source_create(FILTER_ID, "walk filter a", NULL, NULL);
	obs_source_t *b = obs_source_create(FILTER_ID, "walk filter b", NULL, NULL);
	assert_non_null(a);
	assert_non_null(b);

	/* obs_source_filter_add() inserts at the front: the list is [b, a],
	 * and the walk runs from the last to the first, so a comes first. */
	obs_source_filter_add(source, a);
	obs_source_filter_add(source, b);
	park_filter = a;
	other_filter = b;

	/* The next video tick sees the show edge and walks the filters. */
	obs_source_inc_showing(source);
	bool walk_parked = os_event_timedwait(parked, 5000) == 0;

	/* The walk is inside a's show callback: remove b, which it has not
	 * reached yet. */
	if (walk_parked)
		obs_source_filter_remove(source, b);
	os_event_signal(resume);

	/* Let the walk finish (one show each, or a second one for a). */
	for (int i = 0; i < 100 && os_atomic_load_long(&park_shows) + os_atomic_load_long(&other_shows) < 2; i++)
		os_sleep_ms(10);
	os_sleep_ms(200);

	long a_shows = os_atomic_load_long(&park_shows);
	long b_shows = os_atomic_load_long(&other_shows);
	fprintf(stderr, "filter a shown %ld time(s), removed filter b shown %ld time(s)\n", a_shows, b_shows);

	obs_source_dec_showing(source);
	os_sleep_ms(100);
	park_filter = NULL;
	other_filter = NULL;
	obs_source_filter_remove(source, a);
	obs_source_release(a);
	obs_source_release(b);
	obs_source_release(source);
	obs_wait_for_destroy_queue();
	os_event_destroy(parked);
	os_event_destroy(resume);

	if (!walk_parked) {
		fprintf(stderr, "the video tick never showed the filters, so the case proves nothing\n");
		fail();
	}
	if (a_shows != 1 || b_shows != 1) {
		fprintf(stderr, "obs_source_video_tick walked a filter list that changed under it: it must step "
				"each filter it found when it began exactly once\n");
		fail();
	}
}

static int group_setup(void **state)
{
	(void)state;
	obs_up = obs_startup("en-US", NULL, NULL);
	if (!obs_up) {
		fprintf(stderr, "skipped: obs_startup failed (no display?)\n");
		return 0;
	}

	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 30,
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
	int ret = obs_reset_video(&ovi);
	if (ret != OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "skipped: obs_reset_video failed: %d\n", ret);
		obs_shutdown();
		obs_up = false;
		return 0;
	}

	obs_register_source(&walk_source);
	obs_register_source(&walk_filter);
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
		cmocka_unit_test(filter_removed_mid_walk_is_still_stepped_once),
	};

	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
