/*
 * This program is free software; you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation; either version 2 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program. If not, see <http://www.gnu.org/licenses/>.
 */

#pragma once

/* Closing visible DirectShow device configuration dialogs owned by DShowThread
 * before DShowInput::~DShowInput() waits for the thread to exit
 * (obs-rust/obs-studio#6369, upstream obsproject/obs-studio@85d055175).
 *
 * The decision seam (dshow_close_thread_dialogs_with) is plain C with no
 * Windows headers so cmocka exercises it on every host; on Windows,
 * dshow_close_thread_dialogs() drives that same seam through GetThreadId,
 * EnumThreadWindows, IsWindowVisible and PostMessageW. */

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef _WIN32
#include <windows.h>
#endif

#ifdef __cplusplus
extern "C" {
#endif

typedef uint32_t (*dshow_thread_id_fn)(void *thread, void *ctx);
typedef bool (*dshow_window_visit_fn)(void *window, const void *cb_ctx);
typedef bool (*dshow_enum_thread_windows_fn)(uint32_t thread_id, dshow_window_visit_fn callback, const void *cb_ctx,
					     void *ctx);
typedef bool (*dshow_window_visible_fn)(void *window, void *ctx);
typedef void (*dshow_window_post_close_fn)(void *window, void *ctx);

struct dshow_dialog_close_ops {
	dshow_thread_id_fn get_thread_id;
	dshow_enum_thread_windows_fn enum_thread_windows;
	dshow_window_visible_fn is_visible;
	dshow_window_post_close_fn post_close;
	void *ctx;
};

static inline bool dshow_close_dialog_visit(void *window, const void *cb_ctx)
{
	const struct dshow_dialog_close_ops *ops = (const struct dshow_dialog_close_ops *)cb_ctx;
	if (ops->is_visible(window, ops->ctx)) {
		ops->post_close(window, ops->ctx);
	}
	return true;
}

static inline bool dshow_close_thread_dialogs_with(void *thread, const struct dshow_dialog_close_ops *ops)
{
	if (!thread || !ops || !ops->get_thread_id || !ops->enum_thread_windows || !ops->is_visible ||
	    !ops->post_close) {
		return false;
	}

	uint32_t thread_id = ops->get_thread_id(thread, ops->ctx);
	if (thread_id == 0) {
		return false;
	}

	return ops->enum_thread_windows(thread_id, dshow_close_dialog_visit, ops, ops->ctx);
}

#ifdef _WIN32
static inline uint32_t dshow_win32_get_thread_id(void *thread, void *ctx)
{
	(void)ctx;
	return (uint32_t)GetThreadId((HANDLE)thread);
}

struct dshow_win32_enum_ctx {
	dshow_window_visit_fn callback;
	const void *cb_ctx;
};

static inline BOOL CALLBACK dshow_win32_enum_proc(HWND window, LPARAM param)
{
	const struct dshow_win32_enum_ctx *enum_ctx = (const struct dshow_win32_enum_ctx *)(intptr_t)param;
	return enum_ctx->callback((void *)window, enum_ctx->cb_ctx) ? TRUE : FALSE;
}

static inline bool dshow_win32_enum_thread_windows(uint32_t thread_id, dshow_window_visit_fn callback,
						   const void *cb_ctx, void *ctx)
{
	struct dshow_win32_enum_ctx enum_ctx = {callback, cb_ctx};
	(void)ctx;
	return EnumThreadWindows((DWORD)thread_id, dshow_win32_enum_proc, (LPARAM)(intptr_t)&enum_ctx) != FALSE;
}

static inline bool dshow_win32_is_window_visible(void *window, void *ctx)
{
	(void)ctx;
	return IsWindowVisible((HWND)window) != FALSE;
}

static inline void dshow_win32_post_close(void *window, void *ctx)
{
	(void)ctx;
	PostMessageW((HWND)window, WM_CLOSE, 0, 0);
}

static inline void dshow_close_thread_dialogs(HANDLE thread)
{
	struct dshow_dialog_close_ops ops = {
		dshow_win32_get_thread_id,
		dshow_win32_enum_thread_windows,
		dshow_win32_is_window_visible,
		dshow_win32_post_close,
		NULL,
	};
	if (!thread || thread == INVALID_HANDLE_VALUE) {
		return;
	}
	(void)dshow_close_thread_dialogs_with((void *)thread, &ops);
}
#endif

#ifdef __cplusplus
}
#endif
