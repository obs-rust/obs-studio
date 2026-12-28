/* The prune of a scene's render unlinks the items whose source was removed
 * under the scene's audio lock as well as its video lock (#7764).
 *
 * scene_video_render() runs update_transforms_and_prune_sources() under the
 * scene's video lock; the walk unlinks every item whose source was removed
 * and the render releases it after the unlock. scene_audio_render() walks
 * the same list holding only the scene's audio lock, so an unlink under the
 * video lock alone lets the audio thread stand on an item that the render
 * then frees (ThreadSanitizer: free in obs_sceneitem_release() by the
 * graphics thread, read in the audio render's walk).
 *
 * The cases stand in for the audio thread by holding the scene's (or the
 * group's scene's) audio_mutex themselves, the way test_scene_audio_render
 * holds it, and run obs_scene_prune_sources(), which runs the same walk as
 * the render, on a second thread:
 *   - an item of a scene whose source was removed: the prune waits while the
 *     audio lock is held, and finishes, with the item gone, once it is free;
 *   - the same for an item inside a group, under the group scene's lock;
 *   - with nothing to prune, the prune takes no audio lock: it finishes while
 *     the lock is held, so the render does not wait on the audio thread on
 *     every frame.
 *
 * Three more cases run a real audio walk instead of holding the lock: the
 * scene source's audio_render stops at the item inside its source's
 * enum_active_sources callback, and the render (or obs_scene_prune_sources())
 * must not take the item out of the list until the walk goes on. Without the
 * lock the prune frees the item under the walk (heap-use-after-free under
 * AddressSanitizer).
 *
 * The 200 ms wait only bounds how long the test gives the prune to get past
 * the lock; a prune that does not take the lock finishes in microseconds.
 *
 * Fields are read from obs-internal.h and obs-scene.h, as
 * test_scene_audio_render reads them; the structs stay C in the hybrid
 * libobs, so the test covers it too. obs_startup() needs a display on Linux,
 * so the cases skip without one (run under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <cmocka.h>
#include "libobs/build/libobs.pch.h"

#define INPUT_ID "scene_prune_audio_lock_input"
#define SKIP 77
#define WAIT_MS 200

static const char *input_name(void *type_data)
{
	(void)type_data;
	return "prune audio lock input";
}

static void *data_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void data_destroy(void *data)
{
	(void)data;
}

static void drain(void)
{
	while (obs_wait_for_destroy_queue())
		;
}

struct prune_thread {
	obs_scene_t *scene;
	volatile bool done;
};

static void *prune_thread(void *data)
{
	struct prune_thread *pt = data;
	obs_scene_prune_sources(pt->scene);
	os_atomic_set_bool(&pt->done, true);
	return NULL;
}

/* Hold `locked`'s audio lock, prune `scene` on a second thread and say
 * whether the prune finished while the lock was held; the prune has
 * finished when this returns. */
static bool prune_done_while_audio_locked(obs_scene_t *scene, obs_scene_t *locked)
{
	struct prune_thread pt = {.scene = scene};
	pthread_t thread;

	pthread_mutex_lock(&locked->audio_mutex);
	assert_int_equal(pthread_create(&thread, NULL, prune_thread, &pt), 0);
	for (int ms = 0; ms < WAIT_MS && !os_atomic_load_bool(&pt.done); ms++)
		os_sleep_ms(1);
	const bool done_while_locked = os_atomic_load_bool(&pt.done);
	pthread_mutex_unlock(&locked->audio_mutex);
	pthread_join(thread, NULL);
	assert_true(os_atomic_load_bool(&pt.done));

	/* the lock is free after the prune */
	assert_int_equal(pthread_mutex_trylock(&locked->audio_mutex), 0);
	pthread_mutex_unlock(&locked->audio_mutex);
	return done_while_locked;
}

static void scene_item_waits_for_audio_lock(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create_private("prune audio lock scene");
	obs_source_t *keep = obs_source_create(INPUT_ID, "prune keep", NULL, NULL);
	obs_source_t *gone = obs_source_create(INPUT_ID, "prune gone", NULL, NULL);
	assert_non_null(obs_scene_add(scene, keep));
	assert_non_null(obs_scene_add(scene, gone));

	obs_source_remove(gone);
	assert_false(prune_done_while_audio_locked(scene, scene));
	assert_null(obs_scene_find_source(scene, "prune gone"));
	assert_non_null(obs_scene_find_source(scene, "prune keep"));

	obs_scene_release(scene);
	obs_source_release(gone);
	obs_source_release(keep);
	drain();
}

static void group_item_waits_for_group_audio_lock(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create_private("prune audio lock outer");
	obs_source_t *keep = obs_source_create(INPUT_ID, "prune group keep", NULL, NULL);
	obs_source_t *gone = obs_source_create(INPUT_ID, "prune group gone", NULL, NULL);
	obs_sceneitem_t *group = obs_scene_add_group(scene, "prune audio lock group");
	assert_non_null(group);
	obs_scene_t *group_scene = obs_sceneitem_group_get_scene(group);
	assert_non_null(group_scene);
	assert_non_null(obs_scene_add(group_scene, keep));
	assert_non_null(obs_scene_add(group_scene, gone));

	obs_source_remove(gone);
	assert_false(prune_done_while_audio_locked(scene, group_scene));
	assert_null(obs_scene_find_source(group_scene, "prune group gone"));
	assert_non_null(obs_scene_find_source(group_scene, "prune group keep"));

	obs_scene_release(scene);
	obs_source_release(gone);
	obs_source_release(keep);
	drain();
}

static void nothing_to_prune_takes_no_audio_lock(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create_private("prune audio lock idle");
	obs_source_t *keep = obs_source_create(INPUT_ID, "prune idle keep", NULL, NULL);
	assert_non_null(obs_scene_add(scene, keep));

	assert_true(prune_done_while_audio_locked(scene, scene));
	assert_non_null(obs_scene_find_source(scene, "prune idle keep"));

	obs_scene_release(scene);
	obs_source_release(keep);
	drain();
}

/* ------------------------------------------------------------------------- */
/* The same against a real audio walk (cases by zackees on #7770): the test
 * calls the scene source's audio_render on one thread. It applies a queued
 * hide, and the item's source stops it inside its enum_active_sources
 * callback, so the walk is at the item with the audio lock held. A second
 * thread then prunes the scene, through the scene source's video_render or
 * obs_scene_prune_sources(). The "item_remove" signal says that the item is
 * out of the list. If the item does leave, the test lets the prune free it
 * before the walk goes on, so AddressSanitizer reports the use-after-free. */

#define HELD_ID "scene_prune_audio_lock_held"
#define RATE 48000
#define CHANNELS 2
/* How long the prune may try to get past the held audio walk. */
#define BLOCKED_MS 300
/* Something that must happen: only a hang takes this long. */
#define HANG_MS 30000

/* The held audio walk: the next enum_active_sources call of the input stops. */
static volatile bool hold_armed;
static os_event_t *held;
static os_event_t *resume;

static uint32_t held_size(void *data)
{
	(void)data;
	return 16;
}

/* Called for the source's deactivation, inside the audio walk. */
static void held_enum_active(void *data, obs_source_enum_proc_t enum_callback, void *param)
{
	(void)data;
	(void)enum_callback;
	(void)param;
	if (os_atomic_set_bool(&hold_armed, false)) {
		os_event_signal(held);
		os_event_wait(resume);
	}
}

struct walk_fixture {
	obs_scene_t *scene;
	/* The scene the item is in: `scene`, or its group's. */
	obs_scene_t *owner;
	obs_source_t *source;
	obs_sceneitem_t *item;
	bool render;
	os_event_t *removed;
};

static void on_remove(void *param, calldata_t *cd)
{
	(void)cd;
	struct walk_fixture *fx = param;
	os_event_signal(fx->removed);
}

/* An active scene with one item, in the scene or in a group of it, and a
 * second item before it. */
static void walk_fixture_init(struct walk_fixture *fx, bool in_group, bool render)
{
	memset(fx, 0, sizeof(*fx));
	fx->render = render;
	assert_int_equal(os_event_init(&fx->removed, OS_EVENT_TYPE_MANUAL), 0);
	os_event_reset(held);
	os_event_reset(resume);

	fx->scene = obs_scene_create("prune audio walk scene");
	assert_non_null(fx->scene);
	fx->owner = fx->scene;
	if (in_group) {
		obs_sceneitem_t *group = obs_scene_add_group2(fx->scene, "prune audio walk group", false);
		assert_non_null(group);
		fx->owner = obs_sceneitem_group_get_scene(group);
	}
	/* Active, so that the hide reaches the source. */
	obs_source_inc_active(obs_scene_get_source(fx->scene));

	obs_source_t *other = obs_source_create(HELD_ID, "prune audio walk other", NULL, NULL);
	assert_non_null(obs_scene_add(fx->owner, other));
	obs_source_release(other);
	fx->source = obs_source_create(HELD_ID, "prune audio walk source", NULL, NULL);
	assert_non_null(fx->source);
	fx->item = obs_scene_add(fx->owner, fx->source);
	assert_non_null(fx->item);

	signal_handler_t *sh = obs_source_get_signal_handler(obs_scene_get_source(fx->owner));
	signal_handler_connect(sh, "item_remove", on_remove, fx);
}

static void walk_fixture_free(struct walk_fixture *fx)
{
	signal_handler_t *sh = obs_source_get_signal_handler(obs_scene_get_source(fx->owner));
	signal_handler_disconnect(sh, "item_remove", on_remove, fx);
	obs_source_dec_active(obs_scene_get_source(fx->scene));
	obs_source_release(fx->source);
	obs_scene_release(fx->scene);
	drain();
	os_event_destroy(fx->removed);
}

/* What the audio thread does with the scene. */
static void *audio_walk(void *param)
{
	struct walk_fixture *fx = param;
	static struct obs_source_audio_mix mix;
	uint64_t ts = 0;
	fx->owner->source->info.audio_render(fx->owner, &ts, &mix, 1, CHANNELS, RATE);
	return NULL;
}

/* What the graphics thread does with it, or obs_scene_prune_sources(). */
static void *walk_prune(void *param)
{
	struct walk_fixture *fx = param;
	if (fx->render)
		fx->scene->source->info.video_render(fx->scene, NULL);
	else
		obs_scene_prune_sources(fx->scene);
	return NULL;
}

static void item_stays_while_audio_is_at_it(bool in_group, bool render)
{
	struct walk_fixture fx;
	walk_fixture_init(&fx, in_group, render);

	/* The audio walk applies the hide and stops inside it. */
	obs_sceneitem_set_visible(fx.item, false);
	os_atomic_set_bool(&hold_armed, true);
	pthread_t audio, graphics;
	/* Set on every path: MSVC cannot follow `stopped` to the join (C4701). */
	memset(&graphics, 0, sizeof(graphics));
	assert_int_equal(pthread_create(&audio, NULL, audio_walk, &fx), 0);
	const bool stopped = os_event_timedwait(held, HANG_MS) == 0;

	bool left_early = false;
	if (stopped) {
		obs_source_remove(fx.source);
		if (pthread_create(&graphics, NULL, walk_prune, &fx) != 0)
			abort();
		left_early = os_event_timedwait(fx.removed, BLOCKED_MS) == 0;
		if (left_early)
			/* The item is freed now, with the walk still at it. */
			pthread_join(graphics, NULL);
	}

	os_event_signal(resume);
	pthread_join(audio, NULL);
	if (stopped && !left_early)
		pthread_join(graphics, NULL);
	const bool left = os_event_try(fx.removed) == 0;
	const bool gone = obs_scene_find_source(fx.owner, "prune audio walk source") == NULL;
	walk_fixture_free(&fx);

	assert_true(stopped);
	assert_false(left_early);
	assert_true(left);
	assert_true(gone);
}

static void render_waits_for_the_audio_walk(void **state)
{
	(void)state;
	item_stays_while_audio_is_at_it(false, true);
}

static void render_waits_for_the_audio_walk_of_a_group(void **state)
{
	(void)state;
	item_stays_while_audio_is_at_it(true, true);
}

static void prune_sources_waits_for_the_audio_walk(void **state)
{
	(void)state;
	item_stays_while_audio_is_at_it(false, false);
}

static int setup(void **state)
{
	(void)state;
	if (!obs_startup("en-US", NULL, NULL))
		exit(SKIP);
	struct obs_source_info input = {
		.id = INPUT_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_AUDIO,
		.get_name = input_name,
		.create = data_create,
		.destroy = data_destroy,
	};
	obs_register_source(&input);
	static struct obs_source_info held_input = {
		.id = HELD_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO | OBS_SOURCE_AUDIO,
		.get_name = input_name,
		.create = data_create,
		.destroy = data_destroy,
		.get_width = held_size,
		.get_height = held_size,
		.enum_active_sources = held_enum_active,
	};
	obs_register_source(&held_input);
	if (os_event_init(&held, OS_EVENT_TYPE_MANUAL) != 0 || os_event_init(&resume, OS_EVENT_TYPE_MANUAL) != 0)
		return -1;
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	drain();
	obs_shutdown();
	os_event_destroy(held);
	os_event_destroy(resume);
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(scene_item_waits_for_audio_lock),
		cmocka_unit_test(group_item_waits_for_group_audio_lock),
		cmocka_unit_test(nothing_to_prune_takes_no_audio_lock),
		cmocka_unit_test(render_waits_for_the_audio_walk),
		cmocka_unit_test(render_waits_for_the_audio_walk_of_a_group),
		cmocka_unit_test(prune_sources_waits_for_the_audio_walk),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
