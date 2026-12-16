/* Scripts tool: loading a scene collection runs every script its
 * "scripts-tool" list names, with no prompt (#6488). A network path needs
 * no file on this computer, so the tool refuses one when a collection names
 * it. script_path_is_network() decides; it is plain string inspection, so
 * every host checks the Windows spellings too. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <cmocka.h>

#include "plugins/frontend-tools/script-path.h"

static void unc_paths_are_network(void **state)
{
	(void)state;
	assert_true(script_path_is_network("\\\\server\\share\\x.lua"));
	assert_true(script_path_is_network("//server/share/x.lua"));
	assert_true(script_path_is_network("\\/server/share/x.lua"));
	assert_true(script_path_is_network("/\\server\\share\\x.lua"));
}

static void long_unc_and_device_paths_are_network(void **state)
{
	(void)state;
	assert_true(script_path_is_network("\\\\?\\UNC\\server\\share\\x.lua"));
	assert_true(script_path_is_network("//?/unc/server/share/x.lua"));
	assert_true(script_path_is_network("\\\\.\\UNC\\server\\share\\x.lua"));
	assert_true(script_path_is_network("\\\\.\\pipe\\x.lua"));
	assert_true(script_path_is_network("\\\\?\\Volume{01234567-89ab-cdef-0123-456789abcdef}\\x.lua"));
}

static void local_paths_are_not_network(void **state)
{
	(void)state;
	assert_false(script_path_is_network("C:\\Users\\me\\scripts\\x.lua"));
	assert_false(script_path_is_network("C:/Users/me/scripts/x.lua"));
	assert_false(script_path_is_network("\\\\?\\C:\\Users\\me\\scripts\\x.lua"));
	assert_false(script_path_is_network("//?/c:/scripts/x.lua"));
	assert_false(script_path_is_network("/home/me/scripts/x.lua"));
	assert_false(script_path_is_network("/usr/share/obs/scripts/x.lua"));
	assert_false(script_path_is_network("\\scripts\\x.lua"));
	assert_false(script_path_is_network("./x.lua"));
	assert_false(script_path_is_network("x.lua"));
	assert_false(script_path_is_network("/"));
	assert_false(script_path_is_network(""));
	assert_false(script_path_is_network(NULL));
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(unc_paths_are_network),
		cmocka_unit_test(long_unc_and_device_paths_are_network),
		cmocka_unit_test(local_paths_are_not_network),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
