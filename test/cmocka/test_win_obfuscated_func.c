/* ms_get_obfuscated_func() (libobs/util/windows/obfuscate.c.h, #6773).
 *
 * The function copies the obfuscated name into a 128-byte buffer on the
 * stack, XORs it back with the key and asks GetProcAddress() for the result.
 * Plugins include util/windows/obfuscate.h and may pass their own names. The
 * cases pin:
 *
 *   - key 0 leaves a name as it is;
 *   - the name window-helpers passes for OpenProcess resolves to the real
 *     OpenProcess;
 *   - a name of 128 bytes or more (no room for it and its terminator) gives
 *     NULL, as GetProcAddress() does for a name it does not know, instead of
 *     a copy past the buffer;
 *   - the longest name that fits (127 bytes) still reaches GetProcAddress(),
 *     which knows no such export: NULL.
 *
 * The function is not exported from libobs, so this test compiles its source
 * into itself, as test_win_crash_sym_info does with the crash handler. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdlib.h>
#include <string.h>

#include "libobs/util/windows/obfuscate.c.h"

static HMODULE kernel32(void)
{
	HMODULE module = GetModuleHandleW(L"kernel32.dll");
	assert_non_null(module);
	return module;
}

static void key_zero_is_the_plain_name(void **state)
{
	(void)state;

	void *expected = (void *)GetProcAddress(kernel32(), "GetTickCount");
	assert_non_null(expected);
	assert_ptr_equal(ms_get_obfuscated_func(kernel32(), "GetTickCount", 0), expected);
}

static void window_helpers_name_is_open_process(void **state)
{
	(void)state;

	void *expected = (void *)GetProcAddress(kernel32(), "OpenProcess");
	assert_non_null(expected);
	assert_ptr_equal(ms_get_obfuscated_func(kernel32(), "B}caZyah`~q", 0x2D5BEBAF6DDULL), expected);
}

static char *name_of_length(size_t len)
{
	char *name = malloc(len + 1);
	assert_non_null(name);
	memset(name, 'A', len);
	name[len] = 0;
	return name;
}

static void long_names_give_null(void **state)
{
	(void)state;

	static const size_t lengths[] = {128, 129, 4096};
	for (size_t i = 0; i < sizeof(lengths) / sizeof(lengths[0]); i++) {
		char *name = name_of_length(lengths[i]);
		print_message("%zu bytes\n", lengths[i]);
		assert_null(ms_get_obfuscated_func(kernel32(), name, 0x0123456789ABCDEFULL));
		free(name);
	}
}

static void longest_fitting_name_is_looked_up(void **state)
{
	(void)state;

	char *name = name_of_length(127);
	assert_null(ms_get_obfuscated_func(kernel32(), name, 0));
	free(name);
}

static void null_name_gives_null(void **state)
{
	(void)state;

	assert_null(ms_get_obfuscated_func(kernel32(), NULL, 0));
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(key_zero_is_the_plain_name),
		cmocka_unit_test(window_helpers_name_is_open_process),
		cmocka_unit_test(longest_fitting_name_is_looked_up),
		cmocka_unit_test(long_names_give_null),
		cmocka_unit_test(null_name_gives_null),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
