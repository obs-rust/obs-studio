/* obs_source_get_width() and obs_source_get_height() ask a plugin for the
 * size without the source's filter lock (#7921).
 *
 * Both calls held the lock during the plugin's size callback. A callback that
 * waits for a lock of its own (every Lua source does) could then freeze OBS
 * together with the graphics thread, which waits for the filter lock.
 *
 * The lock also kept every filter of the source alive during the callback, so
 * these cases change the filter list from another thread, from inside the
 * callback, and check that no filter is destroyed before the call has ended
 * and that the size stays right. Every wait has a limit: without the fix the
 * other thread waits for the callback, and the case fails instead of hanging.
 * Needs no video; obs_startup() needs a display on Linux, so the cases skip
 * without one. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <string.h>

#include <obs.h>
#include <util/platform.h>
#include <util/threading.h>

#define BOX_ID "size_filter_walk_box"
#define FILTER_ID "size_filter_walk_filter"
#define BOX_CX 64
#define BOX_CY 48
#define WAIT_MS 5000
#define MAX_JOBS 32

static bool obs_up;

static obs_source_t *box;
static volatile long destroyed;

/* What the next size callback of a filter (or of the box) does first. */
static void (*filter_hook)(obs_source_t *filter);
static void (*box_hook)(void);
static volatile long filter_calls;

/* A job on another thread, with a limited wait. The threads are joined after
 * the call under test, when nothing can block them any more. */
struct job {
	void (*run)(void);
	os_event_t *done;
	pthread_t thread;
};

static struct job jobs[MAX_JOBS];
static size_t job_count;
static bool jobs_in_time;

static void *job_thread(void *data)
{
	struct job *job = data;
	job->run();
	os_event_signal(job->done);
	return NULL;
}

static void on_other_thread(void (*run)(void))
{
	if (job_count == MAX_JOBS) {
		jobs_in_time = false;
		return;
	}
	struct job *job = &jobs[job_count];
	job->run = run;
	if (os_event_init(&job->done, OS_EVENT_TYPE_MANUAL) != 0 ||
	    pthread_create(&job->thread, NULL, job_thread, job) != 0) {
		jobs_in_time = false;
		return;
	}
	job_count++;
	if (os_event_timedwait(job->done, jobs_in_time ? WAIT_MS : 1) != 0)
		jobs_in_time = false;
}

/* Joins the jobs; whether each one ended while the callback was waiting. */
static bool jobs_ended_in_time(void)
{
	for (size_t i = 0; i < job_count; i++) {
		pthread_join(jobs[i].thread, NULL);
		os_event_destroy(jobs[i].done);
	}
	job_count = 0;
	bool ok = jobs_in_time;
	jobs_in_time = true;
	return ok;
}

/* A task of the queue can queue another one, so this asks until it is empty. */
static void destroy_all_released(void)
{
	while (obs_wait_for_destroy_queue())
		;
}

static const char *type_name(void *unused)
{
	(void)unused;
	return "size filter walk";
}

static void *data_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void box_destroy(void *data)
{
	(void)data;
}

static void filter_destroy(void *data)
{
	(void)data;
	os_atomic_inc_long(&destroyed);
}

static uint32_t box_size(uint32_t size)
{
	/* Set by the cases with one thread; overlapping queries only read it. */
	void (*hook)(void) = box_hook;
	if (hook) {
		box_hook = NULL;
		hook();
	}
	return size;
}

static uint32_t box_width(void *data)
{
	(void)data;
	return box_size(BOX_CX);
}

static uint32_t box_height(void *data)
{
	(void)data;
	return box_size(BOX_CY);
}

/* A filter that adds nothing: the size of its target, as a crop filter asks
 * for it. It has none once it has left the list. */
static uint32_t filter_width(void *data)
{
	os_atomic_inc_long(&filter_calls);
	if (filter_hook)
		filter_hook(data);
	obs_source_t *target = obs_filter_get_target(data);
	return target ? obs_source_get_base_width(target) : 0;
}

static uint32_t filter_height(void *data)
{
	os_atomic_inc_long(&filter_calls);
	if (filter_hook)
		filter_hook(data);
	obs_source_t *target = obs_filter_get_target(data);
	return target ? obs_source_get_base_height(target) : 0;
}

static void register_types(void)
{
	struct obs_source_info box_info = {
		.id = BOX_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = type_name,
		.create = data_create,
		.destroy = box_destroy,
		.get_width = box_width,
		.get_height = box_height,
	};
	struct obs_source_info filter_info = {
		.id = FILTER_ID,
		.type = OBS_SOURCE_TYPE_FILTER,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = type_name,
		.create = data_create,
		.destroy = filter_destroy,
		.get_width = filter_width,
		.get_height = filter_height,
	};
	obs_register_source(&box_info);
	obs_register_source(&filter_info);
}

/* A new first filter of the box; the caller owns a reference. */
static obs_source_t *add_filter(const char *name)
{
	obs_source_t *filter = obs_source_create_private(FILTER_ID, name, NULL);
	obs_source_filter_add(box, filter);
	return filter;
}

static int setup(void **state)
{
	(void)state;
	if (!obs_up)
		return 0;
	filter_hook = NULL;
	box_hook = NULL;
	jobs_in_time = true;
	os_atomic_set_long(&destroyed, 0);
	os_atomic_set_long(&filter_calls, 0);
	box = obs_source_create_private(BOX_ID, "box", NULL);
	return box ? 0 : -1;
}

static int teardown(void **state)
{
	(void)state;
	if (!obs_up)
		return 0;
	filter_hook = NULL;
	box_hook = NULL;
	jobs_ended_in_time();
	obs_source_release(box);
	box = NULL;
	destroy_all_released();
	return 0;
}

/* Takes the filter lock and gives it back (obs_source_filter_count() reads
 * without it). */
static void use_filter_list(void)
{
	obs_source_release(obs_source_get_filter_by_name(box, "filter"));
}

static void box_lets_others_use_the_list(void)
{
	on_other_thread(use_filter_list);
}

static void filter_lets_others_use_the_list(obs_source_t *filter)
{
	(void)filter;
	filter_hook = NULL;
	on_other_thread(use_filter_list);
}

static void the_source_is_asked_without_the_lock(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	box_hook = box_lets_others_use_the_list;
	assert_int_equal(obs_source_get_width(box), BOX_CX);
	assert_null(box_hook);
	assert_true(jobs_ended_in_time());

	box_hook = box_lets_others_use_the_list;
	assert_int_equal(obs_source_get_height(box), BOX_CY);
	assert_null(box_hook);
	assert_true(jobs_ended_in_time());
}

static void a_filter_is_asked_without_the_lock(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_source_release(add_filter("filter"));

	filter_hook = filter_lets_others_use_the_list;
	assert_int_equal(obs_source_get_width(box), BOX_CX);
	assert_true(jobs_ended_in_time());
	assert_int_equal(os_atomic_load_long(&filter_calls), 1);

	filter_hook = filter_lets_others_use_the_list;
	assert_int_equal(obs_source_get_height(box), BOX_CY);
	assert_true(jobs_ended_in_time());
	assert_int_equal(os_atomic_load_long(&filter_calls), 2);
}

/* The filter a job removes, and how many filters were destroyed at the end of
 * the callback. */
static obs_source_t *victim;
static long destroyed_in_callback;

static void remove_victim(void)
{
	obs_source_filter_remove(box, victim);
}

static void other_thread_removes_the_called_filter(obs_source_t *filter)
{
	filter_hook = NULL;
	victim = filter;
	on_other_thread(remove_victim);
	if (jobs_in_time)
		destroy_all_released();
	destroyed_in_callback = os_atomic_load_long(&destroyed);
}

/* The list has the only reference. The removed filter lives until its
 * callback has returned, and the answer is the size without it, not the 0 of
 * a filter that has lost its target. */
static void a_removed_filter_outlives_its_callback(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	for (int axis = 0; axis < 2; axis++) {
		os_atomic_set_long(&destroyed, 0);
		obs_source_release(add_filter("filter"));

		filter_hook = other_thread_removes_the_called_filter;
		uint32_t size = axis ? obs_source_get_height(box) : obs_source_get_width(box);
		assert_true(jobs_ended_in_time());
		assert_int_equal(destroyed_in_callback, 0);
		assert_int_equal(size, axis ? BOX_CY : BOX_CX);
		assert_int_equal(obs_source_filter_count(box), 0);

		destroy_all_released();
		assert_int_equal(os_atomic_load_long(&destroyed), 1);
	}
}

static void the_callback_removes_its_filter(obs_source_t *filter)
{
	filter_hook = NULL;
	obs_source_filter_remove(box, filter);
	destroy_all_released();
	destroyed_in_callback = os_atomic_load_long(&destroyed);
}

static void a_filter_can_remove_itself_in_its_callback(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_source_release(add_filter("lower"));
	obs_source_release(add_filter("upper"));

	filter_hook = the_callback_removes_its_filter;
	assert_int_equal(obs_source_get_width(box), BOX_CX);
	assert_int_equal(destroyed_in_callback, 0);
	assert_int_equal(obs_source_filter_count(box), 1);

	destroy_all_released();
	assert_int_equal(os_atomic_load_long(&destroyed), 1);
}

static uint32_t nested_width;

static void the_callback_asks_again_and_removes_its_filter(obs_source_t *filter)
{
	filter_hook = the_callback_removes_its_filter;
	(void)filter;
	nested_width = obs_source_get_width(box);
	destroy_all_released();
	destroyed_in_callback = os_atomic_load_long(&destroyed);
}

/* A size query inside the callback of another one: the filter lives until
 * the outer one has ended. */
static void a_nested_query_does_not_free_the_filter_of_the_outer_one(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_source_release(add_filter("filter"));

	filter_hook = the_callback_asks_again_and_removes_its_filter;
	assert_int_equal(obs_source_get_width(box), BOX_CX);
	assert_int_equal(nested_width, BOX_CX);
	assert_int_equal(destroyed_in_callback, 0);

	destroy_all_released();
	assert_int_equal(os_atomic_load_long(&destroyed), 1);
}

/* Adds a filter and puts it below the called one, which then targets it. */
static void insert_below(void)
{
	victim = add_filter("late");
	obs_source_filter_set_index(box, victim, 1);
	obs_source_release(victim);
}

static uint32_t late_width;

static void other_thread_frees_the_new_target(obs_source_t *filter)
{
	filter_hook = NULL;
	on_other_thread(insert_below);
	obs_source_t *target = obs_filter_get_target(filter);
	if (!jobs_in_time || target != victim) {
		jobs_in_time = false;
		return;
	}
	on_other_thread(remove_victim);
	if (jobs_in_time)
		destroy_all_released();
	destroyed_in_callback = os_atomic_load_long(&destroyed);
	if (destroyed_in_callback == 0)
		late_width = obs_source_get_base_width(target);
}

/* A filter that was not in the list when the call began: added, moved below
 * the called one, which reads it as its target, and removed. */
static void a_target_added_during_the_callback_stays_alive(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_source_release(add_filter("filter"));

	filter_hook = other_thread_frees_the_new_target;
	assert_int_equal(obs_source_get_width(box), BOX_CX);
	assert_true(jobs_ended_in_time());
	assert_int_equal(destroyed_in_callback, 0);
	assert_int_equal(late_width, 0);
	assert_int_equal(obs_source_filter_count(box), 1);

	destroy_all_released();
	assert_int_equal(os_atomic_load_long(&destroyed), 1);
}

static void add_victim_again(void)
{
	obs_source_filter_add(box, victim);
}

static uint32_t removed_target_width;

/* Removes the filter for the time in which it reads its target. */
static void always_removed_for_a_moment(obs_source_t *filter)
{
	victim = filter;
	on_other_thread(remove_victim);
	removed_target_width += obs_filter_get_target(filter) != NULL;
	on_other_thread(add_victim_again);
}

/* The query gives up after a few tries and asks the list without the filter. */
static void a_filter_removed_every_time_is_left_out(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_source_t *filter = add_filter("filter");

	filter_hook = always_removed_for_a_moment;
	uint32_t size = obs_source_get_width(box);
	filter_hook = NULL;
	assert_true(jobs_ended_in_time());
	assert_int_equal(removed_target_width, 0);
	assert_int_equal(size, BOX_CX);
	assert_true(os_atomic_load_long(&filter_calls) >= 1 && os_atomic_load_long(&filter_calls) <= 8);

	obs_source_filter_remove(box, filter);
	obs_source_release(filter);
}

static void move_down(void)
{
	obs_source_filter_set_index(box, victim, 1);
}

static void move_down_and_back(void)
{
	obs_source_filter_set_index(box, victim, 1);
	obs_source_filter_set_index(box, victim, 0);
}

static void other_thread_moves_the_called_filter(obs_source_t *filter)
{
	filter_hook = NULL;
	victim = filter;
	on_other_thread(move_down);
}

static void other_thread_moves_the_called_filter_and_back(obs_source_t *filter)
{
	filter_hook = NULL;
	victim = filter;
	on_other_thread(move_down_and_back);
}

/* Each filter asks its target, so a query calls both of them. With another
 * filter in the first place the list is asked again; a filter that is back in
 * its place has given the answer of this list. */
static void a_filter_can_move_during_its_callback(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_source_t *lower = add_filter("lower");
	obs_source_t *upper = add_filter("upper");

	filter_hook = other_thread_moves_the_called_filter_and_back;
	assert_int_equal(obs_source_get_width(box), BOX_CX);
	assert_true(jobs_ended_in_time());
	assert_int_equal(obs_source_filter_get_index(box, upper), 0);
	assert_int_equal(os_atomic_load_long(&filter_calls), 2);

	/* Moved below: it asks the box, then the new order asks both. */
	os_atomic_set_long(&filter_calls, 0);
	filter_hook = other_thread_moves_the_called_filter;
	assert_int_equal(obs_source_get_height(box), BOX_CY);
	assert_true(jobs_ended_in_time());
	assert_int_equal(obs_source_filter_get_index(box, upper), 1);
	assert_int_equal(os_atomic_load_long(&filter_calls), 3);

	assert_int_equal(os_atomic_load_long(&destroyed), 0);
	obs_source_release(lower);
	obs_source_release(upper);
}

static void disable_victim(void)
{
	obs_source_set_enabled(victim, false);
}

static void enable_victim(void)
{
	obs_source_set_enabled(victim, true);
}

static void other_thread_disables_the_called_filter(obs_source_t *filter)
{
	filter_hook = NULL;
	victim = filter;
	on_other_thread(disable_victim);
}

static void other_thread_enables_the_upper_filter(obs_source_t *filter)
{
	(void)filter;
	filter_hook = NULL;
	on_other_thread(enable_victim);
}

/* A query always starts at the first filter; a disabled one passes the
 * question to its target. So a change during the call needs no second try, and
 * the next query follows it. */
static void a_filter_can_be_disabled_and_enabled_during_a_callback(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_source_release(add_filter("lower"));
	obs_source_release(add_filter("upper"));

	filter_hook = other_thread_disables_the_called_filter;
	assert_int_equal(obs_source_get_width(box), BOX_CX);
	assert_true(jobs_ended_in_time());
	assert_false(obs_source_enabled(victim));
	assert_int_equal(os_atomic_load_long(&filter_calls), 2);

	/* Only the lower one is called, and enables the upper one. */
	os_atomic_set_long(&filter_calls, 0);
	filter_hook = other_thread_enables_the_upper_filter;
	assert_int_equal(obs_source_get_height(box), BOX_CY);
	assert_true(jobs_ended_in_time());
	assert_true(obs_source_enabled(victim));
	assert_int_equal(os_atomic_load_long(&filter_calls), 1);

	os_atomic_set_long(&filter_calls, 0);
	assert_int_equal(obs_source_get_width(box), BOX_CX);
	assert_int_equal(os_atomic_load_long(&filter_calls), 2);
	assert_int_equal(os_atomic_load_long(&destroyed), 0);
}

#define QUERIES 4
#define CHANGES 200

static volatile bool stop_queries;
static volatile long wrong_sizes;

static void *query_thread(void *data)
{
	(void)data;
	while (!os_atomic_load_bool(&stop_queries)) {
		if (obs_source_get_width(box) != BOX_CX || obs_source_get_height(box) != BOX_CY)
			os_atomic_inc_long(&wrong_sizes);
	}
	return NULL;
}

/* Queries that overlap all the time do not keep removed filters for ever, and
 * none of them sees a wrong size. */
static void overlapping_queries_free_removed_filters(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	os_atomic_set_bool(&stop_queries, false);
	os_atomic_set_long(&wrong_sizes, 0);
	obs_source_release(add_filter("stays"));

	pthread_t threads[QUERIES];
	for (size_t i = 0; i < QUERIES; i++)
		assert_int_equal(pthread_create(&threads[i], NULL, query_thread, NULL), 0);

	for (int i = 0; i < CHANGES; i++) {
		obs_source_t *filter = add_filter("goes");
		if (i % 2)
			obs_source_filter_set_index(box, filter, 1);
		obs_source_filter_remove(box, filter);
		obs_source_release(filter);
	}
	for (int i = 0; i < WAIT_MS && os_atomic_load_long(&destroyed) == 0; i++)
		os_sleep_ms(1);
	long freed_while_running = os_atomic_load_long(&destroyed);

	os_atomic_set_bool(&stop_queries, true);
	for (size_t i = 0; i < QUERIES; i++)
		pthread_join(threads[i], NULL);
	destroy_all_released();

	assert_true(freed_while_running > 0);
	assert_int_equal(os_atomic_load_long(&wrong_sizes), 0);
	assert_int_equal(os_atomic_load_long(&destroyed), CHANGES);
}

static int group_setup(void **state)
{
	(void)state;
	obs_up = obs_startup("en-US", NULL, NULL);
	if (obs_up)
		register_types();
	else
		fprintf(stderr, "obs_startup failed (no display?), skipping\n");
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (obs_up)
		obs_shutdown();
	return 0;
}

#define walk_test(f) cmocka_unit_test_setup_teardown(f, setup, teardown)

int main(void)
{
	const struct CMUnitTest tests[] = {
		walk_test(the_source_is_asked_without_the_lock),
		walk_test(a_filter_is_asked_without_the_lock),
		walk_test(a_removed_filter_outlives_its_callback),
		walk_test(a_filter_can_remove_itself_in_its_callback),
		walk_test(a_nested_query_does_not_free_the_filter_of_the_outer_one),
		walk_test(a_target_added_during_the_callback_stays_alive),
		walk_test(a_filter_removed_every_time_is_left_out),
		walk_test(a_filter_can_move_during_its_callback),
		walk_test(a_filter_can_be_disabled_and_enabled_during_a_callback),
		walk_test(overlapping_queries_free_removed_filters),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
