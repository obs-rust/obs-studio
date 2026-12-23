/* SPDX-License-Identifier: GPL-2.0-or-later */
/* Regression tests for Windows game-capture / ipc-util NULL & allocation guards:
 * - obs-rust/obs-studio#7540: create_inject_process() must validate converted
 *   wide paths, handle malloc failure, and handle swprintf errors without
 *   passing NULL to swprintf/CreateProcessW or leaking buffers.
 * - obs-rust/obs-studio#7541: ipc_pipe_internal_ensure_capacity() /
 *   ipc_pipe_internal_append_bytes() must preserve the existing buffer and
 *   capacity on realloc failure instead of overwriting read_data with NULL,
 *   bumping capacity, and calling memcpy into NULL. */

#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <setjmp.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>

#include <cmocka.h>

#include "plugins/win-capture/inject-process-cmdline.h"
#include "shared/ipc-util/ipc-util/pipe-buffer.h"

/* ------------------------------------------------------------------------- */
/* Test allocator stubs                                                      */

static int g_realloc_calls = 0;
static int g_alloc_calls = 0;
static int g_free_calls = 0;
static void *g_last_freed = NULL;

static void reset_counters(void)
{
	g_realloc_calls = 0;
	g_alloc_calls = 0;
	g_free_calls = 0;
	g_last_freed = NULL;
}

static void *counting_realloc(void *ptr, size_t size)
{
	g_realloc_calls++;
	return realloc(ptr, size);
}

static void *failing_realloc(void *ptr, size_t size)
{
	(void)ptr;
	(void)size;
	g_realloc_calls++;
	return NULL;
}

static void *counting_alloc(size_t size)
{
	g_alloc_calls++;
	return malloc(size);
}

static void *failing_alloc(size_t size)
{
	(void)size;
	g_alloc_calls++;
	return NULL;
}

static void counting_free(void *ptr)
{
	g_free_calls++;
	g_last_freed = ptr;
	free(ptr);
}

/* ------------------------------------------------------------------------- */
/* #7541: ipc-util pipe buffer growth & append tests                         */

static void test_ipc_buffer_normal_growth_and_reuse(void **state)
{
	(void)state;
	reset_counters();

	uint8_t *read_data = NULL;
	size_t size = 0;
	size_t capacity = 0;

	const uint8_t first[] = {'h', 'e', 'l', 'l', 'o'};
	const uint8_t second[] = {' ', 'w', 'o', 'r', 'l', 'd'};
	const uint8_t third[] = {'o', 'b', 's'};

	assert_true(ipc_pipe_buffer_append_bytes_with(&read_data, &size, &capacity, first, sizeof(first),
						      counting_realloc));
	assert_non_null(read_data);
	assert_int_equal((int)size, 5);
	assert_true(capacity >= 5);
	assert_memory_equal(read_data, first, sizeof(first));

	assert_true(ipc_pipe_buffer_append_bytes_with(&read_data, &size, &capacity, second, sizeof(second),
						      counting_realloc));
	assert_int_equal((int)size, 11);
	assert_true(capacity >= 11);
	assert_memory_equal(read_data, "hello world", 11);

	/* Zero-length append is a safe no-op even with NULL bytes pointer. */
	assert_true(ipc_pipe_buffer_append_bytes_with(&read_data, &size, &capacity, NULL, 0, counting_realloc));
	assert_int_equal((int)size, 11);

	/* Reusing existing capacity after resetting size does not call realloc. */
	int calls_before = g_realloc_calls;
	size = 0;
	assert_true(ipc_pipe_buffer_append_bytes_with(&read_data, &size, &capacity, third, sizeof(third),
						      counting_realloc));
	assert_int_equal(g_realloc_calls, calls_before);
	assert_int_equal((int)size, 3);
	assert_memory_equal(read_data, third, sizeof(third));

	free(read_data);
}

static void test_ipc_ensure_capacity_preserves_buffer_on_realloc_failure(void **state)
{
	(void)state;
	reset_counters();

	uint8_t *original = (uint8_t *)malloc(16);
	assert_non_null(original);
	memcpy(original, "0123456789abcdef", 16);

	uint8_t *read_data = original;
	size_t capacity = 16;

	bool ok = ipc_pipe_buffer_ensure_capacity_with(&read_data, &capacity, 64, failing_realloc);
	assert_false(ok);
	assert_int_equal(g_realloc_calls, 1);
	assert_ptr_equal(read_data, original);
	assert_int_equal((int)capacity, 16);
	assert_memory_equal(original, "0123456789abcdef", 16);

	free(original);
}

static void test_ipc_append_bytes_handles_realloc_failure_without_null_memcpy(void **state)
{
	(void)state;
	reset_counters();

	/* Existing buffer: must preserve pointer, size, capacity, and contents. */
	uint8_t *original = (uint8_t *)malloc(8);
	assert_non_null(original);
	memcpy(original, "abcdefgh", 8);

	uint8_t *read_data = original;
	size_t size = 8;
	size_t capacity = 8;
	const uint8_t extra[] = {'0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'a', 'b', 'c', 'd', 'e', 'f'};

	bool ok = ipc_pipe_buffer_append_bytes_with(&read_data, &size, &capacity, extra, sizeof(extra),
						    failing_realloc);
	assert_false(ok);
	assert_ptr_equal(read_data, original);
	assert_int_equal((int)size, 8);
	assert_int_equal((int)capacity, 8);
	assert_memory_equal(original, "abcdefgh", 8);

	free(original);

	/* Empty buffer (read_data == NULL): must fail cleanly without memcpy into NULL. */
	uint8_t *empty_buf = NULL;
	size_t empty_size = 0;
	size_t empty_cap = 0;
	ok = ipc_pipe_buffer_append_bytes_with(&empty_buf, &empty_size, &empty_cap, extra, sizeof(extra),
					       failing_realloc);
	assert_false(ok);
	assert_null(empty_buf);
	assert_int_equal((int)empty_size, 0);
	assert_int_equal((int)empty_cap, 0);
}

static void test_ipc_append_bytes_rejects_overflow_and_invalid_args(void **state)
{
	(void)state;
	reset_counters();

	uint8_t *original = (uint8_t *)malloc(8);
	assert_non_null(original);
	uint8_t *read_data = original;
	size_t size = SIZE_MAX - 2;
	size_t capacity = 8;
	const uint8_t extra[] = {'1', '2', '3', '4', '5', '6', '7', '8'};

	assert_false(ipc_pipe_buffer_append_bytes_with(&read_data, &size, &capacity, extra, sizeof(extra),
						       counting_realloc));
	assert_int_equal(g_realloc_calls, 0);
	assert_ptr_equal(read_data, original);
	assert_true(size == SIZE_MAX - 2);
	assert_int_equal((int)capacity, 8);

	/* Non-zero count with NULL source pointer must fail cleanly. */
	size = 0;
	assert_false(ipc_pipe_buffer_append_bytes_with(&read_data, &size, &capacity, NULL, 4, counting_realloc));
	assert_int_equal((int)size, 0);

	/* NULL state pointers must fail cleanly. */
	assert_false(ipc_pipe_buffer_ensure_capacity_with(NULL, &capacity, 16, counting_realloc));
	assert_false(ipc_pipe_buffer_ensure_capacity_with(&read_data, NULL, 16, counting_realloc));
	assert_false(ipc_pipe_buffer_ensure_capacity_with(&read_data, &capacity, 16, NULL));
	assert_false(ipc_pipe_buffer_append_bytes_with(NULL, &size, &capacity, extra, 4, counting_realloc));
	assert_false(ipc_pipe_buffer_append_bytes_with(&read_data, NULL, &capacity, extra, 4, counting_realloc));
	assert_false(ipc_pipe_buffer_append_bytes_with(&read_data, &size, NULL, extra, 4, counting_realloc));
	assert_false(ipc_pipe_buffer_append_bytes_with(&read_data, &size, &capacity, extra, 4, NULL));

	free(original);
}

/* ------------------------------------------------------------------------- */
/* #7540: win-capture inject-helper command line NULL & allocation tests     */

static void test_inject_cmdline_formats_valid_paths(void **state)
{
	(void)state;
	reset_counters();

	const wchar_t *inject = L"C:\\obs\\inject-helper64.exe";
	const wchar_t *hook = L"C:\\obs\\graphics-hook64.dll";

	wchar_t *cmd = obs_gc_build_inject_command_line_with(inject, hook, false, 12345UL, OBS_GC_INJECT_CMDLINE_MAX,
							     counting_alloc, counting_free);
	assert_non_null(cmd);
	assert_int_equal(wcscmp(cmd, L"\"C:\\obs\\inject-helper64.exe\" \"C:\\obs\\graphics-hook64.dll\" 0 12345"), 0);
	free(cmd);

	cmd = obs_gc_build_inject_command_line_with(inject, hook, true, 67890UL, OBS_GC_INJECT_CMDLINE_MAX,
						    counting_alloc, counting_free);
	assert_non_null(cmd);
	assert_int_equal(wcscmp(cmd, L"\"C:\\obs\\inject-helper64.exe\" \"C:\\obs\\graphics-hook64.dll\" 1 67890"), 0);
	free(cmd);
}

static void test_inject_cmdline_rejects_null_and_empty_paths(void **state)
{
	(void)state;
	reset_counters();

	const wchar_t *inject = L"C:\\obs\\inject-helper64.exe";
	const wchar_t *hook = L"C:\\obs\\graphics-hook64.dll";

	wchar_t *cmd = obs_gc_build_inject_command_line_with(NULL, hook, false, 42UL, OBS_GC_INJECT_CMDLINE_MAX,
							     counting_alloc, counting_free);
	assert_null(cmd);

	cmd = obs_gc_build_inject_command_line_with(inject, NULL, false, 42UL, OBS_GC_INJECT_CMDLINE_MAX,
						    counting_alloc, counting_free);
	assert_null(cmd);

	cmd = obs_gc_build_inject_command_line_with(NULL, NULL, true, 42UL, OBS_GC_INJECT_CMDLINE_MAX, counting_alloc,
						    counting_free);
	assert_null(cmd);

	cmd = obs_gc_build_inject_command_line_with(L"", hook, false, 42UL, OBS_GC_INJECT_CMDLINE_MAX, counting_alloc,
						    counting_free);
	assert_null(cmd);

	cmd = obs_gc_build_inject_command_line_with(inject, L"", false, 42UL, OBS_GC_INJECT_CMDLINE_MAX, counting_alloc,
						    counting_free);
	assert_null(cmd);

	/* Validation must bail out before allocating any command-line buffer. */
	assert_int_equal(g_alloc_calls, 0);
}

static void test_inject_cmdline_handles_malloc_failure(void **state)
{
	(void)state;
	reset_counters();

	const wchar_t *inject = L"C:\\obs\\inject-helper64.exe";
	const wchar_t *hook = L"C:\\obs\\graphics-hook64.dll";

	wchar_t *cmd = obs_gc_build_inject_command_line_with(inject, hook, false, 100UL, OBS_GC_INJECT_CMDLINE_MAX,
							     failing_alloc, counting_free);
	assert_null(cmd);
	assert_int_equal(g_alloc_calls, 1);
	assert_int_equal(g_free_calls, 0);
}

static void test_inject_cmdline_rejects_truncation_and_frees_buffer(void **state)
{
	(void)state;
	reset_counters();

	const wchar_t *inject = L"C:\\obs\\inject-helper64.exe";
	const wchar_t *hook = L"C:\\obs\\graphics-hook64.dll";

	/* Buffer too small for formatted command line: must fail and free allocation. */
	wchar_t *cmd = obs_gc_build_inject_command_line_with(inject, hook, false, 100UL, 16, counting_alloc,
							     counting_free);
	assert_null(cmd);
	assert_int_equal(g_alloc_calls, 1);
	assert_int_equal(g_free_calls, 1);
	assert_non_null(g_last_freed);

	/* Zero capacity or byte-size overflow must bail out before calling alloc_fn. */
	reset_counters();
	assert_null(obs_gc_build_inject_command_line_with(inject, hook, false, 100UL, 0, counting_alloc,
							  counting_free));
	assert_null(obs_gc_build_inject_command_line_with(inject, hook, false, 100UL, SIZE_MAX, counting_alloc,
							  counting_free));
	assert_null(obs_gc_build_inject_command_line_with(inject, hook, false, 100UL, OBS_GC_INJECT_CMDLINE_MAX, NULL,
							  counting_free));
	assert_null(obs_gc_build_inject_command_line_with(inject, hook, false, 100UL, OBS_GC_INJECT_CMDLINE_MAX,
							  counting_alloc, NULL));
	assert_int_equal(g_alloc_calls, 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_ipc_buffer_normal_growth_and_reuse),
		cmocka_unit_test(test_ipc_ensure_capacity_preserves_buffer_on_realloc_failure),
		cmocka_unit_test(test_ipc_append_bytes_handles_realloc_failure_without_null_memcpy),
		cmocka_unit_test(test_ipc_append_bytes_rejects_overflow_and_invalid_args),
		cmocka_unit_test(test_inject_cmdline_formats_valid_paths),
		cmocka_unit_test(test_inject_cmdline_rejects_null_and_empty_paths),
		cmocka_unit_test(test_inject_cmdline_handles_malloc_failure),
		cmocka_unit_test(test_inject_cmdline_rejects_truncation_and_frees_buffer),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
