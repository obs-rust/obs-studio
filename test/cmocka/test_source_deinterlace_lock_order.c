/* Regression test for obs-rust/obs-studio#6494: enabling deinterlacing
 * (obs_source_set_deinterlace_mode() from disabled to a mode) entered the
 * graphics context and then took the source's async_mutex to drop the
 * previous frame. The graphics thread takes them the other way round:
 * async_tick() holds async_mutex and enters graphics in
 * set_async_texture_size() when a frame's size or format changes. When both
 * ran at once, each thread waited for the other's lock and OBS froze (the UI
 * or an obs-websocket SetInputDeinterlaceMode on one side, a network media
 * source changing size on the other).
 *
 * The test holds the source's async_mutex itself, standing in for the
 * graphics thread inside async_tick(), and enables deinterlacing from a
 * second thread, which then waits for async_mutex. A third thread enters and
 * leaves graphics: it must get through while the setter waits, because the
 * setter must not wait for async_mutex with the graphics context held. On
 * the unfixed code the third thread blocks until the test lets async_mutex
 * go. No real deadlock is built, so a failure ends cleanly.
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

#define SOURCE_ID "test_deinterlace_lock_order_source"

static bool obs_up;

static const char *source_name(void *unused)
{
	(void)unused;
	return "async";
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

static struct obs_source_info async_source = {
	.id = SOURCE_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_ASYNC_VIDEO,
	.get_name = source_name,
	.create = source_create,
	.destroy = source_destroy,
};

struct setter {
	obs_source_t *source;
	volatile bool done;
};

static void *enable_deinterlacing(void *data)
{
	struct setter *s = data;
	obs_source_set_deinterlace_mode(s->source, OBS_DEINTERLACE_MODE_LINEAR);
	os_atomic_set_bool(&s->done, true);
	return NULL;
}

static void *enter_graphics(void *data)
{
	volatile bool *done = data;
	obs_enter_graphics();
	obs_leave_graphics();
	os_atomic_set_bool(done, true);
	return NULL;
}

static void enable_does_not_wait_for_async_mutex_in_graphics(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *source = obs_source_create(SOURCE_ID, "async", NULL, NULL);
	assert_non_null(source);
	assert_int_equal(obs_source_get_deinterlace_mode(source), OBS_DEINTERLACE_MODE_DISABLE);

	/* Where the graphics thread is inside async_tick(). */
	pthread_mutex_lock(&source->async_mutex);

	struct setter s = {source, false};
	pthread_t setter_thread;
	assert_int_equal(pthread_create(&setter_thread, NULL, enable_deinterlacing, &s), 0);
	os_sleep_ms(300);
	/* The setter must be waiting for async_mutex, or the case proves nothing. */
	bool setter_waited = !os_atomic_load_bool(&s.done);

	volatile bool entered = false;
	pthread_t graphics_thread;
	assert_int_equal(pthread_create(&graphics_thread, NULL, enter_graphics, (void *)&entered), 0);
	os_sleep_ms(500);
	bool entered_while_setter_waits = os_atomic_load_bool(&entered);

	pthread_mutex_unlock(&source->async_mutex);
	pthread_join(setter_thread, NULL);
	pthread_join(graphics_thread, NULL);

	fprintf(stderr, "graphics entered while the setter waited for async_mutex: %s\n",
		entered_while_setter_waits ? "yes" : "no");

	enum obs_deinterlace_mode mode = obs_source_get_deinterlace_mode(source);
	obs_source_release(source);
	obs_wait_for_destroy_queue();

	if (!setter_waited) {
		fprintf(stderr, "the setter returned without waiting for async_mutex\n");
		fail();
	}
	if (!entered_while_setter_waits) {
		fprintf(stderr, "obs_source_set_deinterlace_mode held the graphics context while it waited for "
				"async_mutex (lock order inverted against async_tick)\n");
		fail();
	}
	assert_true(os_atomic_load_bool(&s.done));
	assert_true(os_atomic_load_bool(&entered));
	assert_int_equal(mode, OBS_DEINTERLACE_MODE_LINEAR);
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

	obs_register_source(&async_source);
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
		cmocka_unit_test(enable_does_not_wait_for_async_mutex_in_graphics),
	};

	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
