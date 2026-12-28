/* Items and groups added to one scene by several threads at once (#7765).
 *
 * The scene hands out the ids 1, 2, 3, ... to its new items, and
 * obs_scene_find_sceneitem_by_id() finds an item by that id. So after any
 * number of adds, every item has an id of its own, none is skipped, and the
 * id finds the item. An add that takes its id outside the scene's lock can
 * take the id of another thread's add. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <obs.h>
#include <util/platform.h>
#include <util/threading.h>

#define THREADS 4
#define ROUNDS 20
#define ITEMS 100
/* Every GROUP_EVERY-th add is a group. */
#define GROUP_EVERY 10
#define ALL (THREADS * ITEMS)

struct worker {
	obs_scene_t *scene;
	obs_source_t *source;
	os_sem_t *start;
	int index;
	obs_sceneitem_t *items[ITEMS];
};

static const char *type_name(void *unused)
{
	(void)unused;
	return "scene item ids threads";
}

static void *type_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void type_destroy(void *data)
{
	(void)data;
}

static int setup(void **state)
{
	(void)state;
	assert_true(obs_startup("en-US", NULL, NULL));
	struct obs_source_info input = {
		.id = "scene_item_ids_threads_input",
		.type = OBS_SOURCE_TYPE_INPUT,
		.get_name = type_name,
		.create = type_create,
		.destroy = type_destroy,
	};
	obs_register_source(&input);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	obs_wait_for_destroy_queue();
	obs_shutdown();
	return 0;
}

static void *add_thread(void *param)
{
	struct worker *worker = param;
	os_sem_wait(worker->start);
	for (int i = 0; i < ITEMS; i++) {
		if (i % GROUP_EVERY == GROUP_EVERY - 1) {
			char name[32];
			snprintf(name, sizeof(name), "group %d-%d", worker->index, i);
			worker->items[i] = obs_scene_add_group2(worker->scene, name, false);
		} else {
			worker->items[i] = obs_scene_add(worker->scene, worker->source);
		}
	}
	return NULL;
}

/* One new scene; returns how many ids from 1 to ALL no item has. Without
 * double ids there are none. */
static unsigned add_from_threads(void)
{
	obs_scene_t *scene = obs_scene_create_private("ids");
	assert_non_null(scene);
	/* Not an event: os_event_signal() wakes one waiter only. */
	os_sem_t *start;
	assert_int_equal(os_sem_init(&start, 0), 0);

	pthread_t threads[THREADS];
	struct worker workers[THREADS];
	for (int i = 0; i < THREADS; i++) {
		obs_source_t *source = obs_source_create_private("scene_item_ids_threads_input", "input", NULL);
		assert_non_null(source);
		workers[i] = (struct worker){.scene = scene, .source = source, .start = start, .index = i};
		assert_int_equal(pthread_create(&threads[i], NULL, add_thread, &workers[i]), 0);
	}
	for (int i = 0; i < THREADS; i++)
		os_sem_post(start);
	for (int i = 0; i < THREADS; i++)
		pthread_join(threads[i], NULL);
	os_sem_destroy(start);

	bool used[ALL + 1] = {false};
	unsigned missing = 0, lost = 0;
	for (int t = 0; t < THREADS; t++) {
		for (int i = 0; i < ITEMS; i++) {
			obs_sceneitem_t *item = workers[t].items[i];
			assert_non_null(item);
			int64_t id = obs_sceneitem_get_id(item);
			assert_true(id >= 1 && id <= ALL);
			used[id] = true;
			lost += obs_scene_find_sceneitem_by_id(scene, id) != item;
		}
	}
	for (int id = 1; id <= ALL; id++)
		missing += !used[id];
	if (!missing)
		assert_int_equal(lost, 0);

	for (int i = 0; i < THREADS; i++)
		obs_source_release(workers[i].source);
	obs_scene_release(scene);
	return missing;
}

static void every_item_has_its_own_id(void **state)
{
	(void)state;
	unsigned doubled = 0;
	for (int round = 0; round < ROUNDS; round++)
		doubled += add_from_threads();
	if (doubled)
		fprintf(stderr, "%u of %d items got the id of another item\n", doubled, ROUNDS * ALL);
	assert_int_equal(doubled, 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(every_item_has_its_own_id, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
