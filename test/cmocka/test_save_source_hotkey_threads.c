/* #8421: obs_save_source() replaces a source's hotkey data
 * (context.hotkey_data) with the freshly saved bindings and releases the old
 * data. Adding an item to a scene reads the scene source's hotkey data twice:
 * init_hotkeys() copies legacy name-keyed bindings in it, and
 * obs_hotkey_register_internal() looks the new pair's saved bindings up in it
 * under the hotkey mutex. Here one thread saves a scene with obs_save_source()
 * while another adds items to it and removes them; neither may read the hotkey
 * data the save just released.
 *
 * Each add registers a hotkey pair on the scene's source, so every save has
 * new bindings to store and releases the data it replaces. The saved data
 * must still list every item's pair once the threads stop.
 *
 * obs_startup() needs a display on Linux, so the case skips without one (run
 * under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <cmocka.h>
#include "libobs/build/libobs.pch.h"

#define INPUT_ID "save_source_hotkey_threads_input"
#define SKIP 77
#define ROUNDS 3000
#define ITEMS 4

static void quiet_log(int level, const char *format, va_list args, void *data)
{
	(void)level;
	(void)format;
	(void)args;
	(void)data;
}

static const char *input_name(void *type_data)
{
	(void)type_data;
	return "hotkey input";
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

struct run {
	obs_source_t *scene_source;
	volatile bool done;
	volatile long saves;
};

/* The saving thread. */
static void *saver(void *param)
{
	struct run *run = param;
	while (!os_atomic_load_bool(&run->done)) {
		obs_data_t *data = obs_save_source(run->scene_source);
		obs_data_release(data);
		os_atomic_inc_long(&run->saves);
	}
	return NULL;
}

static void saves_race_adds(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("save-source-hotkey-threads");
	obs_source_t *input = obs_source_create_private(INPUT_ID, "hotkey-threads-input", NULL);
	assert_non_null(scene);
	assert_non_null(input);

	struct run run = {.scene_source = obs_scene_get_source(scene)};
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, saver, &run), 0);

	obs_sceneitem_t *kept = NULL;
	bool added = true;
	for (unsigned round = 0; round < ROUNDS && added; round++) {
		obs_sceneitem_t *items[ITEMS];
		for (unsigned i = 0; i < ITEMS; i++) {
			items[i] = obs_scene_add(scene, input);
			added = added && items[i];
		}
		for (unsigned i = 0; i < ITEMS; i++) {
			if (!items[i])
				continue;
			if (round == ROUNDS - 1 && i == 0) {
				kept = items[i];
				continue;
			}
			obs_sceneitem_remove(items[i]);
		}
	}
	os_atomic_set_bool(&run.done, true);
	assert_int_equal(pthread_join(thread, NULL), 0);
	assert_true(added);
	assert_true(os_atomic_load_long(&run.saves) > 0);
	assert_non_null(kept);

	/* The last save after the threads stop still lists the kept item's pair. */
	obs_data_t *data = obs_save_source(run.scene_source);
	obs_data_t *hotkeys = obs_data_get_obj(data, "hotkeys");
	assert_non_null(hotkeys);
	char key[64];
	snprintf(key, sizeof(key), "libobs.show_scene_item.%lld", (long long)obs_sceneitem_get_id(kept));
	assert_true(obs_data_has_user_value(hotkeys, key));
	obs_data_release(hotkeys);
	obs_data_release(data);

	obs_source_release(input);
	obs_scene_release(scene);
	drain();
}

static int setup(void **state)
{
	(void)state;
	base_set_log_handler(quiet_log, NULL);
	if (!obs_startup("en-US", NULL, NULL))
		exit(SKIP);
	struct obs_source_info input = {
		.id = INPUT_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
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
		cmocka_unit_test(saves_race_adds),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
