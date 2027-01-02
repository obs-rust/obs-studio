#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <cmocka.h>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "vcam-extension.h"

#define EXTENSION_ID "io.github.obs_rust.OBSStudioRust.mac-camera-extension"
#define MESSAGE_KEY "Error.SystemExtension.NotIncluded=\""

static const char *const app_directories[] = {
	"/Contents",
	"/Contents/Library",
	"/Contents/Library/SystemExtensions",
	"/Contents/Library/SystemExtensions/" EXTENSION_ID ".systemextension",
	"/Contents/Library/SystemExtensions/" EXTENSION_ID ".systemextension/Contents",
};
#define APP_DIRECTORY_COUNT (sizeof(app_directories) / sizeof(app_directories[0]))
#define INFO_PLIST "/Contents/Library/SystemExtensions/" EXTENSION_ID ".systemextension/Contents/Info.plist"

struct app {
	char path[64];
};

static void app_file(const struct app *app, const char *name, char *path, size_t size)
{
	int length = snprintf(path, size, "%s%s", app->path, name);
	assert_true(length > 0 && (size_t)length < size);
}

static void add_directories(const struct app *app, size_t count)
{
	char path[512];
	for (size_t i = 0; i < count; i++) {
		app_file(app, app_directories[i], path, sizeof(path));
		assert_int_equal(mkdir(path, 0700), 0);
	}
}

static int make_app(void **state)
{
	static struct app app;
	strcpy(app.path, "/tmp/obs-vcam-app-XXXXXX");
	*state = &app;
	return mkdtemp(app.path) ? 0 : -1;
}

static int remove_app(void **state)
{
	const struct app *app = *state;
	char path[512];
	app_file(app, INFO_PLIST, path, sizeof(path));
	unlink(path);
	for (size_t i = APP_DIRECTORY_COUNT; i > 0; i--) {
		app_file(app, app_directories[i - 1], path, sizeof(path));
		rmdir(path);
	}
	return rmdir(app->path);
}

static void an_app_without_system_extensions_has_no_camera(void **state)
{
	const struct app *app = *state;
	assert_false(vcam_extension_bundled(app->path, EXTENSION_ID));
	add_directories(app, 3);
	assert_false(vcam_extension_bundled(app->path, EXTENSION_ID));
}

static void an_empty_extension_folder_is_no_camera(void **state)
{
	const struct app *app = *state;
	add_directories(app, APP_DIRECTORY_COUNT);
	assert_false(vcam_extension_bundled(app->path, EXTENSION_ID));
}

static void the_packaged_extension_is_found_by_its_identifier(void **state)
{
	const struct app *app = *state;
	char path[512];
	add_directories(app, APP_DIRECTORY_COUNT);
	app_file(app, INFO_PLIST, path, sizeof(path));
	FILE *plist = fopen(path, "w");
	assert_non_null(plist);
	assert_int_equal(fclose(plist), 0);

	assert_true(vcam_extension_bundled(app->path, EXTENSION_ID));
	assert_false(vcam_extension_bundled(app->path, "com.obsproject.obs-studio.mac-camera-extension"));
}

static void an_unknown_app_or_identifier_has_no_camera(void **state)
{
	(void)state;
	assert_false(vcam_extension_bundled(NULL, EXTENSION_ID));
	assert_false(vcam_extension_bundled("/Applications/OBS-Studio-Rust.app", NULL));
	assert_false(vcam_extension_bundled("/Applications/OBS-Studio-Rust.app", ""));
}

static void a_path_that_does_not_fit_has_no_camera(void **state)
{
	(void)state;
	char app[8192];
	/* volatile: gcc would otherwise warn about the truncation this tests. */
	volatile size_t length = sizeof(app) - 1;
	memset(app, 'a', length);
	app[0] = '/';
	app[length] = '\0';
	assert_false(vcam_extension_bundled(app, EXTENSION_ID));
}

/* The text has to name this app and its limitation, and not send the user to
 * an approval that nothing waits for. */
static void the_message_says_this_build_has_no_virtual_camera(void **state)
{
	(void)state;
	char line[1024];
	bool found = false;
	FILE *locale = fopen(VCAM_LOCALE, "r");
	assert_non_null(locale);
	while (!found && fgets(line, sizeof(line), locale)) {
		found = strncmp(line, MESSAGE_KEY, strlen(MESSAGE_KEY)) == 0;
	}
	fclose(locale);

	assert_true(found);
	assert_non_null(strstr(line, "This build of OBS-Studio-Rust does not include the virtual camera."));
	assert_null(strstr(line, "Please allow"));
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(an_app_without_system_extensions_has_no_camera, make_app, remove_app),
		cmocka_unit_test_setup_teardown(an_empty_extension_folder_is_no_camera, make_app, remove_app),
		cmocka_unit_test_setup_teardown(the_packaged_extension_is_found_by_its_identifier, make_app,
						remove_app),
		cmocka_unit_test(an_unknown_app_or_identifier_has_no_camera),
		cmocka_unit_test(a_path_that_does_not_fit_has_no_camera),
		cmocka_unit_test(the_message_says_this_build_has_no_virtual_camera),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
