/* Regression test (#7847): obs_reset_video() must also reset the video of
 * private canvases.
 *
 * obs_reset_video() frees every video mix and gives each canvas a new one. It
 * went through the canvases by the links of their name table, which private
 * canvases are not in, so a private canvas kept a pointer to its freed mix and
 * an output on its video kept the freed video_t.
 *
 * A canvas that gets a new mix signals "video_reset". The cases check that
 * signal first, so they fail without reading freed memory.
 *
 * Public API only. Core video needs a graphics module, and libobs needs an X
 * display on Linux, so the cases skip without one (run under xvfb-run).
 */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>

#include <obs.h>

#define OUTPUT_ID "private_canvas_reset_output"
#define FILTER_ID "private_canvas_reset_filter"
#define FLAGS (ACTIVATE | MIX_AUDIO)

static bool obs_up;

#define REQUIRE_OBS()                                                                        \
	do {                                                                                 \
		if (!obs_up) {                                                               \
			fprintf(stderr, "skipped: obs_startup or obs_reset_video failed\n"); \
			skip();                                                              \
		}                                                                            \
	} while (false)

static struct obs_video_info video_info(uint32_t width, uint32_t height)
{
	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 30,
		.fps_den = 1,
		.base_width = width,
		.base_height = height,
		.output_width = width,
		.output_height = height,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	return ovi;
}

static int reset_video(uint32_t width, uint32_t height)
{
	struct obs_video_info ovi = video_info(width, height);
	return obs_reset_video(&ovi);
}

/* Static in each case: a handler of a failed case may still be connected. */
struct watched {
	obs_canvas_t *canvas;
	uint32_t width;
	int resets;
};

static void on_video_reset(void *param, calldata_t *data)
{
	(void)data;
	((struct watched *)param)->resets++;
}

static void watch(struct watched *w, obs_canvas_t *canvas, uint32_t width)
{
	assert_non_null(canvas);
	*w = (struct watched){canvas, width, 0};
	signal_handler_connect(obs_canvas_get_signal_handler(canvas), "video_reset", on_video_reset, w);
}

static void create(struct watched *w, const char *name, bool is_private, uint32_t width)
{
	struct obs_video_info ovi = video_info(width, 32);
	watch(w, is_private ? obs_canvas_create_private(name, &ovi, FLAGS) : obs_canvas_create(name, &ovi, FLAGS),
	      width);
	assert_true(obs_canvas_has_video(w->canvas));
}

/* The canvas was reset once and has a video of its own size. */
static void check_reset(struct watched *w)
{
	assert_int_equal(w->resets, 1);
	video_t *video = obs_canvas_get_video(w->canvas);
	assert_non_null(video);
	assert_int_equal(video_output_get_width(video), w->width);
	assert_int_equal(video_output_get_height(video), 32);
	w->resets = 0;
}

static void drop(struct watched *w)
{
	signal_handler_disconnect(obs_canvas_get_signal_handler(w->canvas), "video_reset", on_video_reset, w);
	obs_canvas_release(w->canvas);
}

static void private_canvases_are_reset(void **state)
{
	(void)state;
	REQUIRE_OBS();

	/* Private canvases before, between and after public ones. */
	static struct watched w[5];
	create(&w[0], "first private", true, 48);
	create(&w[1], "first public", false, 64);
	create(&w[2], "second private", true, 80);
	create(&w[3], "second public", false, 96);
	create(&w[4], "third private", true, 112);

	assert_int_equal(reset_video(128, 72), OBS_VIDEO_SUCCESS);
	for (size_t i = 0; i < 5; i++)
		check_reset(&w[i]);

	/* And once more: the list is still whole. */
	assert_int_equal(reset_video(64, 64), OBS_VIDEO_SUCCESS);
	for (size_t i = 0; i < 5; i++)
		check_reset(&w[i]);

	for (size_t i = 0; i < 5; i++)
		drop(&w[i]);
	obs_wait_for_destroy_queue();
}

static void private_canvas_without_video_stays_without(void **state)
{
	(void)state;
	REQUIRE_OBS();

	static struct watched w;
	watch(&w, obs_canvas_create_private("no video", NULL, FLAGS), 0);
	assert_int_equal(reset_video(128, 72), OBS_VIDEO_SUCCESS);
	assert_int_equal(w.resets, 0);
	assert_false(obs_canvas_has_video(w.canvas));
	drop(&w);
	obs_wait_for_destroy_queue();
}

static void output_follows_its_private_canvas(void **state)
{
	(void)state;
	REQUIRE_OBS();

	static struct watched w;
	create(&w, "private with output", true, 80);
	obs_output_t *output = obs_output_create(OUTPUT_ID, "output", NULL, NULL);
	assert_non_null(output);
	obs_output_set_media(output, obs_canvas_get_video(w.canvas), NULL);
	assert_ptr_equal(obs_output_video(output), obs_canvas_get_video(w.canvas));

	assert_int_equal(reset_video(128, 72), OBS_VIDEO_SUCCESS);
	check_reset(&w);
	/* Pointers first: a stale one is not read. */
	assert_ptr_equal(obs_output_video(output), obs_canvas_get_video(w.canvas));
	assert_int_equal(obs_output_get_width(output), 80);

	obs_output_release(output);
	drop(&w);
	obs_wait_for_destroy_queue();
}

static int reset_in_destroy;

static void reset_on_filter_remove(void *param, calldata_t *data)
{
	(void)param;
	(void)data;
	reset_in_destroy = reset_video(128, 72);
}

/* The canvas has dropped its video and releases its scene, but it is still in
 * the list of canvases. A new video would outlive it, with a pointer to the
 * freed canvas's view. */
static void dying_canvas_gets_no_new_video(void **state)
{
	(void)state;
	REQUIRE_OBS();

	static struct watched w;
	struct obs_video_info ovi = video_info(80, 32);
	watch(&w, obs_canvas_create("dying", &ovi, FLAGS | SCENE_REF), 80);
	obs_scene_t *scene = obs_canvas_scene_create(w.canvas, "scene");
	assert_non_null(scene);
	/* The canvas's destroy takes the filter off, on the calling thread. */
	obs_source_t *source = obs_scene_get_source(scene);
	obs_source_t *filter = obs_source_create_private(FILTER_ID, "filter", NULL);
	assert_non_null(filter);
	obs_source_filter_add(source, filter);
	obs_source_release(filter);
	signal_handler_connect(obs_source_get_signal_handler(source), "filter_remove", reset_on_filter_remove, NULL);
	/* The canvas's own reference is the last one. */
	obs_scene_release(scene);

	reset_in_destroy = -100;
	obs_canvas_release(w.canvas);
	obs_wait_for_destroy_queue();
	assert_int_equal(reset_in_destroy, OBS_VIDEO_SUCCESS);
	assert_int_equal(w.resets, 0);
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

static void *filter_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void output_destroy(void *data)
{
	(void)data;
}

static bool output_start(void *data)
{
	(void)data;
	return false;
}

static void output_stop(void *data, uint64_t ts)
{
	(void)data;
	(void)ts;
}

static void output_video(void *data, struct video_data *frame)
{
	(void)data;
	(void)frame;
}

static int setup(void **state)
{
	(void)state;
	obs_up = obs_startup("en-US", NULL, NULL);
	if (!obs_up) {
		fprintf(stderr, "skipped: obs_startup failed (no display?)\n");
		return 0;
	}
	int ret = reset_video(64, 64);
	if (ret != OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "skipped: obs_reset_video failed: %d\n", ret);
		obs_shutdown();
		obs_up = false;
		return 0;
	}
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
	struct obs_source_info filter = {
		.id = FILTER_ID,
		.type = OBS_SOURCE_TYPE_FILTER,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = output_name,
		.create = filter_create,
		.destroy = output_destroy,
	};
	obs_register_source(&filter);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	if (obs_up) {
		obs_wait_for_destroy_queue();
		obs_shutdown();
	}
	obs_up = false;
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(private_canvases_are_reset),
		cmocka_unit_test(private_canvas_without_video_stays_without),
		cmocka_unit_test(output_follows_its_private_canvas),
		cmocka_unit_test(dying_canvas_gets_no_new_video),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
