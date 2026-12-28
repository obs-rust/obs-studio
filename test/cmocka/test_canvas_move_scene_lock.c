/* obs_canvas_move_scene() moves a scene's groups with the scene unlocked (#8021).
 *
 * obs_canvas_move_scene() moved each group of the scene from inside an
 * obs_scene_enum_items() callback, so the moved scene stayed locked while the
 * group left its canvas. Leaving a canvas locks every scene of that canvas the
 * group is in, so the moved scene's lock was held while other scenes' locks
 * were taken, in no fixed order: two moves in opposite directions, or a move
 * and the renderer, could deadlock.
 *
 * The check is deterministic: a handler of the old canvas's "source_remove"
 * signal, which runs while a group leaves, starts a second thread that locks
 * the moved scene (obs_scene_enum_items() takes its full lock) and waits a
 * bounded time for it. With the scene still locked by the move, that thread
 * only gets the lock after the move ends, and the wait runs out.
 *
 * The move still sends the same signals in the same order, and the scene keeps
 * its groups. It links the real libobs and uses only the public API, so it
 * covers the C reference and the hybrid libobs alike. Run under xvfb-run on
 * Linux: obs_startup needs a display there. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <obs.h>
#include <util/threading.h>

/* How long the handler waits for the second thread. Locking an unlocked scene
 * takes microseconds. */
#define WAIT_MS 2000
#define MAX_EVENTS 8

struct move_state {
	obs_scene_t *scene;
	obs_canvas_t *src;
	obs_canvas_t *dst;
	os_event_t *locked;
	pthread_t threads[MAX_EVENTS];
	size_t thread_count;
	size_t group_leaves;
	size_t locked_in_time;
	/* Every "source_remove" (false) and "source_add" (true), in order. */
	obs_source_t *sources[2 * MAX_EVENTS];
	bool added[2 * MAX_EVENTS];
	size_t event_count;
};

static bool count_items(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	(void)scene;
	(void)item;
	(*(size_t *)param)++;
	return true;
}

static void *lock_scene(void *param)
{
	struct move_state *state = param;
	size_t count = 0;
	obs_scene_enum_items(state->scene, count_items, &count);
	os_event_signal(state->locked);
	return NULL;
}

static void record(struct move_state *state, calldata_t *data, bool added)
{
	assert_true(state->event_count < 2 * MAX_EVENTS);
	state->sources[state->event_count] = calldata_ptr(data, "source");
	state->added[state->event_count] = added;
	state->event_count++;
}

static void source_removed(void *param, calldata_t *data)
{
	struct move_state *state = param;
	record(state, data, false);
	obs_source_t *source = calldata_ptr(data, "source");
	if (!obs_source_is_group(source))
		return;

	state->group_leaves++;
	assert_true(state->thread_count < MAX_EVENTS);
	os_event_reset(state->locked);
	assert_int_equal(pthread_create(&state->threads[state->thread_count], NULL, lock_scene, state), 0);
	state->thread_count++;
	if (os_event_timedwait(state->locked, WAIT_MS) == 0)
		state->locked_in_time++;
}

static void source_added(void *param, calldata_t *data)
{
	record(param, data, true);
}

static void groups_move_with_the_scene_unlocked(void **state_)
{
	(void)state_;
	struct move_state state = {0};
	assert_int_equal(os_event_init(&state.locked, OS_EVENT_TYPE_MANUAL), 0);
	state.src = obs_canvas_create_private("lock src", NULL, 0);
	state.dst = obs_canvas_create_private("lock dst", NULL, 0);
	assert_non_null(state.src);
	assert_non_null(state.dst);
	state.scene = obs_canvas_scene_create(state.src, "lock moved");
	assert_non_null(state.scene);
	obs_sceneitem_t *first = obs_scene_add_group(state.scene, "lock first group");
	obs_sceneitem_t *second = obs_scene_add_group(state.scene, "lock second group");
	assert_non_null(first);
	assert_non_null(second);
	obs_sceneitem_set_order(second, OBS_ORDER_MOVE_BOTTOM);
	obs_source_t *expected[] = {obs_scene_get_source(state.scene), obs_sceneitem_get_source(second),
				    obs_sceneitem_get_source(first)};

	signal_handler_connect(obs_canvas_get_signal_handler(state.src), "source_remove", source_removed, &state);
	signal_handler_connect(obs_canvas_get_signal_handler(state.dst), "source_add", source_added, &state);

	obs_canvas_move_scene(state.scene, state.dst);

	signal_handler_disconnect(obs_canvas_get_signal_handler(state.src), "source_remove", source_removed, &state);
	signal_handler_disconnect(obs_canvas_get_signal_handler(state.dst), "source_add", source_added, &state);
	for (size_t i = 0; i < state.thread_count; i++)
		pthread_join(state.threads[i], NULL);

	/* Each group left with the moved scene unlocked. */
	assert_int_equal(state.group_leaves, 2);
	assert_int_equal(state.locked_in_time, 2);

	/* The same signals in the same order: the scene first, then its groups in
	 * the scene's order, each removed from the old canvas, then added. */
	assert_int_equal(state.event_count, 6);
	for (size_t i = 0; i < 3; i++) {
		assert_ptr_equal(state.sources[2 * i], expected[i]);
		assert_false(state.added[2 * i]);
		assert_ptr_equal(state.sources[2 * i + 1], expected[i]);
		assert_true(state.added[2 * i + 1]);
		obs_canvas_t *owner = obs_source_get_canvas(expected[i]);
		assert_ptr_equal(owner, state.dst);
		obs_canvas_release(owner);
	}

	/* The scene keeps its groups. */
	size_t count = 0;
	obs_scene_enum_items(state.scene, count_items, &count);
	assert_int_equal(count, 2);
	assert_ptr_equal(obs_scene_find_source(state.scene, "lock first group"), first);
	assert_ptr_equal(obs_scene_find_source(state.scene, "lock second group"), second);
	assert_null(obs_canvas_get_source_by_name(state.src, "lock first group"));
	obs_source_t *found = obs_canvas_get_source_by_name(state.dst, "lock second group");
	assert_ptr_equal(found, expected[1]);
	obs_source_release(found);

	obs_source_remove(obs_scene_get_source(state.scene));
	obs_scene_release(state.scene);
	obs_wait_for_destroy_queue();
	obs_canvas_release(state.src);
	obs_canvas_release(state.dst);
	obs_wait_for_destroy_queue();
	os_event_destroy(state.locked);
}

int main(void)
{
	if (!obs_startup("en-US", NULL, NULL))
		return 77;
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(groups_move_with_the_scene_unlocked),
	};
	int result = cmocka_run_group_tests(tests, NULL, NULL);
	obs_shutdown();
	return result;
}
