/* Characterization of obs_source_get_filter_by_name(), the by-name lookup in
 * a source's filter list, through the real libobs ABI.
 *
 * What it pins:
 *
 *   - NULL: a NULL source logs "obs_source_get_filter_by_name: Null 'source'
 *     parameter", a NULL name "... Null 'name' parameter", once each at
 *     LOG_DEBUG; the source is checked first.
 *   - The first filter in list order whose name matches strcmp-equal is
 *     returned, with one strong reference taken for the caller; filter_mutex
 *     is free after the call.
 *   - Two filters sharing a name do not both answer: the walk stops at the
 *     first one in the list.
 *   - A name no filter has, and a name differing only in case, return NULL
 *     and take no reference. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <errno.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>
#include "obs-internal.h"

/* ------------------------------------------------------------------------- */
/* log capture */

static unsigned log_count;
static int log_level;
static char log_message[256];

#if defined(__GNUC__) || defined(__clang__)
static void capture_log(int level, const char *format, va_list args, void *param) __attribute__((format(printf, 2, 0)));
#endif
static void capture_log(int level, const char *format, va_list args, void *param)
{
	(void)param;
	log_count++;
	log_level = level;
	vsnprintf(log_message, sizeof(log_message), format, args);
}

static log_handler_t saved_handler;
static void *saved_param;

static void capture_start(void)
{
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(capture_log, NULL);
	log_count = 0;
	log_level = -1;
	log_message[0] = '\0';
}

static void capture_stop(void)
{
	base_set_log_handler(saved_handler, saved_param);
}

/* ------------------------------------------------------------------------- */
/* test sources */

static const char *probe_name(void *unused)
{
	(void)unused;
	return "filter by name probe";
}

static void *probe_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void probe_destroy(void *data)
{
	(void)data;
}

static const struct obs_source_info parent_info = {
	.id = "filter_by_name_parent",
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_VIDEO,
	.get_name = probe_name,
	.create = probe_create,
	.destroy = probe_destroy,
};

static const struct obs_source_info filter_info = {
	.id = "filter_by_name_filter",
	.type = OBS_SOURCE_TYPE_FILTER,
	.output_flags = OBS_SOURCE_VIDEO,
	.get_name = probe_name,
	.create = probe_create,
	.destroy = probe_destroy,
};

static obs_source_t *parent;

/* A filter added to the parent's list; the list holds its own reference. */
static obs_source_t *add_filter(const char *name)
{
	obs_source_t *filter = obs_source_create_private(filter_info.id, name, NULL);
	assert_non_null(filter);
	obs_source_filter_add(parent, filter);
	obs_source_release(filter);
	return filter;
}

/* The strong-reference count behind a source's weak control. */
static long refs_of(obs_source_t *source)
{
	struct obs_weak_source *weak = (struct obs_weak_source *)source->context.control;
	assert_non_null(weak);
	return os_atomic_load_long(&weak->ref.refs);
}

/* filter_mutex is recursive: only another thread's trylock tells whether it
 * is held. No sleeps. */
struct mutex_probe {
	pthread_mutex_t *mutex;
	int result;
};

static void *try_parent_mutex(void *data)
{
	struct mutex_probe *probe = data;
	probe->result = pthread_mutex_trylock(probe->mutex);
	if (probe->result == 0)
		pthread_mutex_unlock(probe->mutex);
	return NULL;
}

static void assert_parent_mutex(int expected)
{
	struct mutex_probe probe = {.mutex = &parent->filter_mutex, .result = -1};
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, try_parent_mutex, &probe), 0);
	assert_int_equal(pthread_join(thread, NULL), 0);
	assert_int_equal(probe.result, expected);
}

/* ------------------------------------------------------------------------- */
/* cases */

static void null_source_and_name_log_once(void **state)
{
	(void)state;
	obs_source_t *filter = add_filter("alpha");

	capture_start();
	assert_null(obs_source_get_filter_by_name(NULL, "alpha"));
	capture_stop();
	assert_int_equal(log_count, 1);
	assert_int_equal(log_level, LOG_DEBUG);
	assert_string_equal(log_message, "obs_source_get_filter_by_name: Null 'source' parameter");

	/* The source is checked first. */
	capture_start();
	assert_null(obs_source_get_filter_by_name(NULL, NULL));
	capture_stop();
	assert_int_equal(log_count, 1);
	assert_string_equal(log_message, "obs_source_get_filter_by_name: Null 'source' parameter");

	capture_start();
	assert_null(obs_source_get_filter_by_name(parent, NULL));
	capture_stop();
	assert_int_equal(log_count, 1);
	assert_int_equal(log_level, LOG_DEBUG);
	assert_string_equal(log_message, "obs_source_get_filter_by_name: Null 'name' parameter");

	/* The filter is still listed, unreferenced by either failed call. */
	assert_int_equal(obs_source_filter_count(parent), 1);
	assert_ptr_equal(parent->filters.array[0], filter);
	assert_parent_mutex(0);
	obs_source_filter_remove(parent, filter);
}

static void the_filter_found_carries_one_reference(void **state)
{
	(void)state;
	obs_source_t *filter = add_filter("alpha");
	long listed = refs_of(filter);

	obs_source_t *found = obs_source_get_filter_by_name(parent, "alpha");
	assert_ptr_equal(found, filter);
	assert_int_equal(refs_of(filter), listed + 1);
	assert_parent_mutex(0);

	/* The reference is the caller's to drop. */
	obs_source_release(found);
	assert_int_equal(refs_of(filter), listed);
	obs_source_filter_remove(parent, filter);
}

static void the_first_match_in_list_order_wins(void **state)
{
	(void)state;
	obs_source_t *first = add_filter("same");
	obs_source_t *second = add_filter("same");
	/* Adding prepends: `second` is in front of `first`. */
	assert_ptr_equal(parent->filters.array[0], second);
	assert_ptr_equal(parent->filters.array[1], first);

	long first_refs = refs_of(first);
	long second_refs = refs_of(second);
	obs_source_t *found = obs_source_get_filter_by_name(parent, "same");
	assert_ptr_equal(found, second);
	assert_int_equal(refs_of(second), second_refs + 1);
	assert_int_equal(refs_of(first), first_refs);
	obs_source_release(found);
	assert_parent_mutex(0);

	obs_source_filter_remove(parent, first);
	obs_source_filter_remove(parent, second);
}

static void an_unknown_or_differently_cased_name_returns_null(void **state)
{
	(void)state;
	obs_source_t *filter = add_filter("alpha");
	long listed = refs_of(filter);

	capture_start();
	assert_null(obs_source_get_filter_by_name(parent, "delta"));
	assert_null(obs_source_get_filter_by_name(parent, "Alpha"));
	assert_null(obs_source_get_filter_by_name(parent, ""));
	capture_stop();
	assert_int_equal(log_count, 0);
	assert_int_equal(refs_of(filter), listed);
	assert_parent_mutex(0);
	obs_source_filter_remove(parent, filter);
}

/* An empty list answers NULL without a reference for any name. */
static void an_empty_list_finds_nothing(void **state)
{
	(void)state;
	assert_int_equal(obs_source_filter_count(parent), 0);
	assert_null(obs_source_get_filter_by_name(parent, "alpha"));
	assert_parent_mutex(0);
}

/* ------------------------------------------------------------------------- */

static int setup(void **unused)
{
	(void)unused;
	if (!obs_startup("en-US", NULL, NULL))
		return -1;
	obs_register_source(&parent_info);
	obs_register_source(&filter_info);
	parent = obs_source_create_private(parent_info.id, "parent", NULL);
	return parent ? 0 : -1;
}

static int teardown(void **unused)
{
	(void)unused;
	assert_int_equal(obs_source_filter_count(parent), 0);
	obs_source_release(parent);
	parent = NULL;
	obs_wait_for_destroy_queue();
	obs_shutdown();
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(null_source_and_name_log_once, setup, teardown),
		cmocka_unit_test_setup_teardown(the_filter_found_carries_one_reference, setup, teardown),
		cmocka_unit_test_setup_teardown(the_first_match_in_list_order_wins, setup, teardown),
		cmocka_unit_test_setup_teardown(an_unknown_or_differently_cased_name_returns_null, setup, teardown),
		cmocka_unit_test_setup_teardown(an_empty_list_finds_nothing, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
