#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <obs-data.h>
#include <util/bmem.h>

/*
 * Characterization tests for obs-data reference counts (#7785). They pin the
 * public ownership rules shared by the C reference and hybrid implementations:
 * an addref or newref adds an owned reference, a release drops one, setters
 * keep their own reference to a child, and getters return an owned reference.
 * Every case ends with bnum_allocs() back at its starting value.
 */

static void test_data_addref(void **state)
{
	obs_data_t *data;
	long base;

	UNUSED_PARAMETER(state);

	base = bnum_allocs();

	data = obs_data_create();
	assert_non_null(data);
	obs_data_set_int(data, "count", 7);
	obs_data_set_string(data, "label", "hello");

	obs_data_addref(data);
	obs_data_release(data);

	/* The remaining reference keeps the values and JSON readable. */
	assert_int_equal(obs_data_get_int(data, "count"), 7);
	assert_string_equal(obs_data_get_string(data, "label"), "hello");
	assert_string_equal(obs_data_get_json(data), "{\"count\":7,\"label\":\"hello\"}");

	obs_data_release(data);
	assert_int_equal(bnum_allocs(), base);
}

static void test_data_newref(void **state)
{
	obs_data_t *data;
	obs_data_t *again;
	obs_data_t *fresh;
	long base;

	UNUSED_PARAMETER(state);

	base = bnum_allocs();

	data = obs_data_create();
	assert_non_null(data);
	obs_data_set_string(data, "name", "shared");

	again = obs_data_newref(data);
	assert_ptr_equal(again, data);

	/* Releasing the original reference leaves the newref reference. */
	obs_data_release(data);
	assert_string_equal(obs_data_get_string(again, "name"), "shared");
	assert_string_equal(obs_data_get_json(again), "{\"name\":\"shared\"}");
	obs_data_release(again);

	/* newref(NULL) creates a fresh object. */
	fresh = obs_data_newref(NULL);
	assert_non_null(fresh);
	obs_data_set_int(fresh, "fresh", 1);
	assert_int_equal(obs_data_get_int(fresh, "fresh"), 1);
	assert_string_equal(obs_data_get_json(fresh), "{\"fresh\":1}");
	obs_data_release(fresh);

	assert_int_equal(bnum_allocs(), base);
}

static void test_array_addref(void **state)
{
	obs_data_array_t *array;
	obs_data_t *child;
	obs_data_t *got;
	long base;

	UNUSED_PARAMETER(state);

	base = bnum_allocs();

	array = obs_data_array_create();
	assert_non_null(array);
	child = obs_data_create();
	assert_non_null(child);
	obs_data_set_string(child, "name", "first");
	obs_data_array_push_back(array, child);
	obs_data_release(child);

	obs_data_array_addref(array);
	obs_data_array_release(array);

	/* The remaining reference keeps the count and child readable. */
	assert_int_equal(obs_data_array_count(array), 1);
	got = obs_data_array_item(array, 0);
	assert_non_null(got);
	assert_string_equal(obs_data_get_string(got, "name"), "first");
	obs_data_release(got);

	obs_data_array_release(array);
	assert_int_equal(bnum_allocs(), base);
}

static void test_object_child_outlives_parent(void **state)
{
	obs_data_t *parent;
	obs_data_t *child;
	obs_data_t *fetched;
	long base;

	UNUSED_PARAMETER(state);

	base = bnum_allocs();

	/* The caller's own child reference outlives the parent. */
	parent = obs_data_create();
	child = obs_data_create();
	assert_non_null(parent);
	assert_non_null(child);
	obs_data_set_int(child, "size", 3);
	obs_data_set_string(child, "name", "inner");
	obs_data_set_obj(parent, "child", child);

	obs_data_release(parent);
	assert_int_equal(obs_data_get_int(child, "size"), 3);
	assert_string_equal(obs_data_get_string(child, "name"), "inner");
	assert_string_equal(obs_data_get_json(child), "{\"size\":3,\"name\":\"inner\"}");
	obs_data_release(child);

	/* A reference returned by obs_data_get_obj() also outlives the parent. */
	parent = obs_data_create();
	child = obs_data_create();
	assert_non_null(parent);
	assert_non_null(child);
	obs_data_set_string(child, "name", "fetched");
	obs_data_set_obj(parent, "child", child);
	fetched = obs_data_get_obj(parent, "child");
	assert_non_null(fetched);
	assert_ptr_equal(fetched, child);
	obs_data_release(child);
	obs_data_release(parent);

	assert_string_equal(obs_data_get_string(fetched, "name"), "fetched");
	assert_string_equal(obs_data_get_json(fetched), "{\"name\":\"fetched\"}");
	obs_data_release(fetched);

	assert_int_equal(bnum_allocs(), base);
}

static void test_array_child_outlives_parent(void **state)
{
	obs_data_t *parent;
	obs_data_array_t *array;
	obs_data_array_t *fetched;
	obs_data_t *item;
	obs_data_t *got;
	long base;

	UNUSED_PARAMETER(state);

	base = bnum_allocs();

	/* The caller's own array reference outlives the parent. */
	parent = obs_data_create();
	array = obs_data_array_create();
	item = obs_data_create();
	assert_non_null(parent);
	assert_non_null(array);
	assert_non_null(item);
	obs_data_set_int(item, "n", 1);
	obs_data_array_push_back(array, item);
	obs_data_release(item);
	obs_data_set_array(parent, "list", array);

	obs_data_release(parent);
	assert_int_equal(obs_data_array_count(array), 1);
	got = obs_data_array_item(array, 0);
	assert_non_null(got);
	assert_int_equal(obs_data_get_int(got, "n"), 1);
	obs_data_release(got);
	obs_data_array_release(array);

	/* A reference returned by obs_data_get_array() also outlives both. */
	parent = obs_data_create();
	array = obs_data_array_create();
	item = obs_data_create();
	assert_non_null(parent);
	assert_non_null(array);
	assert_non_null(item);
	obs_data_set_int(item, "n", 2);
	obs_data_array_push_back(array, item);
	obs_data_release(item);
	obs_data_set_array(parent, "list", array);
	fetched = obs_data_get_array(parent, "list");
	assert_non_null(fetched);
	assert_ptr_equal(fetched, array);
	obs_data_array_release(array);
	obs_data_release(parent);

	assert_int_equal(obs_data_array_count(fetched), 1);
	got = obs_data_array_item(fetched, 0);
	assert_non_null(got);
	assert_int_equal(obs_data_get_int(got, "n"), 2);
	obs_data_release(got);
	obs_data_array_release(fetched);

	assert_int_equal(bnum_allocs(), base);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_data_addref),
		cmocka_unit_test(test_data_newref),
		cmocka_unit_test(test_array_addref),
		cmocka_unit_test(test_object_child_outlives_parent),
		cmocka_unit_test(test_array_child_outlives_parent),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
