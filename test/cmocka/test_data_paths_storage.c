/* Original-C storage characterization. Public API coverage is test_data_paths. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#define obs_core_data_paths_count fixture_data_paths_count
#define obs_core_data_path_at fixture_data_path_at
#define obs_add_data_path fixture_add_data_path
#define obs_remove_data_path fixture_remove_data_path
#include "libobs/obs-data-paths.c.h"
#undef obs_core_data_paths_count
#undef obs_core_data_path_at
#undef obs_add_data_path
#undef obs_remove_data_path
#include "libobs/obs-core-setup-rules.c.h"

/* These deprecated exports remain part of the compatibility contract. */
PRAGMA_WARN_PUSH
PRAGMA_DISABLE_DEPRECATION

static void ordered_owned_storage(void **state)
{
	(void)state;
	assert_int_equal(core_module_paths.num, 0);
	char caller[] = "first/";
	fixture_add_data_path(caller);
	fixture_add_data_path("middle/");
	fixture_add_data_path("first/");
	caller[0] = 'X';
	assert_int_equal(core_module_paths.num, 3);
	assert_string_equal(core_module_paths.array[0].array, "first/");
	assert_string_equal(core_module_paths.array[1].array, "middle/");
	assert_string_equal(core_module_paths.array[2].array, "first/");
	char *last = core_module_paths.array[2].array;
	assert_ptr_not_equal(last, core_module_paths.array[0].array);
	long allocations = bnum_allocs();
	assert_false(fixture_remove_data_path("missing/"));
	assert_int_equal(core_module_paths.num, 3);
	assert_int_equal(bnum_allocs(), allocations);
	assert_true(fixture_remove_data_path("first/"));
	assert_int_equal(bnum_allocs(), allocations - 1);
	assert_int_equal(core_module_paths.num, 2);
	assert_string_equal(core_module_paths.array[0].array, "middle/");
	assert_ptr_equal(core_module_paths.array[1].array, last);
	assert_true(fixture_remove_data_path("middle/"));
	assert_true(fixture_remove_data_path("first/"));
	assert_false(fixture_remove_data_path("first/"));
	assert_int_equal(core_module_paths.num, 0);
	da_free(core_module_paths);
}

static void null_and_empty_storage(void **state)
{
	(void)state;
	fixture_add_data_path(NULL);
	fixture_add_data_path("");
	assert_int_equal(core_module_paths.num, 2);
	assert_int_equal(core_module_paths.array[0].len, 0);
	assert_int_equal(core_module_paths.array[1].len, 0);
	assert_true(fixture_remove_data_path(""));
	assert_int_equal(core_module_paths.num, 1);
	assert_true(fixture_remove_data_path(NULL));
	assert_int_equal(core_module_paths.num, 0);
	assert_false(fixture_remove_data_path(NULL));
	da_free(core_module_paths);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(ordered_owned_storage),
		cmocka_unit_test(null_and_empty_storage),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}

PRAGMA_WARN_POP
