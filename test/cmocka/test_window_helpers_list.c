/* Characterization of the window helpers,
 * libobs/util/windows/window-helpers.c: the window list the window and game
 * capture property lists show, and the saved-window lookup their sources find
 * their window by.
 *
 * The four functions are EXPORTed, so this links libobs and calls them; it
 * does not compile the C source into itself. It runs only on Windows, where
 * real windows can be created with RegisterClassW() and CreateWindowExW().
 *
 * Every window this test makes belongs to the test binary, and
 * ms_get_window_exe() returns false for the current process, so such a window
 * never reaches the property list and never rates in a lookup. The cases
 * therefore assert that with a class name only this process has, the callback
 * that rejects everything, and the ms_check_window_property_setting() paths,
 * which need no window at all. A window of another process -- an internal
 * exe, a title, a UWP content child -- is Tier 3 only, over the oracle's fake
 * Win32 table.
 *
 * This file is frozen once the port lands: Tier 1 ports its assertions 1:1
 * and the port does not edit it. */
#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <setjmp.h>
#include <cmocka.h>

#include <windows.h>

#include "util/dstr.h"
#include "util/windows/window-helpers.h"

static HWND make_window(const wchar_t *class_name, const wchar_t *title, DWORD style, HWND parent)
{
	WNDCLASSW wc = {0};
	HINSTANCE instance = GetModuleHandleW(NULL);
	HWND window;

	wc.lpfnWndProc = DefWindowProcW;
	wc.hInstance = instance;
	wc.lpszClassName = class_name;

	if (!RegisterClassW(&wc) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS) {
		fprintf(stderr, "RegisterClassW(%ls) failed: %lu\n", class_name, GetLastError());
		return NULL;
	}

	window = CreateWindowExW(0, class_name, title, style, 0, 0, 100, 100, parent, NULL, instance, NULL);
	if (!window)
		fprintf(stderr, "CreateWindowExW(%ls) failed: %lu\n", class_name, GetLastError());
	return window;
}

static bool reject_all(const char *title, const char *window_class, const char *exe)
{
	UNUSED_PARAMETER(title);
	UNUSED_PARAMETER(window_class);
	UNUSED_PARAMETER(exe);
	return false;
}

/* ms_fill_window_list: a window of this process is not listed, whatever the
 * other processes on the machine contribute. */
static void characterize_fill_list_skips_own_window(void **state)
{
	obs_properties_t *ppts = obs_properties_create();
	obs_property_t *p;
	HWND window = make_window(L"ObsWindowHelpersListOwnProcess", L"ObsWindowHelpersListOwnTitle",
				  WS_OVERLAPPEDWINDOW, NULL);
	size_t count;
	bool found = false;

	UNUSED_PARAMETER(state);
	assert_non_null(window);

	p = obs_properties_add_list(ppts, "window", "Window", OBS_COMBO_TYPE_LIST, OBS_COMBO_FORMAT_STRING);
	ms_fill_window_list(p, INCLUDE_MINIMIZED, NULL);

	count = obs_property_list_item_count(p);
	for (size_t i = 0; i < count; i++) {
		const char *value = obs_property_list_item_string(p, i);
		const char *name = obs_property_list_item_name(p, i);

		if ((value && strstr(value, "ObsWindowHelpersListOwnProcess")) ||
		    (name && strstr(name, "ObsWindowHelpersListOwnTitle")))
			found = true;
	}

	assert_false(found);

	obs_properties_destroy(ppts);
	DestroyWindow(window);
}

/* ms_fill_window_list: a callback that rejects every window leaves the list
 * empty, so the callback runs before the entry is added. */
static void characterize_fill_list_callback_rejects(void **state)
{
	obs_properties_t *ppts = obs_properties_create();
	obs_property_t *p;

	UNUSED_PARAMETER(state);

	p = obs_properties_add_list(ppts, "window", "Window", OBS_COMBO_TYPE_LIST, OBS_COMBO_FORMAT_STRING);
	ms_fill_window_list(p, INCLUDE_MINIMIZED, reject_all);

	assert_int_equal(obs_property_list_item_count(p), 0);

	obs_properties_destroy(ppts);
}

/* ms_find_window and ms_find_window_top_level: a NULL class is no match, even
 * with a title and an exe. */
static void characterize_find_null_class_null(void **state)
{
	UNUSED_PARAMETER(state);

	assert_null(ms_find_window(INCLUDE_MINIMIZED, WINDOW_PRIORITY_CLASS, NULL, "title", "exe.exe"));
	assert_null(ms_find_window_top_level(INCLUDE_MINIMIZED, WINDOW_PRIORITY_CLASS, NULL, "title", "exe.exe"));
}

/* ms_find_window and ms_find_window_top_level: a window of this process does
 * not rate, so the only window of its class is not found. */
static void characterize_find_own_process_window_null(void **state)
{
	HWND window = make_window(L"ObsWindowHelpersListFindOwn", L"ObsWindowHelpersListFindOwnTitle",
				  WS_OVERLAPPEDWINDOW, NULL);

	UNUSED_PARAMETER(state);
	assert_non_null(window);

	assert_null(ms_find_window(INCLUDE_MINIMIZED, WINDOW_PRIORITY_CLASS, "ObsWindowHelpersListFindOwn",
				   "ObsWindowHelpersListFindOwnTitle", "app.exe"));
	assert_null(ms_find_window_top_level(INCLUDE_MINIMIZED, WINDOW_PRIORITY_CLASS, "ObsWindowHelpersListFindOwn",
					     "ObsWindowHelpersListFindOwnTitle", "app.exe"));

	DestroyWindow(window);
}

/* ms_check_window_property_setting: the setting's value is already an item's
 * value, so nothing is inserted. */
static void characterize_check_setting_match_false(void **state)
{
	obs_properties_t *ppts = obs_properties_create();
	obs_data_t *settings = obs_data_create();
	obs_property_t *p;

	UNUSED_PARAMETER(state);

	p = obs_properties_add_list(ppts, "window", "Window", OBS_COMBO_TYPE_LIST, OBS_COMBO_FORMAT_STRING);
	obs_property_list_add_string(p, "[app.exe]: MyTitle", "MyTitle:MyClass:app.exe");
	obs_data_set_string(settings, "window", "MyTitle:MyClass:app.exe");

	assert_false(ms_check_window_property_setting(ppts, p, settings, "window", 0));
	assert_int_equal(obs_property_list_item_count(p), 1);

	obs_data_release(settings);
	obs_properties_destroy(ppts);
}

/* ms_check_window_property_setting: an empty setting is no match and is not
 * inserted. */
static void characterize_check_setting_empty_false(void **state)
{
	obs_properties_t *ppts = obs_properties_create();
	obs_data_t *settings = obs_data_create();
	obs_property_t *p;

	UNUSED_PARAMETER(state);

	p = obs_properties_add_list(ppts, "window", "Window", OBS_COMBO_TYPE_LIST, OBS_COMBO_FORMAT_STRING);
	obs_property_list_add_string(p, "[app.exe]: MyTitle", "MyTitle:MyClass:app.exe");
	obs_data_set_string(settings, "window", "");

	assert_false(ms_check_window_property_setting(ppts, p, settings, "window", 0));
	assert_int_equal(obs_property_list_item_count(p), 1);

	obs_data_release(settings);
	obs_properties_destroy(ppts);
}

/* ms_check_window_property_setting: an unmatched saved window is inserted at
 * idx, named "[exe]: title" from its decoded fields, and disabled, while the
 * value it stores stays encoded. */
static void characterize_check_setting_inserts_preserved_true(void **state)
{
	obs_properties_t *ppts = obs_properties_create();
	obs_data_t *settings = obs_data_create();
	obs_property_t *p;

	UNUSED_PARAMETER(state);

	p = obs_properties_add_list(ppts, "window", "Window", OBS_COMBO_TYPE_LIST, OBS_COMBO_FORMAT_STRING);
	obs_property_list_add_string(p, "[other.exe]: Other", "Other:OtherClass:other.exe");
	obs_data_set_string(settings, "window", "My#3ATitle:My#22Class:app.exe");

	assert_true(ms_check_window_property_setting(ppts, p, settings, "window", 0));
	assert_int_equal(obs_property_list_item_count(p), 2);
	assert_string_equal(obs_property_list_item_name(p, 0), "[app.exe]: My:Title");
	assert_string_equal(obs_property_list_item_string(p, 0), "My#3ATitle:My#22Class:app.exe");
	assert_true(obs_property_list_item_disabled(p, 0));
	assert_string_equal(obs_property_list_item_string(p, 1), "Other:OtherClass:other.exe");
	assert_false(obs_property_list_item_disabled(p, 1));

	obs_data_release(settings);
	obs_properties_destroy(ppts);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(characterize_fill_list_skips_own_window),
		cmocka_unit_test(characterize_fill_list_callback_rejects),
		cmocka_unit_test(characterize_find_null_class_null),
		cmocka_unit_test(characterize_find_own_process_window_null),
		cmocka_unit_test(characterize_check_setting_match_false),
		cmocka_unit_test(characterize_check_setting_empty_false),
		cmocka_unit_test(characterize_check_setting_inserts_preserved_true),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
