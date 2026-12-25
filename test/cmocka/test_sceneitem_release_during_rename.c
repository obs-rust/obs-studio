/* A scene item released on one thread while another thread renames its
 * source (#7741). The rename emits the source's "rename" signal, and the
 * item's handler sets the descriptions of the item's visibility hotkey pair.
 * The item's destroy must disconnect that handler before it unregisters the
 * pair: the disconnect waits for the running emission, so the handler never
 * reaches hotkeys the destroy has freed. With the old order the destroy
 * freed the pair first, while the emission could still reach it
 * (heap-use-after-free under ASan in obs_hotkey_pair_set_descriptions).
 *
 * The case parks the emission in a test handler connected before the item's,
 * releases the last reference of the item on a second thread, and checks
 * that the pair outlives the emission. obs_startup() needs a display on
 * Linux, so the case skips without one (run under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <cmocka.h>
#include "libobs/build/libobs.pch.h"

#define INPUT_ID "sceneitem_release_during_rename_input"
#define SKIP 77
/* How long the parked emission gives the release to free the pair. */
#define WINDOW_MS 500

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
	return "rename race input";
}

static void *input_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void input_destroy(void *data)
{
	(void)data;
}

struct key_lookup {
	const char *name;
	unsigned count;
};

static bool find_key(void *data, obs_hotkey_id id, obs_hotkey_t *key)
{
	(void)id;
	struct key_lookup *lookup = data;
	if (strcmp(obs_hotkey_get_name(key), lookup->name) == 0)
		lookup->count++;
	return true;
}

static unsigned item_keys(int64_t id, bool show)
{
	char name[96];
	snprintf(name, sizeof(name), "libobs.%s_scene_item.%lld", show ? "show" : "hide", (long long)id);
	struct key_lookup lookup = {name, 0};
	obs_enum_hotkeys(find_key, &lookup);
	return lookup.count;
}

struct park {
	pthread_mutex_t mutex;
	pthread_cond_t cond;
	bool parked;
	bool resume;
	obs_source_t *source;
	obs_sceneitem_t *item;
	volatile long released;
};

/* Runs first in the rename emission, before the item's handler. */
static void park_rename(void *param, calldata_t *data)
{
	(void)data;
	struct park *park = param;
	pthread_mutex_lock(&park->mutex);
	park->parked = true;
	pthread_cond_broadcast(&park->cond);
	while (!park->resume)
		pthread_cond_wait(&park->cond, &park->mutex);
	pthread_mutex_unlock(&park->mutex);
}

static void *rename_thread(void *param)
{
	struct park *park = param;
	obs_source_set_name(park->source, "renamed during release");
	return NULL;
}

static void *release_thread(void *param)
{
	struct park *park = param;
	obs_sceneitem_release(park->item);
	os_atomic_set_long(&park->released, 1);
	return NULL;
}

static void release_waits_for_the_rename(void **state)
{
	(void)state;
	struct park park = {0};
	pthread_mutex_init(&park.mutex, NULL);
	pthread_cond_init(&park.cond, NULL);

	obs_scene_t *scene = obs_scene_create("release-during-rename");
	park.source = obs_source_create_private(INPUT_ID, "rename race", NULL);
	assert_non_null(park.source);
	signal_handler_t *signals = obs_source_get_signal_handler(park.source);
	signal_handler_connect(signals, "rename", park_rename, &park);

	/* Held only by the test once removed from the scene. */
	park.item = obs_scene_add(scene, park.source);
	assert_non_null(park.item);
	int64_t id = obs_sceneitem_get_id(park.item);
	obs_sceneitem_addref(park.item);
	obs_sceneitem_remove(park.item);
	assert_int_equal(item_keys(id, true), 1);
	assert_int_equal(item_keys(id, false), 1);

	pthread_t renamer;
	assert_int_equal(pthread_create(&renamer, NULL, rename_thread, &park), 0);
	pthread_mutex_lock(&park.mutex);
	while (!park.parked)
		pthread_cond_wait(&park.cond, &park.mutex);
	pthread_mutex_unlock(&park.mutex);

	/* The emission is parked ahead of the item's handler. Release the
	 * item's last reference: its destroy must not free the pair the
	 * handler is about to use. */
	pthread_t releaser;
	assert_int_equal(pthread_create(&releaser, NULL, release_thread, &park), 0);
	unsigned show = 1, hide = 1;
	for (int ms = 0; ms < WINDOW_MS && show && hide; ms += 10) {
		os_sleep_ms(10);
		show = item_keys(id, true);
		hide = item_keys(id, false);
	}
	bool released = os_atomic_load_long(&park.released) != 0;

	pthread_mutex_lock(&park.mutex);
	park.resume = true;
	pthread_cond_broadcast(&park.cond);
	pthread_mutex_unlock(&park.mutex);
	pthread_join(renamer, NULL);
	pthread_join(releaser, NULL);

	assert_int_equal(show, 1);
	assert_int_equal(hide, 1);
	assert_false(released);
	/* After the emission the release finished. */
	assert_int_equal(item_keys(id, true), 0);
	assert_int_equal(item_keys(id, false), 0);
	assert_string_equal(obs_source_get_name(park.source), "renamed during release");

	signal_handler_disconnect(signals, "rename", park_rename, &park);
	obs_source_release(park.source);
	obs_scene_release(scene);
	while (obs_wait_for_destroy_queue())
		;
	pthread_cond_destroy(&park.cond);
	pthread_mutex_destroy(&park.mutex);
}

static int setup(void **state)
{
	(void)state;
	base_set_log_handler(quiet_log, NULL);
	if (!obs_startup("en-US", NULL, NULL))
		exit(SKIP);
	obs_hotkeys_set_sceneitem_hotkeys_translations("Show %1", "Hide %1");
	struct obs_source_info info = {
		.id = INPUT_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.get_name = input_name,
		.create = input_create,
		.destroy = input_destroy,
	};
	obs_register_source(&info);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	while (obs_wait_for_destroy_queue())
		;
	obs_shutdown();
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(release_waits_for_the_rename),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
