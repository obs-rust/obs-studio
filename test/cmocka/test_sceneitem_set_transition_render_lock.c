/* Regression test for obs-rust/obs-studio#6509: obs_sceneitem_set_transition()
 * released an item's old show/hide transition and stored the new one without
 * the parent scene's video lock. The render thread holds that lock in
 * scene_video_render() while render_item() reads item->show_transition and
 * item->hide_transition, so replacing a transition from the UI, a plugin or a
 * script while the item was being drawn could free the transition the render
 * thread was about to use.
 *
 * The test parks the render thread inside the item source's own video_render
 * (so inside scene_video_render(), the scene's video lock held) and replaces
 * the item's hide transition from another thread. The setter must wait for
 * the render to finish; on the unfixed code it returns at once.
 *
 * Rendering needs core video, so the test is built on Linux only and runs
 * under xvfb-run; without a display the case skips. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>

#include <obs.h>
#include <util/platform.h>
#include <util/threading.h>

#define BOX_ID "test_set_transition_render_lock_box"
#define FADE_ID "test_set_transition_render_lock_fade"

static bool obs_up;

static volatile bool park_armed;
static os_event_t *parked;
static os_event_t *resume;

static const char *box_name(void *unused)
{
	(void)unused;
	return "box";
}

static void *box_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void box_destroy(void *data)
{
	(void)data;
}

static uint32_t box_size(void *data)
{
	(void)data;
	return 64;
}

/* Runs on the render thread inside the scene's render, its video lock held. */
static void box_render(void *data, gs_effect_t *effect)
{
	(void)data;
	(void)effect;
	if (!os_atomic_set_bool(&park_armed, false))
		return;
	os_event_signal(parked);
	/* Bounded, so a broken fix cannot hang the render thread forever. */
	os_event_timedwait(resume, 5000);
}

static const char *fade_name(void *unused)
{
	(void)unused;
	return "fade";
}

static void *fade_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void fade_destroy(void *data)
{
	(void)data;
}

static void fade_render(void *data, gs_effect_t *effect)
{
	(void)effect;
	obs_transition_video_render(data, NULL);
}

static float mix_a(void *data, float t)
{
	(void)data;
	return 1.0f - t;
}

static float mix_b(void *data, float t)
{
	(void)data;
	return t;
}

static bool fade_audio_render(void *data, uint64_t *ts_out, struct obs_source_audio_mix *audio, uint32_t mixers,
			      size_t channels, size_t sample_rate)
{
	return obs_transition_audio_render(data, ts_out, audio, mixers, channels, sample_rate, mix_a, mix_b);
}

static void register_sources(void)
{
	struct obs_source_info box = {
		.id = BOX_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = box_name,
		.create = box_create,
		.destroy = box_destroy,
		.get_width = box_size,
		.get_height = box_size,
		.video_render = box_render,
	};
	obs_register_source(&box);

	struct obs_source_info fade = {
		.id = FADE_ID,
		.type = OBS_SOURCE_TYPE_TRANSITION,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = fade_name,
		.create = fade_create,
		.destroy = fade_destroy,
		.video_render = fade_render,
		.audio_render = fade_audio_render,
	};
	obs_register_source(&fade);
}

struct setter {
	obs_sceneitem_t *item;
	obs_source_t *transition;
	volatile bool done;
};

static void *set_hide_transition(void *data)
{
	struct setter *s = data;
	obs_sceneitem_set_transition(s->item, false, s->transition);
	os_atomic_set_bool(&s->done, true);
	return NULL;
}

static void setter_waits_for_render(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_scene_t *scene = obs_scene_create("program");
	obs_source_t *box = obs_source_create(BOX_ID, "box", NULL, NULL);
	obs_source_t *old_hide = obs_source_create_private(FADE_ID, "old hide", NULL);
	obs_source_t *new_hide = obs_source_create_private(FADE_ID, "new hide", NULL);
	assert_non_null(scene);
	assert_non_null(box);
	assert_non_null(old_hide);
	assert_non_null(new_hide);

	obs_sceneitem_t *item = obs_scene_add(scene, box);
	assert_non_null(item);
	obs_sceneitem_set_transition(item, false, old_hide);
	obs_set_output_source(0, obs_scene_get_source(scene));

	assert_int_equal(os_event_init(&parked, OS_EVENT_TYPE_AUTO), 0);
	assert_int_equal(os_event_init(&resume, OS_EVENT_TYPE_MANUAL), 0);
	os_atomic_set_bool(&park_armed, true);
	if (os_event_timedwait(parked, 5000) != 0) {
		fprintf(stderr, "the render thread never drew the item\n");
		fail();
	}

	/* The render thread is now inside scene_video_render(), video lock held. */
	struct setter s = {item, new_hide, false};
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, set_hide_transition, &s), 0);
	os_sleep_ms(500);
	bool returned_during_render = os_atomic_load_bool(&s.done);

	os_event_signal(resume);
	pthread_join(thread, NULL);
	bool returned_after = os_atomic_load_bool(&s.done);

	fprintf(stderr, "setter returned while the item was being rendered: %s\n",
		returned_during_render ? "yes" : "no");

	obs_set_output_source(0, NULL);
	obs_source_remove(obs_scene_get_source(scene));
	obs_scene_release(scene);
	obs_source_release(old_hide);
	obs_source_release(new_hide);
	obs_source_release(box);
	obs_wait_for_destroy_queue();
	os_event_destroy(parked);
	os_event_destroy(resume);

	if (returned_during_render) {
		fprintf(stderr, "obs_sceneitem_set_transition replaced the hide transition while the render thread "
				"held the scene's video lock\n");
		fail();
	}
	assert_true(returned_after);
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

	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	if (!obs_reset_audio(&oai)) {
		fprintf(stderr, "skipped: obs_reset_audio failed\n");
		obs_shutdown();
		obs_up = false;
		return 0;
	}

	register_sources();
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
		cmocka_unit_test(setter_waits_for_render),
	};

	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
