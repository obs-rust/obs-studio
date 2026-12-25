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
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	drain();
	obs_shutdown();
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(scene_item_waits_for_audio_lock),
		cmocka_unit_test(group_item_waits_for_group_audio_lock),
		cmocka_unit_test(nothing_to_prune_takes_no_audio_lock),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
