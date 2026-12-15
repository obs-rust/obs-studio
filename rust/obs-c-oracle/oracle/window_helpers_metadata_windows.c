/* Test-only oracle: the original libobs/util/windows/window-helpers-metadata.c.h,
 * unmodified, with its six exports renamed to oracle_* so they can link next
 * to the Rust shims, and every call it makes renamed too: the saved-window
 * codec to the oracle's own copies (oracle/window_match.c), the dstr writes to
 * the oracle's (oracle/dstr.c, oracle/dstr_libc.c), and every Win32 call to
 * the thread-local fake table below. The unit therefore never opens a real
 * window or process. dstr_free stays the inline dstr.h copy, which only calls
 * bfree. Windows only.
 *
 * The fakes answer as the Win32 calls do for the case at hand: a handle that
 * was never added is a missing window (0 from the class and text reads, no
 * child, a process id of 0), an empty class name makes GetClassNameW() return
 * 0, and OpenProcess() returns a non-NULL dummy handle only for a process that
 * has an image and was not marked failed. The unit reaches OpenProcess()
 * through ms_get_obfuscated_func(), so the hybrid adapter's obfuscated lookup
 * runs, not a shortcut.
 *
 * The table is thread-local so parallel parity tests never see each other's
 * windows, and fixed-size so no setter allocates.
 */

#include "libobs/build/libobs-ported-window-helpers-metadata-windows.pch.h"

#include <stddef.h>
#include <stdint.h>
#include <string.h>

#ifdef _MSC_VER
/* open_process() casts the obfuscated lookup's void* to a function pointer:
 * C4152, and the oracle builds with warnings as errors. The C unit is
 * unchanged. */
#pragma warning(disable : 4152)
#else
/* The same cast is the object-to-function pointer conversion ISO C forbids:
 * -Wpedantic, and the oracle builds that with -Werror too. */
#pragma GCC diagnostic ignored "-Wpedantic"
#endif

/* The six exports, so they link next to the Rust shims. */
#define ms_build_window_strings oracle_ms_build_window_strings
#define ms_get_window_exe oracle_ms_get_window_exe
#define ms_get_window_title oracle_ms_get_window_title
#define ms_get_window_class oracle_ms_get_window_class
#define ms_is_uwp_window oracle_ms_is_uwp_window
#define ms_get_uwp_actual_window oracle_ms_get_uwp_actual_window

/* The saved-window codec the unit calls: the oracle's own copies. */
#define ms_window_match_split oracle_ms_window_match_split
#define ms_window_match_decode oracle_ms_window_match_decode

/* The dstr writes: the oracle's own copies. */
#define dstr_ncopy oracle_dstr_ncopy
#define dstr_copy oracle_dstr_copy
#define dstr_from_wcs oracle_dstr_from_wcs

/* Every Win32 call, to the fake table below. */
#define GetModuleHandleA oracle_fake_GetModuleHandleA
#define ms_get_obfuscated_func oracle_fake_ms_get_obfuscated_func
#define GetWindowThreadProcessId oracle_fake_GetWindowThreadProcessId
#define GetCurrentProcessId oracle_fake_GetCurrentProcessId
#undef GetProcessImageFileNameW
#define GetProcessImageFileNameW oracle_fake_GetProcessImageFileNameW
#define CloseHandle oracle_fake_CloseHandle
#define GetClassNameW oracle_fake_GetClassNameW
#define GetWindowTextLengthW oracle_fake_GetWindowTextLengthW
#define GetWindowTextW oracle_fake_GetWindowTextW
#define FindWindowExW oracle_fake_FindWindowExW
/* The unit calls the generic FindWindowEx(), which winuser.h maps to the A
 * variant when UNICODE is not defined. Point it at the W fake either way. */
#undef FindWindowEx
#define FindWindowEx oracle_fake_FindWindowExW

/* The renamed names have no declaration of their own: window-helpers.h and
 * window-match.h were included by the PCH above, before these renames, so
 * their declarations carry the plain names. Same signatures as the originals
 * (window-helpers.h, window-match.h, dstr.h). */
void oracle_ms_build_window_strings(const char *str, char **window_class, char **title, char **exe);
bool oracle_ms_get_window_exe(struct dstr *name, HWND window);
void oracle_ms_get_window_title(struct dstr *name, HWND hwnd);
void oracle_ms_get_window_class(struct dstr *window_class, HWND hwnd);
bool oracle_ms_is_uwp_window(HWND hwnd);
HWND oracle_ms_get_uwp_actual_window(HWND parent);

bool oracle_ms_window_match_split(const char *str, size_t start[3], size_t len[3]);
size_t oracle_ms_window_match_decode(char *str);

void oracle_dstr_ncopy(struct dstr *dst, const char *array, size_t len);
void oracle_dstr_copy(struct dstr *dst, const char *array);
void oracle_dstr_from_wcs(struct dstr *dst, const wchar_t *wstr);

/* The Win32 fakes the unit calls, with the Win32 signatures. */
HMODULE WINAPI oracle_fake_GetModuleHandleA(LPCSTR name);
void *oracle_fake_ms_get_obfuscated_func(HMODULE module, const char *str, uint64_t val);
DWORD WINAPI oracle_fake_GetWindowThreadProcessId(HWND hwnd, LPDWORD process_id);
DWORD WINAPI oracle_fake_GetCurrentProcessId(void);
DWORD WINAPI oracle_fake_GetProcessImageFileNameW(HANDLE process, LPWSTR image_name, DWORD size);
BOOL WINAPI oracle_fake_CloseHandle(HANDLE object);
int WINAPI oracle_fake_GetClassNameW(HWND hwnd, LPWSTR class_name, int max_count);
int WINAPI oracle_fake_GetWindowTextLengthW(HWND hwnd);
int WINAPI oracle_fake_GetWindowTextW(HWND hwnd, LPWSTR text, int max_count);
HWND WINAPI oracle_fake_FindWindowExW(HWND parent, HWND after, LPCWSTR class_name, LPCWSTR window_name);
HANDLE WINAPI oracle_fake_OpenProcess(DWORD desired_access, BOOL inherit_handle, DWORD process_id);

/* The fake table, for the Tier 3 parity test. */
void oracle_fake_reset(void);
void oracle_fake_set_current_process_id(DWORD process_id);
bool oracle_fake_add_window(HWND hwnd, DWORD process_id, const wchar_t *class_name, const wchar_t *title);
bool oracle_fake_set_window_text_fails(HWND hwnd, bool fails);
bool oracle_fake_set_children(HWND parent, const HWND *children, size_t count);
bool oracle_fake_set_process_image(DWORD process_id, const wchar_t *image);
bool oracle_fake_fail_open_process(DWORD process_id, bool fails);
DWORD oracle_fake_open_process_calls(void);

#include "util/windows/window-helpers-metadata.c.h"

/* Fixed bounds: no setter allocates. The class buffer is the unit's own
 * GetClassNameW() buffer (256 units), and the title buffers are its 1024-unit
 * stack one and the 1025-unit read the heap path makes, with room for the
 * NUL. */
enum {
	ORACLE_FAKE_WINDOWS = 8,
	ORACLE_FAKE_CHILDREN = 4,
	ORACLE_FAKE_PROCESSES = 8,
	ORACLE_FAKE_CLASS_CHARS = 256,
	ORACLE_FAKE_TITLE_CHARS = 2048,
	ORACLE_FAKE_IMAGE_CHARS = 512,
};

struct oracle_fake_window {
	bool used;
	HWND hwnd;
	DWORD process_id;
	/* GetWindowTextW() returns 0 while GetWindowTextLengthW() keeps the
	 * length. */
	bool text_fails;
	size_t class_len;
	wchar_t class_name[ORACLE_FAKE_CLASS_CHARS];
	size_t title_len;
	wchar_t title[ORACLE_FAKE_TITLE_CHARS];
	size_t child_count;
	HWND children[ORACLE_FAKE_CHILDREN];
};

struct oracle_fake_process {
	bool used;
	DWORD process_id;
	bool open_fails;
	size_t image_len;
	wchar_t image[ORACLE_FAKE_IMAGE_CHARS];
};

struct oracle_fake_table {
	DWORD current_process_id;
	DWORD open_process_calls;
	struct oracle_fake_window windows[ORACLE_FAKE_WINDOWS];
	struct oracle_fake_process processes[ORACLE_FAKE_PROCESSES];
};

#if defined(_MSC_VER)
static __declspec(thread) struct oracle_fake_table oracle_fake;
#else
static _Thread_local struct oracle_fake_table oracle_fake;
#endif

static struct oracle_fake_window *fake_window(HWND hwnd)
{
	size_t i;

	if (!hwnd)
		return NULL;

	for (i = 0; i < (size_t)ORACLE_FAKE_WINDOWS; i++) {
		if (oracle_fake.windows[i].used && oracle_fake.windows[i].hwnd == hwnd)
			return &oracle_fake.windows[i];
	}

	return NULL;
}

static struct oracle_fake_window *fake_window_slot(HWND hwnd)
{
	struct oracle_fake_window *window = fake_window(hwnd);
	size_t i;

	if (window || !hwnd)
		return window;

	for (i = 0; i < (size_t)ORACLE_FAKE_WINDOWS; i++) {
		if (!oracle_fake.windows[i].used) {
			oracle_fake.windows[i].used = true;
			oracle_fake.windows[i].hwnd = hwnd;
			return &oracle_fake.windows[i];
		}
	}

	return NULL;
}

static struct oracle_fake_process *fake_process(DWORD process_id)
{
	size_t i;

	for (i = 0; i < (size_t)ORACLE_FAKE_PROCESSES; i++) {
		if (oracle_fake.processes[i].used && oracle_fake.processes[i].process_id == process_id)
			return &oracle_fake.processes[i];
	}

	return NULL;
}

static struct oracle_fake_process *fake_process_slot(DWORD process_id)
{
	struct oracle_fake_process *process = fake_process(process_id);
	size_t i;

	if (process)
		return process;

	for (i = 0; i < (size_t)ORACLE_FAKE_PROCESSES; i++) {
		if (!oracle_fake.processes[i].used) {
			oracle_fake.processes[i].used = true;
			oracle_fake.processes[i].process_id = process_id;
			return &oracle_fake.processes[i];
		}
	}

	return NULL;
}

/* Whether `src` (NULL is empty) fits in `capacity` units, its NUL included. */
static bool wide_fits(const wchar_t *src, size_t capacity)
{
	size_t len = 0;

	if (!src)
		return true;

	while (src[len]) {
		if (len + 2 > capacity)
			return false;
		len++;
	}

	return true;
}

/* Copies `src` (NULL is empty) into `dst`, NUL included; `*len` is its
 * length. The caller checked `wide_fits`. */
static void wide_copy(wchar_t *dst, const wchar_t *src, size_t *len)
{
	size_t i = 0;

	if (src) {
		while (src[i]) {
			dst[i] = src[i];
			i++;
		}
	}

	dst[i] = 0;
	*len = i;
}

void oracle_fake_reset(void)
{
	memset(&oracle_fake, 0, sizeof(oracle_fake));
}

void oracle_fake_set_current_process_id(DWORD process_id)
{
	oracle_fake.current_process_id = process_id;
}

bool oracle_fake_add_window(HWND hwnd, DWORD process_id, const wchar_t *class_name, const wchar_t *title)
{
	struct oracle_fake_window *window;

	if (!wide_fits(class_name, (size_t)ORACLE_FAKE_CLASS_CHARS) ||
	    !wide_fits(title, (size_t)ORACLE_FAKE_TITLE_CHARS))
		return false;

	window = fake_window_slot(hwnd);
	if (!window)
		return false;

	window->process_id = process_id;
	window->text_fails = false;
	wide_copy(window->class_name, class_name, &window->class_len);
	wide_copy(window->title, title, &window->title_len);
	return true;
}

bool oracle_fake_set_window_text_fails(HWND hwnd, bool fails)
{
	struct oracle_fake_window *window = fake_window(hwnd);

	if (!window)
		return false;

	window->text_fails = fails;
	return true;
}

bool oracle_fake_set_children(HWND parent, const HWND *children, size_t count)
{
	struct oracle_fake_window *window = fake_window(parent);
	size_t i;

	if (!window || (count && !children) || count > (size_t)ORACLE_FAKE_CHILDREN)
		return false;

	for (i = 0; i < count; i++) {
		if (!children[i])
			return false;
	}

	window->child_count = count;
	for (i = 0; i < count; i++)
		window->children[i] = children[i];

	return true;
}

bool oracle_fake_set_process_image(DWORD process_id, const wchar_t *image)
{
	struct oracle_fake_process *process;

	if (!wide_fits(image, (size_t)ORACLE_FAKE_IMAGE_CHARS))
		return false;

	process = fake_process_slot(process_id);
	if (!process)
		return false;

	wide_copy(process->image, image, &process->image_len);
	return true;
}

bool oracle_fake_fail_open_process(DWORD process_id, bool fails)
{
	struct oracle_fake_process *process = fake_process_slot(process_id);

	if (!process)
		return false;

	process->open_fails = fails;
	return true;
}

DWORD oracle_fake_open_process_calls(void)
{
	return oracle_fake.open_process_calls;
}

HMODULE WINAPI oracle_fake_GetModuleHandleA(LPCSTR name)
{
	/* Non-NULL, as kernel32's handle is: the unit only passes it back to the
	 * obfuscated lookup, which ignores it. */
	(void)name;
	return (HMODULE)(void *)&oracle_fake;
}

void *oracle_fake_ms_get_obfuscated_func(HMODULE module, const char *str, uint64_t val)
{
	/* The lookup resolves to the fake OpenProcess; none of its arguments
	 * play a part. */
	(void)module;
	(void)str;
	(void)val;
	return (void *)oracle_fake_OpenProcess;
}

HANDLE WINAPI oracle_fake_OpenProcess(DWORD desired_access, BOOL inherit_handle, DWORD process_id)
{
	struct oracle_fake_process *process = fake_process(process_id);

	(void)desired_access;
	(void)inherit_handle;
	oracle_fake.open_process_calls++;

	if (!process || process->open_fails || !process->image_len)
		return NULL;

	/* The handle is the process slot plus one, which
	 * oracle_fake_GetProcessImageFileNameW() maps back. */
	return (HANDLE)(DWORD_PTR)((size_t)(process - oracle_fake.processes) + 1);
}

DWORD WINAPI oracle_fake_GetWindowThreadProcessId(HWND hwnd, LPDWORD process_id)
{
	struct oracle_fake_window *window = fake_window(hwnd);

	if (process_id)
		*process_id = window ? window->process_id : 0;

	/* The thread id is of no interest to the unit. */
	return 0;
}

DWORD WINAPI oracle_fake_GetCurrentProcessId(void)
{
	return oracle_fake.current_process_id;
}

DWORD WINAPI oracle_fake_GetProcessImageFileNameW(HANDLE process, LPWSTR image_name, DWORD size)
{
	struct oracle_fake_process *entry;
	size_t index;
	size_t count;
	size_t i;

	if (!process || !image_name || !size)
		return 0;

	index = (size_t)(DWORD_PTR)process - 1;
	if (index >= (size_t)ORACLE_FAKE_PROCESSES)
		return 0;

	entry = &oracle_fake.processes[index];
	if (!entry->used || !entry->image_len)
		return 0;

	count = (size_t)size - 1;
	if (count > entry->image_len)
		count = entry->image_len;

	for (i = 0; i < count; i++)
		image_name[i] = entry->image[i];
	image_name[count] = 0;

	return (DWORD)count;
}

BOOL WINAPI oracle_fake_CloseHandle(HANDLE object)
{
	(void)object;
	return TRUE;
}

int WINAPI oracle_fake_GetClassNameW(HWND hwnd, LPWSTR class_name, int max_count)
{
	struct oracle_fake_window *window = fake_window(hwnd);
	size_t limit;
	size_t count = 0;

	/* An empty class name is GetClassNameW() failing, as for a real window
	 * that has none. */
	if (!window || !class_name || max_count <= 0 || !window->class_len)
		return 0;

	limit = (size_t)max_count - 1;
	while (count < window->class_len && count < limit) {
		class_name[count] = window->class_name[count];
		count++;
	}
	class_name[count] = 0;

	return (int)count;
}

int WINAPI oracle_fake_GetWindowTextLengthW(HWND hwnd)
{
	struct oracle_fake_window *window = fake_window(hwnd);

	return window ? (int)window->title_len : 0;
}

int WINAPI oracle_fake_GetWindowTextW(HWND hwnd, LPWSTR text, int max_count)
{
	struct oracle_fake_window *window = fake_window(hwnd);
	size_t limit;
	size_t count = 0;

	if (!window || !text || max_count <= 0 || window->text_fails)
		return 0;

	limit = (size_t)max_count - 1;
	while (count < window->title_len && count < limit) {
		text[count] = window->title[count];
		count++;
	}
	text[count] = 0;

	return (int)count;
}

HWND WINAPI oracle_fake_FindWindowExW(HWND parent, HWND after, LPCWSTR class_name, LPCWSTR window_name)
{
	struct oracle_fake_window *window = fake_window(parent);
	size_t index = 0;

	/* The unit always passes NULL for both filters. */
	(void)class_name;
	(void)window_name;

	if (!window)
		return NULL;

	if (after) {
		size_t i;

		for (i = 0; i < window->child_count; i++) {
			if (window->children[i] == after) {
				index = i + 1;
				break;
			}
		}

		if (!index)
			return NULL;
	}

	return index < window->child_count ? window->children[index] : NULL;
}
