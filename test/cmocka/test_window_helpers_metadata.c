/* Characterization of the window helpers' metadata functions, split from
 * libobs/util/windows/window-helpers.c to
 * libobs/util/windows/window-helpers-metadata.c: the saved window string
 * codec, the exe/title/class reads, and the UWP class and child tests.
 *
 * The six functions are EXPORTed, so this links libobs and calls them; it does
 * not compile the C source into itself. It runs only on Windows, where real
 * windows can be created with RegisterClassW() and CreateWindowExW().
 *
 * Two success paths need a window owned by another process and are therefore
 * Tier 3 only: ms_get_window_exe() finding the basename, and
 * ms_get_uwp_actual_window() finding a child with a different process id. The
 * failure paths that need a real window are covered here.
 *
 * This file is frozen once the port lands: Tier 1 ports its assertions 1:1 and
 * the port does not edit it. */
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

#define SENTINEL "sentinel"

static void expect_dstr(const struct dstr *str, const char *expected)
{
	assert_non_null(str->array);
	assert_int_equal(str->len, strlen(expected));
	assert_string_equal(str->array, expected);
}

static HWND make_window(const wchar_t *class_name, const wchar_t *title, WNDPROC proc)
{
	WNDCLASSW wc = {0};
	HINSTANCE instance = GetModuleHandleW(NULL);
	HWND window;

	wc.lpfnWndProc = proc ? proc : DefWindowProcW;
	wc.hInstance = instance;
	wc.lpszClassName = class_name;

	if (!RegisterClassW(&wc) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS) {
		fprintf(stderr, "RegisterClassW(%ls) failed: %lu\n", class_name, GetLastError());
		return NULL;
	}

	window = CreateWindowExW(0, class_name, title, WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, NULL, NULL, instance, NULL);
	if (!window)
		fprintf(stderr, "CreateWindowExW(%ls) failed: %lu\n", class_name, GetLastError());
	return window;
}

static LRESULT CALLBACK no_text_proc(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam)
{
	switch (message) {
	case WM_GETTEXTLENGTH:
		return 4;
	case WM_GETTEXT:
		return 0;
	default:
		return DefWindowProcW(hwnd, message, wparam, lparam);
	}
}

/* ms_build_window_strings: null, too few fields, empty fields, extra fields,
 * escapes, and the title/class/exe parameter order. */
static void characterize_build_strings_null_three_nulls(void **state)
{
	char *window_class = (char *)0x1;
	char *title = (char *)0x1;
	char *exe = (char *)0x1;

	UNUSED_PARAMETER(state);
	ms_build_window_strings(NULL, &window_class, &title, &exe);

	assert_null(window_class);
	assert_null(title);
	assert_null(exe);
}

static void characterize_build_strings_two_fields_nothing(void **state)
{
	char *window_class = (char *)0x1;
	char *title = (char *)0x1;
	char *exe = (char *)0x1;

	UNUSED_PARAMETER(state);
	ms_build_window_strings("title:class", &window_class, &title, &exe);
	assert_null(window_class);
	assert_null(title);
	assert_null(exe);
}

static void characterize_build_strings_three_fields(void **state)
{
	char *window_class = NULL;
	char *title = NULL;
	char *exe = NULL;

	UNUSED_PARAMETER(state);
	ms_build_window_strings("title:class:exe", &window_class, &title, &exe);

	assert_string_equal(title, "title");
	assert_string_equal(window_class, "class");
	assert_string_equal(exe, "exe");

	bfree(window_class);
	bfree(title);
	bfree(exe);
}

static void characterize_build_strings_empty_fields(void **state)
{
	char *window_class = (char *)0x1;
	char *title = (char *)0x1;
	char *exe = (char *)0x1;

	UNUSED_PARAMETER(state);
	ms_build_window_strings("::", &window_class, &title, &exe);

	assert_null(window_class);
	assert_null(title);
	assert_null(exe);
}

static void characterize_build_strings_extra_fields(void **state)
{
	char *window_class = NULL;
	char *title = NULL;
	char *exe = NULL;

	UNUSED_PARAMETER(state);
	ms_build_window_strings("a:b:c:d", &window_class, &title, &exe);

	assert_string_equal(title, "a");
	assert_string_equal(window_class, "b");
	assert_string_equal(exe, "c");

	bfree(window_class);
	bfree(title);
	bfree(exe);
}

static void characterize_build_strings_hash_and_colon_order(void **state)
{
	char *window_class = NULL;
	char *title = NULL;
	char *exe = NULL;

	UNUSED_PARAMETER(state);
	ms_build_window_strings("t#22x:#3Ay:e#3A", &window_class, &title, &exe);

	assert_string_equal(title, "t#x");
	assert_string_equal(window_class, ":y");
	assert_string_equal(exe, "e:");

	bfree(window_class);
	bfree(title);
	bfree(exe);
}

static void characterize_build_strings_parameter_order_class_title_exe(void **state)
{
	char *window_class = NULL;
	char *title = NULL;
	char *exe = NULL;

	UNUSED_PARAMETER(state);
	ms_build_window_strings("the title:the class:the exe", &window_class, &title, &exe);

	assert_string_equal(window_class, "the class");
	assert_string_equal(title, "the title");
	assert_string_equal(exe, "the exe");

	bfree(window_class);
	bfree(title);
	bfree(exe);
}

/* ms_get_window_title: no title, a short title, the 1024-unit stack limit, one
 * unit past it (the heap path), and GetWindowTextW() failing after
 * GetWindowTextLengthW() returned a length. */
static void characterize_title_no_title(void **state)
{
	struct dstr name = {0};
	HWND window = make_window(L"ObsWindowHelpersMetadataNoTitle", L"", NULL);

	UNUSED_PARAMETER(state);

	assert_non_null(window);
	dstr_copy(&name, SENTINEL);
	ms_get_window_title(&name, window);
	expect_dstr(&name, SENTINEL);

	dstr_free(&name);
	DestroyWindow(window);
}

static void characterize_title_short(void **state)
{
	struct dstr name = {0};
	HWND window = make_window(L"ObsWindowHelpersMetadataShortTitle", L"short title", NULL);

	UNUSED_PARAMETER(state);

	assert_non_null(window);
	dstr_copy(&name, SENTINEL);
	ms_get_window_title(&name, window);
	expect_dstr(&name, "short title");

	dstr_free(&name);
	DestroyWindow(window);
}

static void characterize_title_1024_stack(void **state)
{
	wchar_t text[1024 + 1];
	struct dstr name = {0};
	HWND window;

	UNUSED_PARAMETER(state);

	for (size_t i = 0; i < 1024; i++)
		text[i] = L'x';
	text[1024] = 0;

	window = make_window(L"ObsWindowHelpersMetadataTitle1024", text, NULL);
	assert_non_null(window);

	dstr_copy(&name, SENTINEL);
	ms_get_window_title(&name, window);
	assert_non_null(name.array);
	assert_int_equal(name.len, 1024);
	for (size_t i = 0; i < 1024; i++)
		assert_int_equal(name.array[i], 'x');

	dstr_free(&name);
	DestroyWindow(window);
}

static void characterize_title_1025_heap(void **state)
{
	wchar_t text[1025 + 1];
	struct dstr name = {0};
	HWND window;

	UNUSED_PARAMETER(state);

	for (size_t i = 0; i < 1025; i++)
		text[i] = L'y';
	text[1025] = 0;

	window = make_window(L"ObsWindowHelpersMetadataTitle1025", text, NULL);
	assert_non_null(window);

	dstr_copy(&name, SENTINEL);
	ms_get_window_title(&name, window);
	assert_non_null(name.array);
	assert_int_equal(name.len, 1025);
	for (size_t i = 0; i < 1025; i++)
		assert_int_equal(name.array[i], 'y');

	dstr_free(&name);
	DestroyWindow(window);
}

static void characterize_title_get_window_text_failure(void **state)
{
	struct dstr name = {0};
	HWND window = make_window(L"ObsWindowHelpersMetadataNoText", L"ignored", no_text_proc);

	UNUSED_PARAMETER(state);

	assert_non_null(window);
	dstr_copy(&name, SENTINEL);
	ms_get_window_title(&name, window);
	expect_dstr(&name, SENTINEL);

	dstr_free(&name);
	DestroyWindow(window);
}

/* ms_get_window_class: a real class, and GetClassNameW() failing. */
static void characterize_class_writes(void **state)
{
	struct dstr window_class = {0};
	HWND window = make_window(L"ObsWindowHelpersMetadataClass", L"", NULL);

	UNUSED_PARAMETER(state);

	assert_non_null(window);
	dstr_copy(&window_class, SENTINEL);
	ms_get_window_class(&window_class, window);
	expect_dstr(&window_class, "ObsWindowHelpersMetadataClass");

	dstr_free(&window_class);
	DestroyWindow(window);
}

static void characterize_class_failure(void **state)
{
	struct dstr window_class = {0};
	HWND invalid = (HWND)(uintptr_t)0x1;

	UNUSED_PARAMETER(state);

	dstr_copy(&window_class, SENTINEL);
	ms_get_window_class(&window_class, invalid);
	expect_dstr(&window_class, SENTINEL);

	dstr_free(&window_class);
}

/* ms_get_window_exe: the current process is rejected without touching name;
 * an invalid window reaches OpenProcess(), which fails, and yields "unknown",
 * still returning true. */
static void characterize_exe_own_process_false(void **state)
{
	struct dstr name = {0};
	HWND window = make_window(L"ObsWindowHelpersMetadataOwnProcess", L"", NULL);

	UNUSED_PARAMETER(state);

	assert_non_null(window);
	dstr_copy(&name, SENTINEL);
	assert_false(ms_get_window_exe(&name, window));
	expect_dstr(&name, SENTINEL);

	dstr_free(&name);
	DestroyWindow(window);
}

static void characterize_exe_invalid_window_unknown(void **state)
{
	struct dstr name = {0};
	HWND invalid = (HWND)(uintptr_t)0x1;

	UNUSED_PARAMETER(state);

	dstr_copy(&name, SENTINEL);
	assert_true(ms_get_window_exe(&name, invalid));
	expect_dstr(&name, "unknown");

	dstr_free(&name);
}

/* ms_is_uwp_window: both classes, another class, and an invalid handle. */
static void characterize_uwp_window_classes(void **state)
{
	HWND frame = make_window(L"ApplicationFrameWindow", L"", NULL);
	HWND winui = make_window(L"WinUIDesktopWin32WindowClass", L"", NULL);
	HWND other = make_window(L"ObsWindowHelpersMetadataOther", L"", NULL);

	UNUSED_PARAMETER(state);

	assert_non_null(frame);
	assert_non_null(winui);
	assert_non_null(other);

	assert_true(ms_is_uwp_window(frame));
	assert_true(ms_is_uwp_window(winui));
	assert_false(ms_is_uwp_window(other));
	assert_false(ms_is_uwp_window((HWND)(uintptr_t)0x1));

	DestroyWindow(other);
	DestroyWindow(winui);
	DestroyWindow(frame);
}

/* ms_get_uwp_actual_window: no child, and a child of the same process. */
static void characterize_uwp_actual_no_child(void **state)
{
	HWND parent = make_window(L"ObsWindowHelpersMetadataNoChild", L"", NULL);

	UNUSED_PARAMETER(state);

	assert_non_null(parent);
	assert_null(ms_get_uwp_actual_window(parent));

	DestroyWindow(parent);
}

static void characterize_uwp_actual_same_pid_child_null(void **state)
{
	HWND parent = make_window(L"ObsWindowHelpersMetadataSamePidParent", L"", NULL);
	HWND registered;
	HWND child;

	UNUSED_PARAMETER(state);

	assert_non_null(parent);
	registered = make_window(L"ObsWindowHelpersMetadataSamePidChild", L"", NULL);
	assert_non_null(registered);
	DestroyWindow(registered);
	child = CreateWindowExW(0, L"ObsWindowHelpersMetadataSamePidChild", L"", WS_CHILD | WS_VISIBLE, 0, 0, 10, 10,
				parent, NULL, GetModuleHandleW(NULL), NULL);
	assert_non_null(child);
	assert_null(ms_get_uwp_actual_window(parent));

	DestroyWindow(child);
	DestroyWindow(parent);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(characterize_build_strings_null_three_nulls),
		cmocka_unit_test(characterize_build_strings_two_fields_nothing),
		cmocka_unit_test(characterize_build_strings_three_fields),
		cmocka_unit_test(characterize_build_strings_empty_fields),
		cmocka_unit_test(characterize_build_strings_extra_fields),
		cmocka_unit_test(characterize_build_strings_hash_and_colon_order),
		cmocka_unit_test(characterize_build_strings_parameter_order_class_title_exe),
		cmocka_unit_test(characterize_title_no_title),
		cmocka_unit_test(characterize_title_short),
		cmocka_unit_test(characterize_title_1024_stack),
		cmocka_unit_test(characterize_title_1025_heap),
		cmocka_unit_test(characterize_title_get_window_text_failure),
		cmocka_unit_test(characterize_class_writes),
		cmocka_unit_test(characterize_class_failure),
		cmocka_unit_test(characterize_exe_own_process_false),
		cmocka_unit_test(characterize_exe_invalid_window_unknown),
		cmocka_unit_test(characterize_uwp_window_classes),
		cmocka_unit_test(characterize_uwp_actual_no_child),
		cmocka_unit_test(characterize_uwp_actual_same_pid_child_null),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
