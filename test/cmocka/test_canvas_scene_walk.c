/* obs_canvas_enum_scenes() calls back without the canvas's lock (#8020).
 *
 * While the callback of the first scene runs, another thread uses the canvas:
 * it looks a scene up, adds one, takes one out. A callback that locks a scene
 * could otherwise deadlock with a thread that has the scene locked and needs
 * the canvas's list. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <string.h>

#include <obs.h>
#include <util/base.h>
#include <util/threading.h>

#define SCENES 4

static void quiet_log(int lvl, const char *msg, va_list args, void *p)
{
	(void)lvl;
	(void)msg;
	(void)args;
	(void)p;
}

struct walk {
	obs_canvas_t *canvas;
	/* Scenes by creation; the last one is for `work` to add. */
	obs_source_t *scenes[SCENES + 1];
	obs_source_t *seen[SCENES + 2];
	size_t visits;
	size_t stop_after;
	/* At the first visit, on another thread. */
	void (*work)(struct walk *w);
	/* At the second visit, in the callback. */
	void (*act)(struct walk *w);
	pthread_t thread;
	os_event_t *done;
	bool started;
	bool finished;
};

static void *run_work(void *param)
{
	struct walk *w = param;
	w->work(w);
	os_event_signal(w->done);
	return NULL;
}

static bool visit(void *param, obs_source_t *scene)
{
	struct walk *w = param;

	if (w->visits < SCENES + 2)
		w->seen[w->visits] = scene;
	w->visits++;

	if (w->work && w->visits == 1) {
		w->started = pthread_create(&w->thread, NULL, run_work, w) == 0;
		/* The bound only turns a deadlock into a failure. */
		w->finished = w->started && os_event_timedwait(w->done, 5000) == 0;
	}
	if (w->act && w->visits == 2)
		w->act(w);
	return w->visits != w->stop_after;
}

static obs_source_t *add_scene(obs_canvas_t *canvas, const char *name)
{
	return obs_scene_get_source(obs_canvas_scene_create(canvas, name));
}

static bool count(void *param, obs_source_t *scene)
{
	(void)scene;
	(*(size_t *)param)++;
	return true;
}

/* Cleans up before the caller checks, so that a failure stays in its case. */
static void run(struct walk *w, uint32_t flags)
{
	size_t left = 0;

	w->canvas = obs_canvas_create("walked", NULL, flags);
	assert_non_null(w->canvas);
	for (size_t i = 0; i < SCENES; i++) {
		char name[16];
		snprintf(name, sizeof(name), "scene %u", (unsigned)i);
		w->scenes[i] = add_scene(w->canvas, name);
		assert_non_null(w->scenes[i]);
	}
	assert_int_equal(os_event_init(&w->done, OS_EVENT_TYPE_MANUAL), 0);
	obs_canvas_enum_scenes(w->canvas, visit, w);
	if (w->started)
		pthread_join(w->thread, NULL);
	os_event_destroy(w->done);

	for (size_t i = 0; i <= SCENES; i++) {
		obs_source_remove(w->scenes[i]);
		obs_source_release(w->scenes[i]);
	}
	obs_canvas_enum_scenes(w->canvas, count, &left);
	obs_canvas_release(w->canvas);
	obs_wait_for_destroy_queue();
	/* The walk gave every reference back, or the scenes were still alive. */
	assert_null(obs_get_source_by_name("scene 0"));
	assert_int_equal(left, 0);
	assert_true(!w->work || w->finished);
}

static void find_and_add(struct walk *w)
{
	obs_source_t *found = obs_canvas_get_source_by_name(w->canvas, "scene 3");
	if (found == w->scenes[3])
		w->scenes[SCENES] = add_scene(w->canvas, "new");
	obs_source_release(found);
}

static void another_thread_adds_a_scene_during_a_callback(void **state)
{
	(void)state;
	struct walk w = {.work = find_and_add};

	run(&w, 0);
	assert_non_null(w.scenes[SCENES]);
	assert_int_equal(w.visits, SCENES + 1);
	assert_memory_equal(w.seen, w.scenes, sizeof(w.scenes));
}

static void remove_the_third(struct walk *w)
{
	obs_source_remove(w->scenes[2]);
}

static void another_thread_removes_a_scene_before_its_turn(void **state)
{
	(void)state;
	const uint32_t flags[] = {0, SCENE_REF};

	for (size_t i = 0; i < 2; i++) {
		struct walk w = {.work = remove_the_third};

		run(&w, flags[i]);
		assert_int_equal(w.visits, SCENES - 1);
		assert_ptr_equal(w.seen[0], w.scenes[0]);
		assert_ptr_equal(w.seen[1], w.scenes[1]);
		assert_ptr_equal(w.seen[2], w.scenes[3]);
	}
}

/* The scene of the running callback leaves the list, and so does the next. */
static void remove_the_first_two(struct walk *w)
{
	obs_source_remove(w->scenes[0]);
	obs_source_remove(w->scenes[1]);
}

static void another_thread_removes_the_scene_that_is_visited(void **state)
{
	(void)state;
	struct walk w = {.work = remove_the_first_two};

	run(&w, 0);
	assert_int_equal(w.visits, SCENES - 1);
	assert_ptr_equal(w.seen[0], w.scenes[0]);
	assert_ptr_equal(w.seen[1], w.scenes[2]);
	assert_ptr_equal(w.seen[2], w.scenes[3]);
}

static void rename_three(struct walk *w)
{
	obs_source_set_name(w->scenes[0], "renamed before");
	obs_source_set_name(w->scenes[1], "renamed");
	obs_source_set_name(w->scenes[2], "renamed after");
}

/* The original moved a renamed scene to the end of the list. */
static void a_renamed_scene_keeps_its_place(void **state)
{
	(void)state;
	struct walk w = {.act = rename_three};

	run(&w, 0);
	assert_int_equal(w.visits, SCENES);
	assert_memory_equal(w.seen, w.scenes, SCENES * sizeof(w.seen[0]));
}

static void remove_all(struct walk *w)
{
	for (size_t i = 0; i < SCENES; i++)
		obs_source_remove(w->scenes[i]);
}

static void a_callback_empties_the_canvas(void **state)
{
	(void)state;
	struct walk w = {.act = remove_all};

	run(&w, SCENE_REF);
	assert_int_equal(w.visits, 2);
}

/* The list is empty for a moment; the new scene still comes after it. */
static void remove_all_and_add(struct walk *w)
{
	remove_all(w);
	w->scenes[SCENES] = add_scene(w->canvas, "new");
}

static void a_callback_replaces_every_scene(void **state)
{
	(void)state;
	struct walk w = {.act = remove_all_and_add};

	run(&w, 0);
	assert_int_equal(w.visits, 3);
	assert_ptr_equal(w.seen[2], w.scenes[SCENES]);
}

static void a_false_answer_ends_the_walk(void **state)
{
	(void)state;
	struct walk w = {.stop_after = 2};

	run(&w, 0);
	assert_int_equal(w.visits, 2);
}

static int setup(void **state)
{
	(void)state;
	base_set_log_handler(quiet_log, NULL);
	return obs_startup("en-US", NULL, NULL) ? 0 : -1;
}

static int teardown(void **state)
{
	(void)state;
	obs_shutdown();
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(another_thread_adds_a_scene_during_a_callback),
		cmocka_unit_test(another_thread_removes_a_scene_before_its_turn),
		cmocka_unit_test(another_thread_removes_the_scene_that_is_visited),
		cmocka_unit_test(a_renamed_scene_keeps_its_place),
		cmocka_unit_test(a_callback_empties_the_canvas),
		cmocka_unit_test(a_callback_replaces_every_scene),
		cmocka_unit_test(a_false_answer_ends_the_walk),
	};

	return cmocka_run_group_tests(tests, setup, teardown);
}
