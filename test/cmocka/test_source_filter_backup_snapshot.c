/* obs_source_backup_filters() through the public API only (#7921).
 *
 * The backup is one snapshot of the filter list: every filter that is on the
 * list when it starts, in list order. The plugins' save callbacks run without
 * the source's filter lock, so they may wait for a thread that uses the
 * filters of the same source, and what they or other threads change on the
 * list does not change the snapshot. A filter that is removed meanwhile stays
 * alive until it is saved. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <string.h>
#include <cmocka.h>

#include <obs.h>
#include <util/bmem.h>
#include <util/threading.h>

#define FILTERS 3
#define WAIT_MS 5000

enum change {
	CHANGE_NONE,
	CHANGE_REMOVE_LAST,
	CHANGE_REMOVE_FIRST,
	CHANGE_REORDER,
	CHANGE_ADD,
};

static const char *const names[FILTERS + 1] = {"alpha", "beta", "gamma", "delta"};

static obs_source_t *parent;
static obs_source_t *filters[FILTERS + 1];
/* The first FILTERS belong to the list of the parent only. */
static bool only_listed;
static char save_order[16];
static size_t save_count;
static volatile long destroyed;

static enum change change;
static bool change_in_thread;
static bool change_returned;
static os_event_t *change_done;

static const char *type_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "filter backup snapshot";
}

static void *data_create(obs_data_t *settings, obs_source_t *source)
{
	UNUSED_PARAMETER(settings);
	return source;
}

static void parent_destroy(void *data)
{
	UNUSED_PARAMETER(data);
}

static void filter_destroy(void *data)
{
	UNUSED_PARAMETER(data);
	os_atomic_inc_long(&destroyed);
}

/* Each change takes the filter lock of the parent. */
static void change_list(void)
{
	switch (change) {
	case CHANGE_NONE:
		obs_source_filter_get_index(parent, filters[0]);
		break;
	case CHANGE_REMOVE_LAST:
		obs_source_filter_remove(parent, filters[0]);
		break;
	case CHANGE_REMOVE_FIRST:
		obs_source_filter_remove(parent, filters[FILTERS - 1]);
		break;
	case CHANGE_REORDER:
		obs_source_filter_set_order(parent, filters[0], OBS_ORDER_MOVE_TOP);
		break;
	case CHANGE_ADD:
		obs_source_filter_add(parent, filters[FILTERS]);
		break;
	}
}

static void *change_thread(void *unused)
{
	UNUSED_PARAMETER(unused);
	change_list();
	os_event_signal(change_done);
	return NULL;
}

static void filter_save(void *data, obs_data_t *settings)
{
	static pthread_t thread;
	const bool first = save_count == 0;

	assert_true(save_count + 1 < sizeof(save_order));
	save_order[save_count++] = obs_source_get_name(data)[0];
	save_order[save_count] = '\0';
	obs_data_set_int(settings, "save_ordinal", (long long)save_count);

	if (!first)
		return;
	if (!change_in_thread) {
		change_list();
		return;
	}
	/* The backup must not hold the lock that the other thread needs. If it
	 * does, the wait ends and the other thread goes on after the backup. */
	assert_int_equal(pthread_create(&thread, NULL, change_thread, NULL), 0);
	change_returned = os_event_timedwait(change_done, WAIT_MS) == 0;
	pthread_detach(thread);
}

static const struct obs_source_info parent_info = {
	.id = "snapshot_parent",
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_AUDIO,
	.get_name = type_name,
	.create = data_create,
	.destroy = parent_destroy,
};

static const struct obs_source_info filter_info = {
	.id = "snapshot_filter",
	.type = OBS_SOURCE_TYPE_FILTER,
	.output_flags = OBS_SOURCE_AUDIO,
	.get_name = type_name,
	.create = data_create,
	.destroy = filter_destroy,
	.save = filter_save,
};

static void add_filters(size_t count)
{
	for (size_t i = 0; i < count; i++)
		obs_source_filter_add(parent, filters[i]);
	/* A disabled filter is saved too. */
	obs_source_set_enabled(filters[0], false);
}

/* The list started as filters[count - 1] .. filters[0], as each add goes to
 * the front. */
static void check_snapshot(obs_data_array_t *array, size_t count)
{
	assert_non_null(array);
	assert_int_equal(obs_data_array_count(array), count);
	assert_int_equal(save_count, count);
	for (size_t i = 0; i < count; i++) {
		const size_t index = count - i - 1;
		assert_int_equal(save_order[i], names[index][0]);
		obs_data_t *entry = obs_data_array_item(array, i);
		assert_non_null(entry);
		assert_string_equal(obs_data_get_string(entry, "name"), names[index]);
		assert_string_equal(obs_data_get_string(entry, "id"), filter_info.id);
		assert_string_equal(obs_data_get_string(entry, "versioned_id"), filter_info.id);
		assert_string_equal(obs_data_get_string(entry, "uuid"), obs_source_get_uuid(filters[index]));
		assert_int_equal(obs_data_get_bool(entry, "enabled"), index != 0);
		obs_data_t *settings = obs_data_get_obj(entry, "settings");
		assert_non_null(settings);
		assert_int_equal(obs_data_get_int(settings, "marker"), 10 + index);
		assert_int_equal(obs_data_get_int(settings, "save_ordinal"), i + 1);
		obs_data_release(settings);
		obs_data_release(entry);
	}
}

static void release_filters(void)
{
	for (size_t i = 0; i <= FILTERS; i++) {
		if (!only_listed || i == FILTERS)
			obs_source_release(filters[i]);
		filters[i] = NULL;
	}
}

static void check_contents(size_t count)
{
	add_filters(count);
	obs_data_array_t *array = obs_source_backup_filters(parent);
	check_snapshot(array, count);
	/* The backup does not change the list. */
	assert_int_equal(obs_source_filter_count(parent), count);
	for (size_t i = 0; i < count; i++)
		assert_int_equal(obs_source_filter_get_index(parent, filters[count - i - 1]), i);

	/* The array owns the saved objects, and an item outlives the array. */
	obs_data_t *held = obs_data_array_item(array, 0);
	release_filters();
	obs_source_release(parent);
	parent = NULL;
	obs_wait_for_destroy_queue();
	assert_int_equal(os_atomic_load_long(&destroyed), FILTERS + 1);
	obs_data_t *last = obs_data_array_item(array, count - 1);
	assert_string_equal(obs_data_get_string(last, "name"), "alpha");
	obs_data_release(last);
	obs_data_array_release(array);
	assert_string_equal(obs_data_get_string(held, "name"), names[count - 1]);
	obs_data_t *settings = obs_data_get_obj(held, "settings");
	assert_int_equal(obs_data_get_int(settings, "marker"), 10 + count - 1);
	obs_data_release(settings);
	obs_data_release(held);
}

static void one_filter_is_saved(void **state)
{
	UNUSED_PARAMETER(state);
	check_contents(1);
}

static void filters_are_saved_in_list_order(void **state)
{
	UNUSED_PARAMETER(state);
	check_contents(FILTERS);
}

/* bnum_allocs() sees a saved object that is not released only on the C reference:
 * the obs_data objects of the hybrid build are Rust memory. There, the parity
 * test filter_backup_parity.rs checks the reference count of each item. */
static void a_backup_keeps_no_references(void **state)
{
	UNUSED_PARAMETER(state);
	add_filters(FILTERS);
	/* The first save stores each filter's hotkey data. */
	obs_data_array_release(obs_source_backup_filters(parent));
	const long baseline = bnum_allocs();
	for (int i = 0; i < 4; i++) {
		save_count = 0;
		obs_data_array_t *array = obs_source_backup_filters(parent);
		assert_int_equal(obs_data_array_count(array), FILTERS);
		obs_data_array_release(array);
		assert_int_equal(bnum_allocs(), baseline);
	}
	release_filters();
	obs_source_release(parent);
	parent = NULL;
	obs_wait_for_destroy_queue();
	assert_int_equal(os_atomic_load_long(&destroyed), FILTERS + 1);
}

/* Only the list holds the filters, so a filter that is removed during the
 * backup lives as long as the backup needs it, and no longer. */
static void check_change(enum change wanted, bool in_thread, size_t left)
{
	char uuids[FILTERS][64];
	add_filters(FILTERS);
	for (size_t i = 0; i < FILTERS; i++)
		strncpy(uuids[i], obs_source_get_uuid(filters[i]), sizeof(uuids[i]) - 1)[sizeof(uuids[i]) - 1] = '\0';
	for (size_t i = 0; i < FILTERS; i++)
		obs_source_release(filters[i]);
	only_listed = true;

	change = wanted;
	change_in_thread = in_thread;
	obs_data_array_t *array = obs_source_backup_filters(parent);
	if (in_thread) {
		/* Without the lock during the save this is over already. */
		os_event_wait(change_done);
		assert_true(change_returned);
	}
	assert_string_equal(save_order, "gba");
	assert_int_equal(obs_data_array_count(array), FILTERS);
	for (size_t i = 0; i < FILTERS; i++) {
		obs_data_t *entry = obs_data_array_item(array, i);
		assert_string_equal(obs_data_get_string(entry, "name"), names[FILTERS - i - 1]);
		assert_string_equal(obs_data_get_string(entry, "uuid"), uuids[FILTERS - i - 1]);
		obs_data_release(entry);
	}
	obs_data_array_release(array);
	assert_int_equal(obs_source_filter_count(parent), left);
	obs_wait_for_destroy_queue();
	assert_int_equal(os_atomic_load_long(&destroyed), left < FILTERS ? 1 : 0);
}

static void another_thread_uses_the_filters_during_a_save(void **state)
{
	UNUSED_PARAMETER(state);
	check_change(CHANGE_NONE, true, FILTERS);
}

static void a_filter_removed_during_a_save_is_still_saved(void **state)
{
	UNUSED_PARAMETER(state);
	check_change(CHANGE_REMOVE_LAST, false, FILTERS - 1);
}

static void another_thread_removes_a_filter_that_is_not_saved_yet(void **state)
{
	UNUSED_PARAMETER(state);
	check_change(CHANGE_REMOVE_LAST, true, FILTERS - 1);
}

static void another_thread_removes_the_filter_that_is_being_saved(void **state)
{
	UNUSED_PARAMETER(state);
	check_change(CHANGE_REMOVE_FIRST, true, FILTERS - 1);
}

static void a_reorder_during_a_save_does_not_change_the_backup(void **state)
{
	UNUSED_PARAMETER(state);
	check_change(CHANGE_REORDER, true, FILTERS);
}

static void a_filter_added_during_a_save_is_not_in_the_backup(void **state)
{
	UNUSED_PARAMETER(state);
	check_change(CHANGE_ADD, true, FILTERS + 1);
}

static int setup(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_startup("en-US", NULL, NULL) || os_event_init(&change_done, OS_EVENT_TYPE_MANUAL) != 0)
		return -1;
	obs_register_source(&parent_info);
	obs_register_source(&filter_info);
	parent = obs_source_create_private(parent_info.id, "parent", NULL);
	for (size_t i = 0; i <= FILTERS; i++) {
		obs_data_t *settings = obs_data_create();
		obs_data_set_int(settings, "marker", (long long)(10 + i));
		filters[i] = obs_source_create_private(filter_info.id, names[i], settings);
		obs_data_release(settings);
		if (!filters[i])
			return -1;
	}
	only_listed = false;
	save_count = 0;
	save_order[0] = '\0';
	os_atomic_set_long(&destroyed, 0);
	change = CHANGE_NONE;
	change_in_thread = false;
	change_returned = false;
	return parent ? 0 : -1;
}

static int teardown(void **state)
{
	UNUSED_PARAMETER(state);
	release_filters();
	obs_source_release(parent);
	parent = NULL;
	obs_wait_for_destroy_queue();
	os_event_destroy(change_done);
	obs_shutdown();
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(one_filter_is_saved, setup, teardown),
		cmocka_unit_test_setup_teardown(filters_are_saved_in_list_order, setup, teardown),
		cmocka_unit_test_setup_teardown(a_backup_keeps_no_references, setup, teardown),
		cmocka_unit_test_setup_teardown(another_thread_uses_the_filters_during_a_save, setup, teardown),
		cmocka_unit_test_setup_teardown(a_filter_removed_during_a_save_is_still_saved, setup, teardown),
		cmocka_unit_test_setup_teardown(another_thread_removes_a_filter_that_is_not_saved_yet, setup, teardown),
		cmocka_unit_test_setup_teardown(another_thread_removes_the_filter_that_is_being_saved, setup, teardown),
		cmocka_unit_test_setup_teardown(a_reorder_during_a_save_does_not_change_the_backup, setup, teardown),
		cmocka_unit_test_setup_teardown(a_filter_added_during_a_save_is_not_in_the_backup, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
