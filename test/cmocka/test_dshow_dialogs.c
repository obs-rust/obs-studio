#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <cmocka.h>

#include "dshow-dialogs.h"

#ifdef _WIN32
#include <objbase.h>
#endif

/* DirectShow device configuration dialogs run on DShowThread. Before
 * DShowInput::~DShowInput() waits for the thread to exit, visible top-level
 * and owned dialogs on that thread must receive WM_CLOSE while hidden helper
 * windows and COM/OLE message-only windows are left alone
 * (obs-rust/obs-studio#6369, upstream obsproject/obs-studio@85d055175). */

struct fake_window {
	bool visible;
	unsigned close_posts;
};

struct fake_env {
	uint32_t thread_id;
	struct fake_window *windows;
	size_t window_count;
	unsigned get_thread_id_calls;
	unsigned enum_calls;
	uint32_t last_enum_thread_id;
	unsigned visited_count;
};

static uint32_t fake_get_thread_id(void *thread, void *ctx)
{
	struct fake_env *env = (struct fake_env *)ctx;
	(void)thread;
	env->get_thread_id_calls++;
	return env->thread_id;
}

static bool fake_enum_thread_windows(uint32_t thread_id, dshow_window_visit_fn callback, const void *cb_ctx, void *ctx)
{
	struct fake_env *env = (struct fake_env *)ctx;
	env->enum_calls++;
	env->last_enum_thread_id = thread_id;
	for (size_t i = 0; i < env->window_count; i++) {
		env->visited_count++;
		if (!callback(&env->windows[i], cb_ctx)) {
			break;
		}
	}
	return true;
}

static bool fake_is_visible(void *window, void *ctx)
{
	const struct fake_window *win = (const struct fake_window *)window;
	(void)ctx;
	return win->visible;
}

static void fake_post_close(void *window, void *ctx)
{
	struct fake_window *win = (struct fake_window *)window;
	(void)ctx;
	win->close_posts++;
}

static struct dshow_dialog_close_ops make_fake_ops(struct fake_env *env)
{
	struct dshow_dialog_close_ops ops = {
		fake_get_thread_id, fake_enum_thread_windows, fake_is_visible, fake_post_close, env,
	};
	return ops;
}

static void test_posts_wm_close_to_visible_dialog(void **state)
{
	(void)state;
	int dummy_thread = 1;
	struct fake_window windows[1] = {{true, 0}};
	struct fake_env env = {4242, windows, 1, 0, 0, 0, 0};
	struct dshow_dialog_close_ops ops = make_fake_ops(&env);

	assert_true(dshow_close_thread_dialogs_with(&dummy_thread, &ops));
	assert_int_equal(env.get_thread_id_calls, 1);
	assert_int_equal(env.enum_calls, 1);
	assert_int_equal(env.last_enum_thread_id, 4242);
	assert_int_equal(env.visited_count, 1);
	assert_int_equal(windows[0].close_posts, 1);
}

static void test_posts_wm_close_to_multiple_and_nested_visible_dialogs(void **state)
{
	(void)state;
	int dummy_thread = 1;
	struct fake_window windows[2] = {{true, 0}, {true, 0}};
	struct fake_env env = {7001, windows, 2, 0, 0, 0, 0};
	struct dshow_dialog_close_ops ops = make_fake_ops(&env);

	assert_true(dshow_close_thread_dialogs_with(&dummy_thread, &ops));
	assert_int_equal(env.visited_count, 2);
	assert_int_equal(windows[0].close_posts, 1);
	assert_int_equal(windows[1].close_posts, 1);
}

static void test_skips_hidden_helper_windows(void **state)
{
	(void)state;
	int dummy_thread = 1;
	struct fake_window windows[3] = {{false, 0}, {true, 0}, {false, 0}};
	struct fake_env env = {8080, windows, 3, 0, 0, 0, 0};
	struct dshow_dialog_close_ops ops = make_fake_ops(&env);

	assert_true(dshow_close_thread_dialogs_with(&dummy_thread, &ops));
	assert_int_equal(env.visited_count, 3);
	assert_int_equal(windows[0].close_posts, 0);
	assert_int_equal(windows[1].close_posts, 1);
	assert_int_equal(windows[2].close_posts, 0);
}

static void test_handles_no_open_dialogs(void **state)
{
	(void)state;
	int dummy_thread = 1;
	struct fake_env env = {9001, NULL, 0, 0, 0, 0, 0};
	struct dshow_dialog_close_ops ops = make_fake_ops(&env);

	assert_true(dshow_close_thread_dialogs_with(&dummy_thread, &ops));
	assert_int_equal(env.enum_calls, 1);
	assert_int_equal(env.visited_count, 0);
}

static void test_guards_null_handle_and_zero_thread_id(void **state)
{
	(void)state;
	int dummy_thread = 1;
	struct fake_window windows[1] = {{true, 0}};
	struct fake_env env = {0, windows, 1, 0, 0, 0, 0};
	struct dshow_dialog_close_ops ops = make_fake_ops(&env);

	assert_false(dshow_close_thread_dialogs_with(NULL, &ops));
	assert_int_equal(env.get_thread_id_calls, 0);
	assert_int_equal(env.enum_calls, 0);

	assert_false(dshow_close_thread_dialogs_with(&dummy_thread, &ops));
	assert_int_equal(env.enum_calls, 0);
	assert_int_equal(windows[0].close_posts, 0);
}

#ifdef _WIN32

#define DSHOW_DIALOG_TEST_CLASS L"ObsDShowDialogShutdownTestWnd"

struct win32_worker_state {
	HANDLE ready_event;
	HANDLE shutdown_sem;
	HWND visible_dlg;
	HWND nested_dlg;
	HWND hidden_win;
	HWND msg_only_win;
	LONG visible_closed;
	LONG nested_closed;
	LONG hidden_closed;
	LONG msg_only_closed;
	bool visible_destroyed;
	bool nested_destroyed;
	bool windows_created;
	DWORD create_error;
};

static DWORD CALLBACK exited_worker_proc(LPVOID param)
{
	(void)param;
	return 0;
}

static void test_win32_null_invalid_and_exited_thread_handles(void **state)
{
	(void)state;
	dshow_close_thread_dialogs(NULL);
	dshow_close_thread_dialogs(INVALID_HANDLE_VALUE);

	HANDLE thread = CreateThread(NULL, 0, exited_worker_proc, NULL, 0, NULL);
	assert_non_null(thread);
	assert_int_equal(WaitForSingleObject(thread, 5000), WAIT_OBJECT_0);

	dshow_close_thread_dialogs(thread);
	CloseHandle(thread);
}

static LRESULT CALLBACK win32_dialog_test_wndproc(HWND hwnd, UINT msg, WPARAM wparam, LPARAM lparam)
{
	if (msg == WM_NCCREATE) {
		const CREATESTRUCTW *cs = (const CREATESTRUCTW *)lparam;
		SetWindowLongPtrW(hwnd, GWLP_USERDATA, (LONG_PTR)cs->lpCreateParams);
		return DefWindowProcW(hwnd, msg, wparam, lparam);
	}

	struct win32_worker_state *ws = (struct win32_worker_state *)(intptr_t)GetWindowLongPtrW(hwnd, GWLP_USERDATA);
	if (msg == WM_CLOSE && ws) {
		if (hwnd == ws->visible_dlg) {
			InterlockedIncrement(&ws->visible_closed);
			DestroyWindow(hwnd);
			return 0;
		}
		if (hwnd == ws->nested_dlg) {
			InterlockedIncrement(&ws->nested_closed);
			DestroyWindow(hwnd);
			return 0;
		}
		if (hwnd == ws->hidden_win) {
			InterlockedIncrement(&ws->hidden_closed);
			return 0;
		}
		if (hwnd == ws->msg_only_win) {
			InterlockedIncrement(&ws->msg_only_closed);
			return 0;
		}
	}
	if (msg == WM_DESTROY && ws) {
		if (hwnd == ws->visible_dlg) {
			ws->visible_destroyed = true;
		} else if (hwnd == ws->nested_dlg) {
			ws->nested_destroyed = true;
		}
	}

	return DefWindowProcW(hwnd, msg, wparam, lparam);
}

static DWORD CALLBACK win32_dialog_worker_proc(LPVOID param)
{
	struct win32_worker_state *ws = (struct win32_worker_state *)param;
	HINSTANCE instance = GetModuleHandleW(NULL);
	HRESULT hr = CoInitialize(NULL);

	ws->visible_dlg = CreateWindowExW(0, DSHOW_DIALOG_TEST_CLASS, L"Device Properties",
					  WS_OVERLAPPEDWINDOW | WS_VISIBLE, CW_USEDEFAULT, CW_USEDEFAULT, 240, 160,
					  NULL, NULL, instance, ws);
	if (!ws->visible_dlg) {
		ws->create_error = GetLastError();
		SetEvent(ws->ready_event);
		if (SUCCEEDED(hr)) {
			CoUninitialize();
		}
		return 1;
	}

	ws->nested_dlg = CreateWindowExW(0, DSHOW_DIALOG_TEST_CLASS, L"Nested Page", WS_POPUP | WS_VISIBLE, 20, 20, 180,
					 120, ws->visible_dlg, NULL, instance, ws);
	ws->hidden_win = CreateWindowExW(0, DSHOW_DIALOG_TEST_CLASS, L"Hidden Helper", WS_OVERLAPPEDWINDOW, 0, 0, 64,
					 64, NULL, NULL, instance, ws);
	ws->msg_only_win = CreateWindowExW(0, DSHOW_DIALOG_TEST_CLASS, L"COM Message Only", 0, 0, 0, 0, 0, HWND_MESSAGE,
					   NULL, instance, ws);

	if (!ws->nested_dlg || !ws->hidden_win || !ws->msg_only_win) {
		ws->create_error = GetLastError();
		if (ws->nested_dlg)
			DestroyWindow(ws->nested_dlg);
		if (ws->visible_dlg)
			DestroyWindow(ws->visible_dlg);
		if (ws->hidden_win)
			DestroyWindow(ws->hidden_win);
		if (ws->msg_only_win)
			DestroyWindow(ws->msg_only_win);
		SetEvent(ws->ready_event);
		if (SUCCEEDED(hr)) {
			CoUninitialize();
		}
		return 1;
	}

	ws->windows_created = true;
	SetEvent(ws->ready_event);

	/* Modal dialog loop: while any visible device dialog is open, the thread
	 * pumps Win32 messages and does not return to DShowLoop's shutdown check. */
	MSG msg;
	while (!ws->visible_destroyed || !ws->nested_destroyed) {
		BOOL gm = GetMessageW(&msg, NULL, 0, 0);
		if (gm <= 0) {
			break;
		}
		TranslateMessage(&msg);
		DispatchMessageW(&msg);
	}

	/* Once the dialogs close, return to DShowLoop's MsgWaitForMultipleObjects
	 * and observe the queued shutdown semaphore. */
	for (;;) {
		DWORD ret = MsgWaitForMultipleObjects(1, &ws->shutdown_sem, FALSE, 5000, QS_ALLINPUT);
		if (ret == WAIT_OBJECT_0 + 1) {
			while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) {
				TranslateMessage(&msg);
				DispatchMessageW(&msg);
			}
			continue;
		}
		break;
	}

	DestroyWindow(ws->hidden_win);
	DestroyWindow(ws->msg_only_win);
	if (SUCCEEDED(hr)) {
		CoUninitialize();
	}
	return 0;
}

static void test_win32_visible_dialogs_unblock_shutdown_and_spare_hidden_windows(void **state)
{
	(void)state;
	HINSTANCE instance = GetModuleHandleW(NULL);
	WNDCLASSW wc = {0};
	wc.lpfnWndProc = win32_dialog_test_wndproc;
	wc.hInstance = instance;
	wc.lpszClassName = DSHOW_DIALOG_TEST_CLASS;

	if (!RegisterClassW(&wc) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS) {
		fprintf(stderr, "RegisterClassW failed: %lu\n", GetLastError());
		fail();
	}

	struct win32_worker_state ws = {0};
	ws.ready_event = CreateEventW(NULL, TRUE, FALSE, NULL);
	ws.shutdown_sem = CreateSemaphoreW(NULL, 0, 0x7FFFFFFF, NULL);
	assert_non_null(ws.ready_event);
	assert_non_null(ws.shutdown_sem);

	HANDLE thread = CreateThread(NULL, 0, win32_dialog_worker_proc, &ws, 0, NULL);
	assert_non_null(thread);
	assert_int_equal(WaitForSingleObject(ws.ready_event, 5000), WAIT_OBJECT_0);

	if (!ws.windows_created && ws.create_error == ERROR_INVALID_WINDOW_HANDLE) {
		/* Headless Wine has no window station (CreateWindowExW fails with
		 * ERROR_INVALID_WINDOW_HANDLE, see ci/tier2_wine.py). The cross-platform
		 * seam cases above still cover the helper logic there. */
		WaitForSingleObject(thread, 5000);
		CloseHandle(thread);
		CloseHandle(ws.shutdown_sem);
		CloseHandle(ws.ready_event);
		UnregisterClassW(DSHOW_DIALOG_TEST_CLASS, instance);
		skip();
	}

	assert_true(ws.windows_created);

	/* Releasing the shutdown semaphore alone cannot unblock a thread stuck in
	 * a modal device dialog loop. */
	assert_true(ReleaseSemaphore(ws.shutdown_sem, 1, NULL) != FALSE);
	assert_int_equal(WaitForSingleObject(thread, 150), WAIT_TIMEOUT);

	dshow_close_thread_dialogs(thread);
	DWORD wait_res = WaitForSingleObject(thread, 5000);

	if (wait_res != WAIT_OBJECT_0) {
		/* Clean up the blocked worker thread before failing (RED commit). */
		PostMessageW(ws.nested_dlg, WM_CLOSE, 0, 0);
		PostMessageW(ws.visible_dlg, WM_CLOSE, 0, 0);
		WaitForSingleObject(thread, 5000);
	}

	CloseHandle(thread);
	CloseHandle(ws.shutdown_sem);
	CloseHandle(ws.ready_event);
	UnregisterClassW(DSHOW_DIALOG_TEST_CLASS, instance);

	assert_int_equal(wait_res, WAIT_OBJECT_0);
	assert_int_equal(ws.visible_closed, 1);
	assert_int_equal(ws.nested_closed, 1);
	assert_int_equal(ws.hidden_closed, 0);
	assert_int_equal(ws.msg_only_closed, 0);
}

#endif

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_posts_wm_close_to_visible_dialog),
		cmocka_unit_test(test_posts_wm_close_to_multiple_and_nested_visible_dialogs),
		cmocka_unit_test(test_skips_hidden_helper_windows),
		cmocka_unit_test(test_handles_no_open_dialogs),
		cmocka_unit_test(test_guards_null_handle_and_zero_thread_id),
#ifdef _WIN32
		cmocka_unit_test(test_win32_null_invalid_and_exited_thread_handles),
		cmocka_unit_test(test_win32_visible_dialogs_unblock_shutdown_and_spare_hidden_windows),
#endif
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
