/* VST 2.x filter: a scene collection names the plug-in module by path
 * ("plugin_path"), and loading it runs the module's code. The filter must
 * load a module only from the plug-in folders its properties list is built
 * from (#6488). VstPathInsideDirs() makes that decision; the folders come
 * from VstPlatformSearchDirs() at run time, so the cases build their own
 * absolute folder under the temp directory, which is absolute on every
 * host. */

#include <filesystem>
#include <string>
#include <vector>

#include "plugins/obs-vst/headers/vst-path.hpp"

/* After the C++ headers: cmocka's fail() macro breaks libstdc++. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
extern "C" {
#include <cmocka.h>
}

namespace fs = std::filesystem;

static fs::path base()
{
	return fs::temp_directory_path() / "obs-vst-path-test";
}

static std::string at(const fs::path &p)
{
	return p.u8string();
}

static std::vector<std::string> folders()
{
	/* The Linux and Windows lists end their folders with a separator;
	 * VST_PATH entries may not. Both forms must work. */
	return {at(base() / "vst") + "/", at(base() / "lxvst")};
}

static void module_in_a_plugin_folder_loads(void **state)
{
	(void)state;
	assert_true(VstPathInsideDirs(at(base() / "vst" / "Gain.so"), folders()));
	assert_true(VstPathInsideDirs(at(base() / "vst" / "Vendor" / "Gain.so"), folders()));
	assert_true(VstPathInsideDirs(at(base() / "lxvst" / "Gain.so"), folders()));
}

static void module_elsewhere_is_refused(void **state)
{
	(void)state;
	assert_false(VstPathInsideDirs(at(base() / "Downloads" / "Gain.so"), folders()));
	/* A folder whose name only starts with a plug-in folder's name. */
	assert_false(VstPathInsideDirs(at(base() / "vst-extra" / "Gain.so"), folders()));
	assert_false(VstPathInsideDirs(at(base() / "lxvst2" / "Gain.so"), folders()));
}

static void dot_dot_cannot_climb_out(void **state)
{
	(void)state;
	assert_false(VstPathInsideDirs(at(base() / "vst") + "/../Downloads/Gain.so", folders()));
	assert_false(VstPathInsideDirs(at(base() / "vst") + "/Vendor/../../Gain.so", folders()));
}

static void relative_empty_and_folderless_paths_are_refused(void **state)
{
	(void)state;
	assert_false(VstPathInsideDirs("Gain.so", folders()));
	assert_false(VstPathInsideDirs("vst/Gain.so", folders()));
	assert_false(VstPathInsideDirs("", folders()));
	assert_false(VstPathInsideDirs(at(base() / "vst" / "Gain.so"), {}));
	assert_false(VstPathInsideDirs(at(base() / "vst" / "Gain.so"), {""}));
	/* The folder itself is not a module inside it. */
	assert_false(VstPathInsideDirs(at(base() / "vst"), folders()));
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(module_in_a_plugin_folder_loads),
		cmocka_unit_test(module_elsewhere_is_refused),
		cmocka_unit_test(dot_dot_cannot_climb_out),
		cmocka_unit_test(relative_empty_and_folderless_paths_are_refused),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
