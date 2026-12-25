/* Regression test for obs-rust/obs-studio#7783: obs_sceneitem_do_transition()
 * and the scene duplicate read an item's show or hide transition with no lock
 * and no reference, and then go on using it. Another thread that replaces or
 * clears the transition with obs_sceneitem_set_transition() can release its
 * last reference, and the destruction thread frees it under them.
 *
 * Each case stops the user of the transition inside a plugin callback:
 *
 *   - obs_sceneitem_set_visible() (through obs_sceneitem_do_transition()) in
 *     the transition's transition_start, inside obs_transition_start();
 *   - obs_scene_duplicate() in the create of the transition's copy, inside
 *     obs_source_duplicate().
 *
 * Then the main thread clears the item's transition, whose only reference is
 * the item's. The transition must not be destroyed before the stopped thread
 * is done with it. If it is, the test lets the destruction finish, so
 * AddressSanitizer reports the use-after-free on every run.
 *
 * The C reference keeps the original's unreferenced read (an intentional
 * difference, in rust/README.md), so the cases are skipped there.
 *
 * Transitions need core video, so the test is built on Linux only and runs
 * under xvfb-run; without a display the cases skip. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <obs-internal.h>
#include <obs-scene.h>
#include <util/platform.h>
#include <util/threading.h>

#define BOX_ID "test_sceneitem_transition_ref_box"
#define FADE_ID "test_sceneitem_transition_ref_fade"

/* How long the destruction may take to show up. Without the reference it
 * needs microseconds. */
#define BLOCKED_MS 300
/* Something that must happen: only a hang takes this long. */
#define HANG_MS 30000

static bool obs_up;
static bool c_reference;

/* The next transition_start of the watched transition stops its thread. */
static volatile bool start_armed;
/* The next create of a transition (the copy) stops its thread. */
static volatile bool create_armed;
static os_event_t *gate_reached;
static os_event_t *gate_open;

/* The transition under test was destroyed. */
static obs_source_t *volatile watched;
static os_event_t *destroyed;

/* A source destroyed after it, on the same queue: then it is freed too. */
static obs_source_t *volatile marker;
static os_event_t *marker_destroyed;

static void stop_here(void)
{
	os_event_signal(gate_reached);
	os_event_wait(gate_open);
}

static const char *test_name(void *unused)
{
	(void)unused;
	return "sceneitem transition ref";
}

static void *box_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void box_destroy(void *data)
{
	if (data == marker)
		os_event_signal(marker_destroyed);
}

static uint32_t box_size(void *data)
{
	(void)data;
	return 64;
}

static void *fade_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	if (os_atomic_set_bool(&create_armed, false))
		stop_here();
	return source;
}

static void fade_destroy(void *data)
{
	if (data == watched)
		os_event_signal(destroyed);
}

static void fade_start(void *data)
{
	if (data == watched && os_atomic_set_bool(&start_armed, false))
		stop_here();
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

/* Required of a transition. */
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
		.get_name = test_name,
		.create = box_create,
		.destroy = box_destroy,
		.get_width = box_size,
		.get_height = box_size,
	};
	obs_register_source(&box);

	struct obs_source_info fade = {
		.id = FADE_ID,
		.type = OBS_SOURCE_TYPE_TRANSITION,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = test_name,
		.create = fade_create,
		.destroy = fade_destroy,
		.video_render = fade_render,
		.audio_render = fade_audio_render,
		.transition_start = fade_start,
	};
	obs_register_source(&fade);
}

/* ------------------------------------------------------------------------- */

enum user {
	SET_VISIBLE,
	DUPLICATE,
};

struct user_thread {
	enum user user;
	obs_scene_t *scene;
	obs_sceneitem_t *item;
	bool show;
	obs_scene_t *copy;
};

static void *run_user(void *data)
{
	struct user_thread *u = data;
	if (u->user == SET_VISIBLE)
		obs_sceneitem_set_visible(u->item, u->show);
	else
		u->copy = obs_scene_duplicate(u->scene, "copy", OBS_SCENE_DUP_REFS);
	return NULL;
}

static void transition_outlives_its_user(enum user user, bool show)
{
	if (!obs_up || c_reference)
		skip();

	obs_scene_t *scene = obs_scene_create("program");
	obs_source_t *box = obs_source_create(BOX_ID, "box", NULL, NULL);
	obs_source_t *fade = obs_source_create_private(FADE_ID, "fade", NULL);
	assert_non_null(scene);
	assert_non_null(box);
	assert_non_null(fade);

	os_event_reset(gate_reached);
	os_event_reset(gate_open);
	os_event_reset(destroyed);
	os_event_reset(marker_destroyed);
	obs_sceneitem_t *item = obs_scene_add(scene, box);
	assert_non_null(item);
	/* A show transition starts when a hidden item is shown. */
	if (user == SET_VISIBLE && show)
		obs_sceneitem_set_visible(item, false);
	obs_sceneitem_set_transition(item, show, fade);
	/* Longer than the test: it must not end while its user is stopped. */
	obs_sceneitem_set_transition_duration(item, show, 10 * HANG_MS);
	/* The item has the only reference now. */
	watched = fade;
	obs_source_release(fade);

	struct user_thread u = {user, scene, item, show, NULL};
	if (user == SET_VISIBLE)
		os_atomic_set_bool(&start_armed, true);
	else
		os_atomic_set_bool(&create_armed, true);
	pthread_t thread;
	if (pthread_create(&thread, NULL, run_user, &u) != 0)
		abort();
	const bool stopped = os_event_timedwait(gate_reached, HANG_MS) == 0;

	bool destroyed_under_user = false;
	if (stopped) {
		obs_sceneitem_set_transition(item, show, NULL);
		destroyed_under_user = os_event_timedwait(destroyed, BLOCKED_MS) == 0;
		if (destroyed_under_user) {
			/* Freed now, with its user still at it. */
			obs_source_t *source = obs_source_create_private(BOX_ID, "marker", NULL);
			marker = source;
			obs_source_release(source);
			os_event_timedwait(marker_destroyed, HANG_MS);
			marker = NULL;
		}
	}
	os_atomic_set_bool(&start_armed, false);
	os_atomic_set_bool(&create_armed, false);
	os_event_signal(gate_open);
	pthread_join(thread, NULL);
	/* The user did release it. */
	const bool destroyed_after = stopped && os_event_timedwait(destroyed, HANG_MS) == 0;

	watched = NULL;
	if (u.copy) {
		obs_source_remove(obs_scene_get_source(u.copy));
		obs_scene_release(u.copy);
	}
	obs_source_remove(obs_scene_get_source(scene));
	obs_scene_release(scene);
	obs_source_release(box);
	while (obs_wait_for_destroy_queue())
		;

	assert_true(stopped);
	if (destroyed_under_user)
		fprintf(stderr, "the %s transition was destroyed while %s was using it\n", show ? "show" : "hide",
			user == SET_VISIBLE ? "obs_sceneitem_set_visible()" : "obs_scene_duplicate()");
	assert_false(destroyed_under_user);
	assert_true(destroyed_after);
	if (user == DUPLICATE)
		assert_non_null(u.copy);
}

static void show_transition_outlives_set_visible(void **state)
{
	(void)state;
	transition_outlives_its_user(SET_VISIBLE, true);
}

static void hide_transition_outlives_set_visible(void **state)
{
	(void)state;
	transition_outlives_its_user(SET_VISIBLE, false);
}

static void show_transition_outlives_scene_duplicate(void **state)
{
	(void)state;
	transition_outlives_its_user(DUPLICATE, true);
}

static void hide_transition_outlives_scene_duplicate(void **state)
{
	(void)state;
	transition_outlives_its_user(DUPLICATE, false);
}

/* ------------------------------------------------------------------------- */

static int group_setup(void **state)
{
	(void)state;
	const char *path = getenv("LD_LIBRARY_PATH");
	c_reference = path && strstr(path, "libobs-c-reference");
	if (c_reference) {
		fprintf(stderr, "skipped: libobs-c-reference keeps the original's unreferenced read\n");
		return 0;
	}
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
		fprintf(stderr, "skipped: no core video (obs_reset_video: %d)\n", ret);
		obs_shutdown();
		obs_up = false;
		return 0;
	}

	if (os_event_init(&gate_reached, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&gate_open, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&destroyed, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&marker_destroyed, OS_EVENT_TYPE_MANUAL) != 0)
		return -1;
	register_sources();
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (obs_up) {
		obs_shutdown();
		os_event_destroy(gate_reached);
		os_event_destroy(gate_open);
		os_event_destroy(destroyed);
		os_event_destroy(marker_destroyed);
	}
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(show_transition_outlives_set_visible),
		cmocka_unit_test(hide_transition_outlives_set_visible),
		cmocka_unit_test(show_transition_outlives_scene_duplicate),
		cmocka_unit_test(hide_transition_outlives_scene_duplicate),
	};

	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
