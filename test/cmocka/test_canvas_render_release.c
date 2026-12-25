/* Regression test (#7763): the last reference to a canvas can go while the
 * graphics thread renders.
 *
 * The graphics thread holds the list of video mixes during a render, and a
 * canvas that is destroyed takes its mix out of that list. So a canvas must
 * not be destroyed inside a render: the graphics thread would wait for itself.
 * Two ways lead there:
 *  - a scene that is drawn asks its canvas for its size, and that read was the
 *    last to hold the canvas;
 *  - a source gives up the last reference in its video_render.
 *
 * Public API only. Every wait has a limit. A deadlocked graphics thread cannot
 * be stopped, so the test then ends the process with an error.
 *
 * The original C has the same bugs, so the cases skip against
 * libobs-c-reference; OBS_TEST_C_REFERENCE_BUGS=1 runs them there. Core video
 * needs a graphics module and an X display (run under xvfb-run); without them
 * the cases skip.
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE /* dladdr() */
#endif
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <dlfcn.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include <obs.h>
#include <util/platform.h>
#include <util/threading.h>

#define PROBE_ID "canvas_render_release_probe"
#define FLAGS (ACTIVATE | MIX_AUDIO)
#define SIZE_ROUNDS 300
#define LIMIT_MS 20000

static bool obs_up;

static bool c_reference(void)
{
	Dl_info info;
	return dladdr((void *)obs_startup, &info) && info.dli_fname && strstr(info.dli_fname, "c-reference");
}

#define REQUIRE_FIXED_OBS()                                                                  \
	do {                                                                                 \
		if (!obs_up) {                                                               \
			fprintf(stderr, "skipped: obs_startup or obs_reset_video failed\n"); \
			skip();                                                              \
		}                                                                            \
		if (c_reference() && !getenv("OBS_TEST_C_REFERENCE_BUGS")) {                 \
			fprintf(stderr, "skipped: the C reference has this bug\n");          \
			skip();                                                              \
		}                                                                            \
	} while (false)

/* ------------------------------------------------------------------------- */
/* A source that runs one step inside a render. */

struct step {
	void (*run)(void *param);
	void *param;
};

static pthread_mutex_t step_mutex = PTHREAD_MUTEX_INITIALIZER;
static struct step next_step;
static os_event_t *step_done;

static void probe_render(void *data, gs_effect_t *effect)
{
	(void)data;
	(void)effect;
	pthread_mutex_lock(&step_mutex);
	struct step step = next_step;
	next_step = (struct step){0};
	pthread_mutex_unlock(&step_mutex);
	if (step.run) {
		step.run(step.param);
		os_event_signal(step_done);
	}
}

static void in_next_render(void (*run)(void *param), void *param)
{
	pthread_mutex_lock(&step_mutex);
	next_step = (struct step){run, param};
	pthread_mutex_unlock(&step_mutex);
}

static void wait_or_die(os_event_t *event, const char *what)
{
	if (os_event_timedwait(event, LIMIT_MS) == 0)
		return;
	fprintf(stderr, "FAILED: %s after %d ms: the graphics thread is stuck\n", what, LIMIT_MS);
	fflush(NULL);
	_exit(1);
}

static const char *probe_name(void *unused)
{
	(void)unused;
	return "probe";
}

static void *probe_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void probe_destroy(void *data)
{
	(void)data;
}

static uint32_t probe_size(void *data)
{
	(void)data;
	return 16;
}

/* ------------------------------------------------------------------------- */

struct destroyed {
	pthread_t graphics;
	volatile long count;
	volatile long in_render;
};

static void on_destroy(void *param, calldata_t *data)
{
	(void)data;
	struct destroyed *d = param;
	if (pthread_equal(pthread_self(), d->graphics))
		os_atomic_inc_long(&d->in_render);
	os_atomic_inc_long(&d->count);
}

static void note_thread(void *param)
{
	((struct destroyed *)param)->graphics = pthread_self();
}

/* Puts the probe on the main canvas and learns the graphics thread. */
static obs_source_t *show_probe(struct destroyed *d)
{
	obs_source_t *probe = obs_source_create_private(PROBE_ID, "probe", NULL);
	assert_non_null(probe);
	obs_set_output_source(0, probe);
	in_next_render(note_thread, d);
	wait_or_die(step_done, "no render");
	return probe;
}

static void hide_probe(obs_source_t *probe)
{
	obs_set_output_source(0, NULL);
	obs_source_release(probe);
	obs_wait_for_destroy_queue();
}

struct size_round {
	obs_source_t *scene;
	struct destroyed *destroyed;
	long before;
	os_event_t *reading;
};

static void read_size_until_destroyed(void *param)
{
	struct size_round *r = param;
	uint64_t deadline = os_gettime_ns() + 5000000000ULL;
	os_event_signal(r->reading);
	while (os_atomic_load_long(&r->destroyed->count) == r->before && os_gettime_ns() < deadline)
		(void)obs_source_get_width(r->scene);
}

/* The canvases have no video, so a destroy in the render does not hang and the
 * test can count them. */
static void size_read_in_a_render(void **state)
{
	(void)state;
	REQUIRE_FIXED_OBS();

	static struct destroyed d;
	obs_source_t *probe = show_probe(&d);
	struct size_round r = {.destroyed = &d};
	assert_int_equal(os_event_init(&r.reading, OS_EVENT_TYPE_AUTO), 0);

	for (int i = 0; i < SIZE_ROUNDS; i++) {
		obs_canvas_t *canvas = obs_canvas_create_private("sized", NULL, FLAGS);
		assert_non_null(canvas);
		signal_handler_connect(obs_canvas_get_signal_handler(canvas), "destroy", on_destroy, &d);
		obs_scene_t *scene = obs_canvas_scene_create(canvas, "scene");
		assert_non_null(scene);
		r.scene = obs_source_get_ref(obs_scene_get_source(scene));
		r.before = os_atomic_load_long(&d.count);

		in_next_render(read_size_until_destroyed, &r);
		wait_or_die(r.reading, "no size read");
		obs_canvas_release(canvas);
		wait_or_die(step_done, "the size read did not return");

		obs_source_release(r.scene);
		obs_scene_release(scene);
	}
	os_event_destroy(r.reading);
	hide_probe(probe);

	assert_int_equal(d.count, SIZE_ROUNDS);
	assert_int_equal(d.in_render, 0);
}

static void release_canvas(void *param)
{
	obs_canvas_release(param);
}

static obs_canvas_t *canvas_with_video(struct destroyed *d)
{
	struct obs_video_info ovi;
	assert_true(obs_get_video_info(&ovi));
	obs_canvas_t *canvas = obs_canvas_create("with video", &ovi, FLAGS);
	assert_non_null(canvas);
	assert_true(obs_canvas_has_video(canvas));
	signal_handler_connect(obs_canvas_get_signal_handler(canvas), "destroy", on_destroy, d);
	return canvas;
}

/* A source on the main canvas gives up the last reference to another one. */
static void last_release_in_a_render(void **state)
{
	(void)state;
	REQUIRE_FIXED_OBS();

	static struct destroyed d;
	obs_source_t *probe = show_probe(&d);
	obs_canvas_t *canvas = canvas_with_video(&d);

	in_next_render(release_canvas, canvas);
	wait_or_die(step_done, "obs_canvas_release() did not return");
	obs_wait_for_destroy_queue();
	hide_probe(probe);

	assert_int_equal(d.count, 1);
}

/* A source gives up the last reference to the canvas it is drawn on. */
static void last_release_in_its_own_render(void **state)
{
	(void)state;
	REQUIRE_FIXED_OBS();

	static struct destroyed d;
	obs_canvas_t *canvas = canvas_with_video(&d);
	obs_scene_t *scene = obs_canvas_scene_create(canvas, "scene");
	assert_non_null(scene);
	obs_source_t *probe = obs_source_create_private(PROBE_ID, "probe", NULL);
	assert_non_null(probe);
	assert_non_null(obs_scene_add(scene, probe));
	obs_canvas_set_channel(canvas, 0, obs_scene_get_source(scene));

	in_next_render(release_canvas, canvas);
	wait_or_die(step_done, "obs_canvas_release() did not return");
	obs_wait_for_destroy_queue();
	obs_source_release(probe);
	obs_scene_release(scene);
	obs_wait_for_destroy_queue();

	assert_int_equal(d.count, 1);
}

static int setup(void **state)
{
	(void)state;
	obs_up = obs_startup("en-US", NULL, NULL);
	if (!obs_up) {
		fprintf(stderr, "skipped: obs_startup failed (no display?)\n");
		return 0;
	}
	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 240,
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
	struct obs_source_info info = {
		.id = PROBE_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO | OBS_SOURCE_CUSTOM_DRAW,
		.get_name = probe_name,
		.create = probe_create,
		.destroy = probe_destroy,
		.get_width = probe_size,
		.get_height = probe_size,
		.video_render = probe_render,
	};
	obs_register_source(&info);
	return os_event_init(&step_done, OS_EVENT_TYPE_AUTO);
}

static int teardown(void **state)
{
	(void)state;
	if (obs_up) {
		obs_wait_for_destroy_queue();
		obs_shutdown();
		os_event_destroy(step_done);
	}
	obs_up = false;
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(size_read_in_a_render),
		cmocka_unit_test(last_release_in_a_render),
		cmocka_unit_test(last_release_in_its_own_render),
	};
	cmocka_set_test_filter(getenv("OBS_TEST_CASE"));
	return cmocka_run_group_tests(tests, setup, teardown);
}
