/* The Mask Filter must upload a new animated-GIF frame only when the decoder
 * reports a fresh frame (#7452): one frame change across 60 ticks is one
 * texture upload, not 60. The real mask_filter_tick is compiled here against
 * counting doubles for the graphics and decoder calls it makes, so the test
 * fails against the old ungated filter (an upload on every tick) and passes
 * against the gated filter (an upload only on a fresh frame). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include "plugins/obs-filters/build/obs-filters.pch.h"

/* The test owns the frame clock and the upload counter; no graphics thread or
 * decoder is started, so every graphics/decoder call mask_filter_tick makes is
 * a controlled double below. */
static uint64_t test_frame_time;
static int test_frame_fresh;
static int tick_calls;
static int upload_count;
static int enter_count;
static int leave_count;

static uint64_t test_mask_video_frame_time(void)
{
	return test_frame_time;
}

static bool test_mask_image_tick(gs_image_file_ex_t *image, uint64_t elapsed_time_ns)
{
	UNUSED_PARAMETER(image);
	UNUSED_PARAMETER(elapsed_time_ns);
	tick_calls++;
	return test_frame_fresh != 0;
}

static void test_mask_update_texture(gs_image_file_ex_t *image)
{
	UNUSED_PARAMETER(image);
	upload_count++;
}

static void test_mask_enter_graphics(void)
{
	enter_count++;
}

static void test_mask_leave_graphics(void)
{
	leave_count++;
}

/* The included filter also references obs_module_file outside its tick path. */
obs_module_t *obs_current_module(void)
{
	return NULL;
}

const char *obs_module_text(const char *text)
{
	return text;
}

#define obs_get_video_frame_time test_mask_video_frame_time
#define gs_image_file_ex_tick test_mask_image_tick
#define gs_image_file_ex_update_texture test_mask_update_texture
#define obs_enter_graphics test_mask_enter_graphics
#define obs_leave_graphics test_mask_leave_graphics
#include "plugins/obs-filters/mask-filter.c.h"
#undef obs_get_video_frame_time
#undef gs_image_file_ex_tick
#undef gs_image_file_ex_update_texture
#undef obs_enter_graphics
#undef obs_leave_graphics

static void reset_counters(void)
{
	test_frame_time = 0;
	test_frame_fresh = 0;
	tick_calls = 0;
	upload_count = 0;
	enter_count = 0;
	leave_count = 0;
}

/* 60 ticks of 10 ms stay below the one-second file-stat interval, so the tick
 * path never reloads the image; exactly one tick reports a fresh frame. */
static void upload_only_on_a_fresh_frame(void **state)
{
	UNUSED_PARAMETER(state);
	reset_counters();
	struct mask_filter_data filter = {0};
	filter.image.is_animated_gif = true;

	for (int tick = 0; tick < 60; tick++) {
		test_frame_time = (uint64_t)tick * 10000000;
		test_frame_fresh = (tick == 30);
		mask_filter_tick(&filter, 0.01f);
	}

	/* The decoder is consulted on every tick, but only the fresh frame is
	 * uploaded, inside exactly one graphics lock pair. */
	assert_int_equal(tick_calls, 60);
	assert_int_equal(upload_count, 1);
	assert_int_equal(enter_count, 1);
	assert_int_equal(leave_count, 1);
}

/* A still image never enters the animated path: no decoder tick, no upload. */
static void still_image_never_uploads_on_tick(void **state)
{
	UNUSED_PARAMETER(state);
	reset_counters();
	struct mask_filter_data filter = {0};
	filter.image.is_animated_gif = false;

	for (int tick = 0; tick < 60; tick++) {
		test_frame_time = (uint64_t)tick * 10000000;
		mask_filter_tick(&filter, 0.01f);
	}

	assert_int_equal(tick_calls, 0);
	assert_int_equal(upload_count, 0);
	assert_int_equal(enter_count, 0);
	assert_int_equal(leave_count, 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(upload_only_on_a_fresh_frame),
		cmocka_unit_test(still_image_never_uploads_on_tick),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
