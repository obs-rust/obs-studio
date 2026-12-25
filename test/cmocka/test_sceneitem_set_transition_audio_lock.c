/* Regression test for obs-rust/obs-studio#7772: obs_sceneitem_set_transition()
 * replaced an item's show or hide transition under the parent scene's video
 * lock only. The audio thread reads the same pointer in scene_audio_render()
 * under the scene's audio lock and goes on using the transition, so the
 * setter could release the last reference and the destruction thread could
 * free the transition under it.
 *
 * The cases use OBS's own audio thread. A transition that already ran when the
 * audio tick began cannot go away: the tick holds a reference to each source
 * of its render order. One that starts during the tick is not in that order,
 * so nothing but the item holds it:
 *
 *   1. A composite source of the scene stops the audio thread in its own
 *      audio_render, after the render order was built and before the scene is
 *      rendered.
 *   2. The item's transition starts, and the item's actions_mutex is taken (as
 *      obs_sceneitem_set_visibility() does, for as long as the source's
 *      deactivation takes). The audio thread goes on.
 *   3. The scene's audio walk reads the transition and stops at the
 *      actions_mutex, in apply_scene_item_volume(), its audio lock held.
 *   4. Another thread clears or replaces the transition, whose only reference
 *      is the item's. It must not be destroyed before the walk is done. If it
 *      is, the test lets the destruction finish, so AddressSanitizer reports
 *      the use-after-free of the walk on every run.
 *
 * The C reference keeps the original's lock (an intentional difference, in
 * rust/README.md), so the cases are skipped there.
 *
 * Core audio only mixes a scene with core video up, so the test is built on
 * Linux only and runs under xvfb-run; without a display the cases skip. */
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

#define BOX_ID "test_set_transition_audio_lock_box"
#define GATE_ID "test_set_transition_audio_lock_gate"
#define FADE_ID "test_set_transition_audio_lock_fade"

/* How long the setter may try to get past the held audio walk. Without the
 * lock it needs microseconds. */
#define BLOCKED_MS 300
/* How long the scene's audio lock must stay taken to say that the walk stands
 * at the actions_mutex. If the audio thread is slower than this, the case can
 * miss the bug, but it cannot fail without it. */
#define WALK_HELD_MS 100
/* Something that must happen: only a hang takes this long. */
#define HANG_MS 30000

static bool obs_up;
static bool c_reference;

/* The gate source: the next audio_render stops the audio thread. */
static volatile bool gate_armed;
static os_event_t *gate_reached;
static os_event_t *gate_open;

/* The transition under test was destroyed. */
static obs_source_t *volatile watched;
static os_event_t *destroyed;

/* A source destroyed after it, on the same queue: then it is freed too.
 * obs_wait_for_destroy_queue() also waits for the audio thread, which the
 * test holds. */
static obs_source_t *volatile marker;
static os_event_t *marker_destroyed;

static const char *test_name(void *unused)
{
	(void)unused;
	return "set transition audio lock";
}

static void *test_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void test_destroy(void *data)
{
	if (data == marker)
		os_event_signal(marker_destroyed);
}

static uint32_t box_size(void *data)
{
	(void)data;
	return 64;
}

/* The audio thread, in the tick's render order before the scene. Its audio
 * starts at the tick, so the scene is not silent and walks its items to mix. */
static bool gate_audio_render(void *data, uint64_t *ts_out, struct obs_source_audio_mix *audio, uint32_t mixers,
			      size_t channels, size_t sample_rate)
{
	(void)data;
	(void)audio;
	(void)mixers;
	(void)channels;
	(void)sample_rate;
	if (os_atomic_set_bool(&gate_armed, false)) {
		os_event_signal(gate_reached);
		os_event_wait(gate_open);
	}
	*ts_out = os_gettime_ns();
	return true;
}

static void fade_destroy(void *data)
{
	if (data == watched)
		os_event_signal(destroyed);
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
		.get_name = test_name,
		.create = test_create,
		.destroy = test_destroy,
		.get_width = box_size,
		.get_height = box_size,
	};
	obs_register_source(&box);

	struct obs_source_info gate = {
		.id = GATE_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_COMPOSITE,
		.get_name = test_name,
		.create = test_create,
		.destroy = test_destroy,
		.audio_render = gate_audio_render,
	};
	obs_register_source(&gate);

	struct obs_source_info fade = {
		.id = FADE_ID,
		.type = OBS_SOURCE_TYPE_TRANSITION,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = test_name,
		.create = test_create,
		.destroy = fade_destroy,
		.video_render = fade_render,
		.audio_render = fade_audio_render,
	};
	obs_register_source(&fade);
}

/* ------------------------------------------------------------------------- */

struct setter {
	obs_sceneitem_t *item;
	bool show;
	obs_source_t *transition;
	os_event_t *returned;
};

static void *run_setter(void *data)
{
	struct setter *s = data;
	obs_sceneitem_set_transition(s->item, s->show, s->transition);
	os_event_signal(s->returned);
	return NULL;
}

/* Whether another thread keeps the audio lock for WALK_HELD_MS. */
static bool wait_for_held_walk(obs_scene_t *scene)
{
	const uint64_t deadline = os_gettime_ns() + HANG_MS * 1000000ULL;
	uint64_t held_since = 0;
	for (;;) {
		const uint64_t now = os_gettime_ns();
		if (pthread_mutex_trylock(&scene->audio_mutex) == 0) {
			pthread_mutex_unlock(&scene->audio_mutex);
			held_since = 0;
		} else if (!held_since) {
			held_since = now;
		} else if (now - held_since >= WALK_HELD_MS * 1000000ULL) {
			return true;
		}
		if (now >= deadline)
			return false;
		os_sleep_ms(1);
	}
}

/* Whether a tick mixed the scene. A silent scene (the first tick, before the
 * gate's item is shown) stops at the actions_mutex too, but in a walk that
 * does not use the transitions. */
static bool wait_for_scene_audio(obs_scene_t *scene)
{
	const uint64_t deadline = os_gettime_ns() + HANG_MS * 1000000ULL;
	while (!obs_source_get_audio_timestamp(obs_scene_get_source(scene))) {
		if (os_gettime_ns() >= deadline)
			return false;
		os_sleep_ms(1);
	}
	return true;
}

static void transition_outlives_the_audio_walk(bool show, bool replace)
{
	if (!obs_up || c_reference)
		skip();

	obs_scene_t *scene = obs_scene_create("program");
	obs_source_t *gate = obs_source_create(GATE_ID, "gate", NULL, NULL);
	obs_source_t *box = obs_source_create(BOX_ID, "box", NULL, NULL);
	obs_source_t *old = obs_source_create_private(FADE_ID, "old", NULL);
	obs_source_t *new = replace ? obs_source_create_private(FADE_ID, "new", NULL) : NULL;
	assert_non_null(scene);
	assert_non_null(gate);
	assert_non_null(box);
	assert_non_null(old);

	os_event_reset(gate_reached);
	os_event_reset(gate_open);
	os_event_reset(destroyed);
	os_event_reset(marker_destroyed);
	assert_non_null(obs_scene_add(scene, gate));
	obs_sceneitem_t *item = obs_scene_add(scene, box);
	assert_non_null(item);
	/* A hide transition is heard for a hidden item. */
	if (!show)
		obs_sceneitem_set_visible(item, false);
	obs_sceneitem_set_transition(item, show, old);
	/* Longer than the test: it must not end while the walk is held. */
	obs_sceneitem_set_transition_duration(item, show, 10 * HANG_MS);
	/* The item has the only reference now. */
	watched = old;
	obs_source_release(old);

	obs_set_output_source(0, obs_scene_get_source(scene));

	const bool mixed = wait_for_scene_audio(scene);
	os_atomic_set_bool(&gate_armed, true);
	const bool in_tick = os_event_timedwait(gate_reached, HANG_MS) == 0;

	struct setter s = {item, show, new, NULL};
	pthread_t thread;
	bool walk_held = false;
	bool destroyed_under_walk = false;
	bool returned_under_walk = false;
	if (in_tick) {
		if (os_event_init(&s.returned, OS_EVENT_TYPE_MANUAL) != 0)
			abort();
		obs_sceneitem_do_transition(item, show);
		pthread_mutex_lock(&item->actions_mutex);
		os_event_signal(gate_open);
		walk_held = wait_for_held_walk(scene);

		if (pthread_create(&thread, NULL, run_setter, &s) != 0)
			abort();
		destroyed_under_walk = os_event_timedwait(destroyed, BLOCKED_MS) == 0;
		returned_under_walk = os_event_try(s.returned) == 0;
		if (destroyed_under_walk) {
			/* Freed now, with the walk still at it. */
			obs_source_t *source = obs_source_create_private(BOX_ID, "marker", NULL);
			marker = source;
			obs_source_release(source);
			os_event_timedwait(marker_destroyed, HANG_MS);
			marker = NULL;
		}

		pthread_mutex_unlock(&item->actions_mutex);
		pthread_join(thread, NULL);
		os_event_destroy(s.returned);
	}
	os_event_signal(gate_open);
	/* The setter did release it. */
	const bool destroyed_after = in_tick && os_event_timedwait(destroyed, HANG_MS) == 0;
	const bool stored = obs_sceneitem_get_transition(item, show) == new;

	watched = NULL;
	obs_set_output_source(0, NULL);
	obs_source_remove(obs_scene_get_source(scene));
	obs_scene_release(scene);
	obs_source_release(new);
	obs_source_release(box);
	obs_source_release(gate);
	while (obs_wait_for_destroy_queue())
		;

	assert_true(mixed);
	assert_true(in_tick);
	assert_true(walk_held);
	if (destroyed_under_walk)
		fprintf(stderr, "the %s transition was destroyed while the audio thread was using it\n",
			show ? "show" : "hide");
	assert_false(destroyed_under_walk);
	assert_false(returned_under_walk);
	assert_true(destroyed_after);
	assert_true(stored);
}

static void cleared_show_transition_outlives_the_audio_walk(void **state)
{
	(void)state;
	transition_outlives_the_audio_walk(true, false);
}

static void cleared_hide_transition_outlives_the_audio_walk(void **state)
{
	(void)state;
	transition_outlives_the_audio_walk(false, false);
}

static void replaced_show_transition_outlives_the_audio_walk(void **state)
{
	(void)state;
	transition_outlives_the_audio_walk(true, true);
}

static void replaced_hide_transition_outlives_the_audio_walk(void **state)
{
	(void)state;
	transition_outlives_the_audio_walk(false, true);
}

/* ------------------------------------------------------------------------- */

static int group_setup(void **state)
{
	(void)state;
	const char *path = getenv("LD_LIBRARY_PATH");
	c_reference = path && strstr(path, "libobs-c-reference");
	if (c_reference) {
		fprintf(stderr, "skipped: libobs-c-reference keeps the original's lock\n");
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
	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	if (ret != OBS_VIDEO_SUCCESS || !obs_reset_audio(&oai)) {
		fprintf(stderr, "skipped: no core video or audio (obs_reset_video: %d)\n", ret);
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
		cmocka_unit_test(cleared_show_transition_outlives_the_audio_walk),
		cmocka_unit_test(cleared_hide_transition_outlives_the_audio_walk),
		cmocka_unit_test(replaced_show_transition_outlives_the_audio_walk),
		cmocka_unit_test(replaced_hide_transition_outlives_the_audio_walk),
	};

	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
