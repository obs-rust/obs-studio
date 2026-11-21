/* Characterize the public data-path pair before its separate Rust swap. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <string.h>
#include <cmocka.h>
#include <obs.h>
#include <util/platform.h>

/* These deprecated exports remain part of the compatibility contract. */
PRAGMA_WARN_PUSH
PRAGMA_DISABLE_DEPRECATION

static void copied_bytes_and_duplicates_before_startup(void **state)
{
	(void)state;
	assert_false(obs_initialized());
	char caller[] = "data-path-copy/";
	obs_add_data_path(caller);
	caller[0] = 'X';
	obs_add_data_path("data-path-copy/");
	assert_false(obs_remove_data_path(caller));
	assert_false(obs_remove_data_path("data-path-missing/"));
	assert_true(obs_remove_data_path("data-path-copy/"));
	assert_true(obs_remove_data_path("data-path-copy/"));
	assert_false(obs_remove_data_path("data-path-copy/"));
	assert_false(obs_initialized());
}

static void null_and_empty_are_equal(void **state)
{
	(void)state;
	assert_false(obs_remove_data_path(NULL));
	obs_add_data_path(NULL);
	obs_add_data_path("");
	obs_add_data_path("data-path-nonempty/");
	/* Characterized, not endorsed: NULL is stored as an empty dstr and
	 * compares equal to an empty string. Each remove consumes one entry. */
	assert_true(obs_remove_data_path(""));
	assert_true(obs_remove_data_path(NULL));
	assert_false(obs_remove_data_path(""));
	assert_false(obs_remove_data_path(NULL));
	assert_true(obs_remove_data_path("data-path-nonempty/"));
}

static void expect_file(const char *expected)
{
	char *found = obs_find_data_file("data_paths_probe.txt");
	assert_non_null(found);
	assert_string_equal(found, expected);
	bfree(found);
}

static void ordered_insertion_and_first_removal(void **state)
{
	(void)state;
	char *baseline = obs_find_data_file("data_paths_probe.txt");
	if (baseline) {
		/* Some hosts return their framework Resources path even for a
		 * missing file. Added paths are unreachable there. */
		bfree(baseline);
		skip();
	}
	assert_int_not_equal(os_mkdirs("data_paths_a"), MKDIR_ERROR);
	assert_int_not_equal(os_mkdirs("data_paths_b"), MKDIR_ERROR);
	assert_true(os_quick_write_utf8_file("data_paths_a/data_paths_probe.txt", "a", 1, false));
	assert_true(os_quick_write_utf8_file("data_paths_b/data_paths_probe.txt", "b", 1, false));
	obs_add_data_path("data_paths_a/");
	obs_add_data_path("data_paths_b/");
	obs_add_data_path("data_paths_a/");
	expect_file("data_paths_a/data_paths_probe.txt");
	assert_false(obs_remove_data_path("data_paths_missing/"));
	expect_file("data_paths_a/data_paths_probe.txt");
	assert_true(obs_remove_data_path("data_paths_a/"));
	expect_file("data_paths_b/data_paths_probe.txt");
	assert_true(obs_remove_data_path("data_paths_b/"));
	expect_file("data_paths_a/data_paths_probe.txt");
	assert_true(obs_remove_data_path("data_paths_a/"));
	assert_false(obs_remove_data_path("data_paths_a/"));
	assert_null(obs_find_data_file("data_paths_probe.txt"));
	assert_int_equal(os_unlink("data_paths_a/data_paths_probe.txt"), 0);
	assert_int_equal(os_unlink("data_paths_b/data_paths_probe.txt"), 0);
	assert_int_equal(os_rmdir("data_paths_a"), 0);
	assert_int_equal(os_rmdir("data_paths_b"), 0);
}

static void paths_survive_startup_and_shutdown(void **state)
{
	(void)state;
	obs_add_data_path("data-path-before-startup/");
	assert_true(obs_startup("en-US", NULL, NULL));
	assert_true(obs_remove_data_path("data-path-before-startup/"));
	obs_add_data_path("data-path-during-startup/");
	obs_shutdown();
	assert_false(obs_initialized());
	assert_true(obs_remove_data_path("data-path-during-startup/"));
	obs_add_data_path("data-path-after-shutdown/");
	assert_true(obs_remove_data_path("data-path-after-shutdown/"));
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(copied_bytes_and_duplicates_before_startup),
		cmocka_unit_test(null_and_empty_are_equal),
		cmocka_unit_test(ordered_insertion_and_first_removal),
		cmocka_unit_test(paths_survive_startup_and_shutdown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}

PRAGMA_WARN_POP
