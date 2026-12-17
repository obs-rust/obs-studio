/* Regression test (#6487): a raw output holding a view's video_t must have its
 * video pointer cleared when obs_view_remove() frees that view's mix, instead
 * of keeping a dangling pointer that crashes obs_output_get_width() or
 * obs_output_start() after stopping a non-Program Virtual Camera. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>

#include <obs.h>
#include <util/platform.h>
#include <util/threading.h>

#define RAW_VIEW_OUTPUT_ID "test_view_remove_raw_output"
#define TIMEOUT_MS 5000

static int obs_up;
static volatile long raw_frames;

struct raw_view_output {
	obs_output_t *output;
};

static const char *raw_view_output_name(void *unused)
{
	(void)unused;
	return "raw view output";
}

static void *raw_view_output_create(obs_data_t *settings, obs_output_t *output)
{
	(void)settings;
	struct raw_view_output *ro = bzalloc(sizeof(*ro));
	ro->output = output;
	return ro;
}

static void raw_view_output_destroy(void *data)
{
	bfree(data);
}

static bool raw_view_output_start(void *data)
{
	struct raw_view_output *ro = data;
	if (!obs_output_can_begin_data_capture(ro->output, 0))
		return false;
	return obs_output_begin_data_capture(ro->output, 0);
}

static void raw_view_output_stop(void *data, uint64_t ts)
{
	(void)ts;
	struct raw_view_output *ro = data;
	obs_output_end_data_capture(ro->output);
}

static void raw_view_output_video(void *data, struct video_data *frame)
{
	(void)data;
	(void)frame;
	os_atomic_inc_long(&raw_frames);
}

static void register_raw_view_output(void)
{
	struct obs_output_info info = {
		.id = RAW_VIEW_OUTPUT_ID,
		.flags = OBS_OUTPUT_VIDEO,
		.get_name = raw_view_output_name,
		.create = raw_view_output_create,
		.destroy = raw_view_output_destroy,
		.start = raw_view_output_start,
		.stop = raw_view_output_stop,
		.raw_video = raw_view_output_video,
	};
	obs_register_output(&info);
}

static int reset_video_64(void)
{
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
	return obs_reset_video(&ovi);
}

static void view_remove_clears_raw_output_video(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	if (reset_video_64() != OBS_VIDEO_SUCCESS)
		skip();

	obs_view_t *view = obs_view_create();
	assert_non_null(view);
	video_t *view_video = obs_view_add(view);
	assert_non_null(view_video);

	video_t *main_video = obs_get_video();
	assert_non_null(main_video);

	obs_output_t *view_out = obs_output_create(RAW_VIEW_OUTPUT_ID, "vcam view output", NULL, NULL);
	obs_output_t *main_out = obs_output_create(RAW_VIEW_OUTPUT_ID, "main output", NULL, NULL);
	assert_non_null(view_out);
	assert_non_null(main_out);

	obs_output_set_media(view_out, view_video, NULL);
	obs_output_set_media(main_out, main_video, NULL);

	os_atomic_set_long(&raw_frames, 0);
	assert_true(obs_output_start(view_out));
	uint64_t deadline = os_gettime_ns() + (uint64_t)TIMEOUT_MS * 1000000ULL;
	while (os_atomic_load_long(&raw_frames) < 3 && os_gettime_ns() < deadline)
		os_sleep_ms(5);
	assert_true(os_atomic_load_long(&raw_frames) >= 3);

	obs_output_force_stop(view_out);
	deadline = os_gettime_ns() + (uint64_t)TIMEOUT_MS * 1000000ULL;
	while (obs_output_active(view_out) && os_gettime_ns() < deadline)
		os_sleep_ms(5);
	assert_false(obs_output_active(view_out));

	obs_view_remove(view);
	obs_view_destroy(view);

	/* Poll pointer identity without dereferencing a possibly freed video_t. */
	deadline = os_gettime_ns() + (uint64_t)TIMEOUT_MS * 1000000ULL;
	while (obs_output_video(view_out) != NULL && os_gettime_ns() < deadline)
		os_sleep_ms(5);

	if (obs_output_video(view_out) != NULL) {
		fprintf(stderr, "after obs_view_remove(): output still holds freed video_t %p\n",
			(void *)obs_output_video(view_out));
		obs_output_release(view_out);
		obs_output_release(main_out);
		fail();
	}

	/* Safe queries & restart refusal once detached. */
	assert_int_equal(obs_output_get_width(view_out), 0);
	assert_int_equal(obs_output_get_height(view_out), 0);
	assert_false(obs_output_start(view_out));

	/* Main canvas output must remain attached to main_video. */
	assert_ptr_equal(obs_output_video(main_out), main_video);
	assert_int_equal(obs_output_get_width(main_out), 64);
	assert_int_equal(obs_output_get_height(main_out), 64);

	obs_output_release(view_out);
	obs_output_release(main_out);
}

/* #7015: the graphics thread used to clear output->video when it freed the
 * removed view's mix, a write that raced obs_output_video() and the size
 * getters on the caller's thread. obs_view_remove() now detaches the outputs
 * itself, so the output is detached when it returns. The graphics thread is
 * parked in a tick callback across the call, so it cannot do the detach. */
static volatile bool park_armed;
static os_event_t *video_parked;
static os_event_t *video_resume;

static void park_tick(void *param, float seconds)
{
	(void)param;
	(void)seconds;
	if (!os_atomic_exchange_bool(&park_armed, false))
		return;
	os_event_signal(video_parked);
	os_event_timedwait(video_resume, 20000);
}

static void view_remove_detaches_before_it_returns(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	if (reset_video_64() != OBS_VIDEO_SUCCESS)
		skip();

	obs_view_t *view = obs_view_create();
	assert_non_null(view);
	video_t *view_video = obs_view_add(view);
	assert_non_null(view_video);

	obs_output_t *out = obs_output_create(RAW_VIEW_OUTPUT_ID, "parked view output", NULL, NULL);
	assert_non_null(out);
	obs_output_set_media(out, view_video, NULL);
	assert_ptr_equal(obs_output_video(out), view_video);

	os_atomic_set_bool(&park_armed, true);
	if (os_event_timedwait(video_parked, TIMEOUT_MS) != 0) {
		os_atomic_set_bool(&park_armed, false);
		obs_view_remove(view);
		obs_view_destroy(view);
		obs_output_release(out);
		fail_msg("the graphics thread did not reach its tick");
	}

	obs_view_remove(view);
	video_t *left = obs_output_video(out);
	os_event_signal(video_resume);

	obs_view_destroy(view);
	obs_output_release(out);

	if (left != NULL)
		fail_msg("obs_view_remove() returned with the output still on the view's video_t %p", (void *)left);
}

static int group_setup(void **state)
{
	(void)state;
	obs_up = obs_startup("en-US", NULL, NULL);
	if (!obs_up)
		return 0;
	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	if (!obs_reset_audio(&oai)) {
		fprintf(stderr, "obs_reset_audio failed\n");
		return -1;
	}
	register_raw_view_output();
	if (os_event_init(&video_parked, OS_EVENT_TYPE_AUTO) != 0 ||
	    os_event_init(&video_resume, OS_EVENT_TYPE_AUTO) != 0)
		return -1;
	obs_add_tick_callback(park_tick, NULL);
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (obs_up) {
		obs_remove_tick_callback(park_tick, NULL);
		obs_shutdown();
	}
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(view_remove_clears_raw_output_video),
		cmocka_unit_test(view_remove_detaches_before_it_returns),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
