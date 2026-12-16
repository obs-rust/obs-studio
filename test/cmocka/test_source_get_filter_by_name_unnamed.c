/* obs_source_get_filter_by_name() on a list holding a filter without a name
 * (#6485), through the real libobs ABI.
 *
 * obs_source_create_private() with a NULL name keeps a NULL context.name
 * (obs_context_name_dup() returns NULL for a private context without a
 * name), and obs_source_filter_add() attaches such a filter. The lookup
 * compared every filter's name with strcmp() and read address 0 once it
 * reached that filter: before a later match, or when nothing matched. Only
 * plugin code creates an unnamed filter, but obs-websocket's filter requests
 * and the Filters dialog look filters up by name on any source.
 *
 * What it pins:
 *
 *   - An unnamed filter never matches. A named filter after it is still
 *     found, with one strong reference for the caller; the unnamed filter
 *     gets none.
 *   - A name no filter has returns NULL and takes no reference, whether the
 *     unnamed filter is alone, first or last in the list.
 *   - filter_mutex is free after every call, and the list is unchanged. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>
#include "obs-internal.h"

static const char *probe_name(void *unused)
{
	(void)unused;
	return "filter by name unnamed probe";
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

/* A synchronous video input must report a size, or obs_register_source()
 * refuses it. */
static uint32_t probe_size(void *data)
{
	(void)data;
	return 0;
}

static const struct obs_source_info parent_info = {
	.id = "filter_by_name_unnamed_parent",
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_VIDEO,
	.get_name = probe_name,
	.create = probe_create,
	.destroy = probe_destroy,
	.get_width = probe_size,
	.get_height = probe_size,
};

static const struct obs_source_info filter_info = {
	.id = "filter_by_name_unnamed_filter",
	.type = OBS_SOURCE_TYPE_FILTER,
	.output_flags = OBS_SOURCE_VIDEO,
	.get_name = probe_name,
	.create = probe_create,
	.destroy = probe_destroy,
};

static obs_source_t *parent;

/* A filter added to the parent's list; the list holds its own reference.
 * obs_source_filter_add() inserts at index 0, so the newest filter is the
 * first one the lookup reaches. */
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

static void assert_parent_mutex_free(void)
{
	struct mutex_probe probe = {.mutex = &parent->filter_mutex, .result = -1};
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, try_parent_mutex, &probe), 0);
	assert_int_equal(pthread_join(thread, NULL), 0);
	assert_int_equal(probe.result, 0);
}

static void remove_all(obs_source_t *const *filters, size_t count)
{
	for (size_t i = 0; i < count; i++)
		obs_source_filter_remove(parent, filters[i]);
}

static void a_named_filter_after_an_unnamed_one_is_found(void **state)
{
	(void)state;
	/* Added last, the unnamed filter is first: the walk reaches it before the
	 * match. */
	obs_source_t *named = add_filter("named");
	obs_source_t *unnamed = add_filter(NULL);
	assert_ptr_equal(parent->filters.array[0], unnamed);
	assert_null(unnamed->context.name);
	const long unnamed_refs = refs_of(unnamed);
	const long named_refs = refs_of(named);

	obs_source_t *found = obs_source_get_filter_by_name(parent, "named");
	assert_ptr_equal(found, named);
	assert_int_equal(refs_of(named), named_refs + 1);
	assert_int_equal(refs_of(unnamed), unnamed_refs);
	assert_parent_mutex_free();
	obs_source_release(found);

	assert_int_equal(obs_source_filter_count(parent), 2);
	assert_ptr_equal(parent->filters.array[0], unnamed);
	assert_ptr_equal(parent->filters.array[1], named);

	obs_source_t *const filters[] = {unnamed, named};
	remove_all(filters, 2);
}

static void an_unknown_name_passes_an_unnamed_filter(void **state)
{
	(void)state;
	/* Alone, last and first: the walk reaches the unnamed filter every time. */
	obs_source_t *unnamed = add_filter(NULL);
	assert_null(obs_source_get_filter_by_name(parent, "missing"));
	assert_null(obs_source_get_filter_by_name(parent, ""));
	assert_parent_mutex_free();

	obs_source_t *named = add_filter("named");
	assert_ptr_equal(parent->filters.array[1], unnamed);
	assert_null(obs_source_get_filter_by_name(parent, "missing"));
	assert_parent_mutex_free();
	obs_source_filter_remove(parent, unnamed);

	unnamed = add_filter(NULL);
	assert_ptr_equal(parent->filters.array[0], unnamed);
	const long unnamed_refs = refs_of(unnamed);
	const long named_refs = refs_of(named);
	assert_null(obs_source_get_filter_by_name(parent, "missing"));
	assert_int_equal(refs_of(unnamed), unnamed_refs);
	assert_int_equal(refs_of(named), named_refs);
	assert_parent_mutex_free();

	obs_source_t *const filters[] = {named, unnamed};
	remove_all(filters, 2);
}

static int setup(void **unused)
{
	(void)unused;
	if (!obs_startup("en-US", NULL, NULL))
		return -1;
	obs_register_source(&parent_info);
	obs_register_source(&filter_info);
	parent = obs_source_create_private(parent_info.id, "parent", NULL);
	/* Registered, not a placeholder for an unknown id. */
	return parent && parent->info.get_width ? 0 : -1;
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
		cmocka_unit_test_setup_teardown(a_named_filter_after_an_unnamed_one_is_found, setup, teardown),
		cmocka_unit_test_setup_teardown(an_unknown_name_passes_an_unnamed_filter, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
