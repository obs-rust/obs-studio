/* obs_enum_canvases() while its callback changes the list (#7702).
 *
 * The walk takes no reference and holds the list's lock, which the callback's
 * thread may take again. So a callback can destroy, rename and create canvases.
 * The walk must not go on to a canvas that is freed, and it must end. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <string.h>

#include <obs.h>
#include <util/base.h>

#define CANVASES 4
/* More visits than any case has: a walk that gets here does not end. */
#define TOO_MANY 20

static void quiet_log(int lvl, const char *msg, va_list args, void *p)
{
	(void)lvl;
	(void)msg;
	(void)args;
	(void)p;
}

struct walk {
	/* By creation; the last one is for `act` to add. NULL once released. */
	obs_canvas_t *canvases[CANVASES + 1];
	/* The same addresses, only to compare: they stay after a release. */
	const void *made[CANVASES + 1];
	const void *seen[TOO_MANY];
	size_t visits;
	size_t stop_after;
	/* In the callback of the second canvas, or of every one. */
	void (*act)(struct walk *w, obs_canvas_t *canvas);
	bool act_always;
};

static void make(struct walk *w, size_t i)
{
	char name[16];
	snprintf(name, sizeof(name), "canvas %u", (unsigned)i);
	w->canvases[i] = obs_canvas_create(name, NULL, 0);
	w->made[i] = w->canvases[i];
}

static void destroy(struct walk *w, size_t i)
{
	obs_canvas_release(w->canvases[i]);
	w->canvases[i] = NULL;
}

/* Whether the walk may still hand this address out. */
static bool alive(const struct walk *w, const void *canvas)
{
	for (size_t i = 0; i <= CANVASES; i++) {
		if (canvas && w->canvases[i] == canvas)
			return true;
	}
	return false;
}

static bool visit(void *param, obs_canvas_t *canvas)
{
	struct walk *w = param;

	/* The main canvas is always the first one. */
	if (w->visits == 0 && !alive(w, canvas))
		return true;

	w->seen[w->visits++] = canvas;
	if (!alive(w, canvas) || w->visits == TOO_MANY)
		return false;
	if (w->act && (w->act_always || w->visits == 2))
		w->act(w, canvas);
	return w->visits != w->stop_after;
}

/* Cleans up before the caller checks, so that a failure stays in its case. */
static void run(struct walk *w)
{
	for (size_t i = 0; i < CANVASES; i++)
		make(w, i);
	obs_enum_canvases(visit, w);
	for (size_t i = 0; i <= CANVASES; i++)
		destroy(w, i);
	obs_wait_for_destroy_queue();
}

static void every_canvas_in_creation_order(void **state)
{
	(void)state;
	struct walk w = {0};

	run(&w);
	assert_int_equal(w.visits, CANVASES);
	assert_memory_equal(w.seen, w.made, CANVASES * sizeof(w.seen[0]));
}

static void destroy_the_next(struct walk *w, obs_canvas_t *canvas)
{
	(void)canvas;
	destroy(w, 2);
}

static void a_canvas_destroyed_before_its_turn_is_not_visited(void **state)
{
	(void)state;
	struct walk w = {.act = destroy_the_next};

	run(&w);
	assert_int_equal(w.visits, CANVASES - 1);
	assert_ptr_equal(w.seen[1], w.made[1]);
	assert_ptr_equal(w.seen[2], w.made[3]);
}

static void destroy_this_and_the_next(struct walk *w, obs_canvas_t *canvas)
{
	(void)canvas;
	destroy(w, 1);
	destroy(w, 2);
}

static void a_callback_destroys_its_canvas_and_the_next(void **state)
{
	(void)state;
	struct walk w = {.act = destroy_this_and_the_next};

	run(&w);
	assert_int_equal(w.visits, CANVASES - 1);
	assert_ptr_equal(w.seen[2], w.made[3]);
}

static void destroy_the_rest(struct walk *w, obs_canvas_t *canvas)
{
	(void)canvas;
	destroy(w, 2);
	destroy(w, 3);
}

static void a_callback_destroys_every_later_canvas(void **state)
{
	(void)state;
	struct walk w = {.act = destroy_the_rest};

	run(&w);
	assert_int_equal(w.visits, 2);
}

static void rename_this(struct walk *w, obs_canvas_t *canvas)
{
	char name[32];
	snprintf(name, sizeof(name), "renamed %u", (unsigned)w->visits);
	obs_canvas_set_name(canvas, name);
}

/* A rename moved the canvas to the end of the list, so the walk came to it
 * again, renamed it again and never ended. */
static void a_callback_that_renames_its_canvas_sees_each_once(void **state)
{
	(void)state;
	struct walk w = {.act = rename_this, .act_always = true};

	run(&w);
	assert_int_equal(w.visits, CANVASES);
	assert_memory_equal(w.seen, w.made, CANVASES * sizeof(w.seen[0]));
}

static void rename_the_next(struct walk *w, obs_canvas_t *canvas)
{
	(void)canvas;
	obs_canvas_set_name(w->canvases[2], "renamed");
}

static void a_renamed_canvas_keeps_its_place(void **state)
{
	(void)state;
	struct walk w = {.act = rename_the_next};

	run(&w);
	assert_int_equal(w.visits, CANVASES);
	assert_memory_equal(w.seen, w.made, CANVASES * sizeof(w.seen[0]));
}

static void add_one(struct walk *w, obs_canvas_t *canvas)
{
	(void)canvas;
	make(w, CANVASES);
}

static void a_canvas_created_in_a_callback_comes_last(void **state)
{
	(void)state;
	struct walk w = {.act = add_one};

	run(&w);
	assert_non_null(w.made[CANVASES]);
	assert_int_equal(w.visits, CANVASES + 1);
	assert_memory_equal(w.seen, w.made, sizeof(w.made));
}

static void a_false_answer_ends_the_walk(void **state)
{
	(void)state;
	struct walk w = {.stop_after = 2};

	run(&w);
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
		cmocka_unit_test(every_canvas_in_creation_order),
		cmocka_unit_test(a_canvas_destroyed_before_its_turn_is_not_visited),
		cmocka_unit_test(a_callback_destroys_its_canvas_and_the_next),
		cmocka_unit_test(a_callback_destroys_every_later_canvas),
		cmocka_unit_test(a_callback_that_renames_its_canvas_sees_each_once),
		cmocka_unit_test(a_renamed_canvas_keeps_its_place),
		cmocka_unit_test(a_canvas_created_in_a_callback_comes_last),
		cmocka_unit_test(a_false_answer_ends_the_walk),
	};

	return cmocka_run_group_tests(tests, setup, teardown);
}
