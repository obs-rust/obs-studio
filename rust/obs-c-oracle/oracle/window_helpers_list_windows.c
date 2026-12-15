/* Test-only oracle: the original libobs/util/windows/window-helpers.c.h,
 * unmodified, with its four exports renamed to oracle_list_* so they can link
 * next to the Rust shims, and every call it makes renamed too: the window
 * metadata functions to a second copy of window-helpers-metadata.c.h compiled
 * into this translation unit (so one fake table answers for both), the
 * saved-window codec to the oracle's own copies (oracle/window_match.c), the
 * dstr writes to the oracle's (oracle/dstr.c, oracle/dstr_libc.c), the
 * obs_property_* / obs_data_* calls to the oracle's obs-properties, and every
 * Win32 call to the thread-local fake table below. The unit therefore never
 * opens a real window.
 *
 * The fakes answer as the Win32 calls do for the case at hand: a handle that
 * was never added is a missing window (hidden, no class, no title, no child, a
 * process id of 0), an empty class name makes GetClassNameW() return 0, and
 * OpenProcess() returns a non-NULL dummy handle only for a process that has an
 * image and was not marked failed. The unit reaches OpenProcess() through
 * ms_get_obfuscated_func(), so the obfuscated lookup runs, not a shortcut.
 *
 * The walk reads the desktop's top-level list through both FindWindowExW()
 * and GetWindow(GW_CHILD)/GetWindow(GW_HWNDNEXT), so one list answers all
 * three, and EnumWindows() visits the same list in the same order. The table
 * is thread-local so parallel parity tests never see each other's windows, and
 * fixed-size so no setter allocates.
 *
 * The harness functions at the end build the obs_properties_t / obs_data_t a
 * caller would, so the parity test never sees those types.
 */

#include "libobs/build/libobs-ported-window-helpers-windows.pch.h"

#include <psapi.h>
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

/* The four exports of the unit under test. */
#define ms_fill_window_list oracle_list_ms_fill_window_list
#define ms_check_window_property_setting oracle_list_ms_check_window_property_setting
#define ms_find_window oracle_list_ms_find_window
#define ms_find_window_top_level oracle_list_ms_find_window_top_level

/* The metadata unit compiled into this translation unit: its own exports, and
 * the two Win32 calls it makes that the list unit makes too. */
#define ms_build_window_strings oracle_list_ms_build_window_strings
#define ms_get_window_exe oracle_list_ms_get_window_exe
#define ms_get_window_title oracle_list_ms_get_window_title
#define ms_get_window_class oracle_list_ms_get_window_class
#define ms_is_uwp_window oracle_list_ms_is_uwp_window
#define ms_get_uwp_actual_window oracle_list_ms_get_uwp_actual_window

/* The saved-window codec: the oracle's own copies. */
#define ms_window_match_is_internal_exe oracle_ms_window_match_is_internal_exe
#define ms_window_match_is_untitled_explorer oracle_ms_window_match_is_untitled_explorer
#define ms_window_match_is_generic_class oracle_ms_window_match_is_generic_class
#define ms_window_match_is_uwp_class oracle_ms_window_match_is_uwp_class
#define ms_window_match_rating oracle_ms_window_match_rating
#define ms_window_match_encode oracle_ms_window_match_encode
#define ms_window_match_decode oracle_ms_window_match_decode
#define ms_window_match_split oracle_ms_window_match_split

/* The saved-string buffer, to the oracle's bmem. */
#define bmalloc oracle_bmalloc
#define bfree oracle_bfree

/* The dstr writes the codec and the list makes: the oracle's own copies. */
#define dstr_printf oracle_dstr_printf
#define dstr_cat_dstr oracle_dstr_cat_dstr
#define dstr_ncopy oracle_dstr_ncopy
#define dstr_copy oracle_dstr_copy
#define dstr_from_wcs oracle_dstr_from_wcs

/* The property and settings calls, to the oracle's obs-properties. */
#define obs_properties_create oracle_obs_properties_create
#define obs_properties_add_list oracle_obs_properties_add_list
#define obs_properties_destroy oracle_obs_properties_destroy
#define obs_property_list_add_string oracle_obs_property_list_add_string
#define obs_property_list_insert_string oracle_obs_property_list_insert_string
#define obs_property_list_item_count oracle_obs_property_list_item_count
#define obs_property_list_item_disable oracle_obs_property_list_item_disable
#define obs_property_list_item_string oracle_obs_property_list_item_string
#define obs_data_create oracle_obs_data_create
#define obs_data_set_string oracle_obs_data_set_string
#define obs_data_get_string oracle_obs_data_get_string
#define obs_data_release oracle_obs_data_release

/* Every Win32 call, to the fake table below. */
#define GetModuleHandleA oracle_list_fake_GetModuleHandleA
#define ms_get_obfuscated_func oracle_list_fake_ms_get_obfuscated_func
#define GetWindowThreadProcessId oracle_list_fake_GetWindowThreadProcessId
#define GetCurrentProcessId oracle_list_fake_GetCurrentProcessId
#undef GetProcessImageFileNameW
#define GetProcessImageFileNameW oracle_list_fake_GetProcessImageFileNameW
#define CloseHandle oracle_list_fake_CloseHandle
#define GetClassNameW oracle_list_fake_GetClassNameW
#define GetWindowTextLengthW oracle_list_fake_GetWindowTextLengthW
#define GetWindowTextW oracle_list_fake_GetWindowTextW
#define FindWindowExW oracle_list_fake_FindWindowExW
/* The unit calls the generic FindWindowEx(), which winuser.h maps to the A
 * variant when UNICODE is not defined. Point it at the W fake either way. */
#undef FindWindowEx
#define FindWindowEx oracle_list_fake_FindWindowExW
#define IsWindowVisible oracle_list_fake_IsWindowVisible
#define IsIconic oracle_list_fake_IsIconic
#define DwmGetWindowAttribute oracle_list_fake_DwmGetWindowAttribute
#define GetClientRect oracle_list_fake_GetClientRect
#define GetDesktopWindow oracle_list_fake_GetDesktopWindow
#define GetWindow oracle_list_fake_GetWindow
#undef GetWindowLongPtrW
#define GetWindowLongPtrW oracle_list_fake_GetWindowLongPtrW
#undef GetWindowLongPtrA
#define GetWindowLongPtrA oracle_list_fake_GetWindowLongPtrA
#define EnumWindows oracle_list_fake_EnumWindows

/* The renamed names have no declaration of their own: window-helpers.h,
 * window-match.h and obs-properties.h were included by the PCH above, before
 * these renames, so their declarations carry the plain names. */
void oracle_list_ms_fill_window_list(obs_property_t *p, enum window_search_mode mode, add_window_cb callback);
bool oracle_list_ms_check_window_property_setting(obs_properties_t *ppts, obs_property_t *p, obs_data_t *settings,
						  const char *val, size_t idx);
HWND oracle_list_ms_find_window(enum window_search_mode mode, enum window_priority priority, const char *class,
				const char *title, const char *exe);
HWND oracle_list_ms_find_window_top_level(enum window_search_mode mode, enum window_priority priority,
					  const char *class, const char *title, const char *exe);

void oracle_list_ms_build_window_strings(const char *str, char **window_class, char **title, char **exe);
bool oracle_list_ms_get_window_exe(struct dstr *name, HWND window);
void oracle_list_ms_get_window_title(struct dstr *name, HWND hwnd);
void oracle_list_ms_get_window_class(struct dstr *window_class, HWND hwnd);
bool oracle_list_ms_is_uwp_window(HWND hwnd);
HWND oracle_list_ms_get_uwp_actual_window(HWND parent);

bool oracle_ms_window_match_is_internal_exe(const char *exe);
bool oracle_ms_window_match_is_untitled_explorer(const char *exe, bool empty_title);
bool oracle_ms_window_match_is_generic_class(const char *window_class);
bool oracle_ms_window_match_is_uwp_class(const char *window_class);
int oracle_ms_window_match_rating(enum window_priority priority, bool uwp_window, bool generic_class,
				  bool class_matches, bool exe_matches, int title_cmp);
size_t oracle_ms_window_match_encode(const char *str, char *out, size_t out_len);
size_t oracle_ms_window_match_decode(char *str);
bool oracle_ms_window_match_split(const char *str, size_t start[3], size_t len[3]);

void oracle_dstr_printf(struct dstr *dst, const char *format, ...);
void oracle_dstr_cat_dstr(struct dstr *dst, const struct dstr *str);
void oracle_dstr_ncopy(struct dstr *dst, const char *array, size_t len);
void oracle_dstr_copy(struct dstr *dst, const char *array);
void oracle_dstr_from_wcs(struct dstr *dst, const wchar_t *wstr);

void *oracle_bmalloc(size_t size);
void oracle_bfree(void *ptr);

obs_properties_t *oracle_obs_properties_create(void);
obs_property_t *oracle_obs_properties_add_list(obs_properties_t *props, const char *name, const char *description,
					       enum obs_combo_type type, enum obs_combo_format format);
void oracle_obs_properties_destroy(obs_properties_t *props);
void oracle_obs_property_list_add_string(obs_property_t *p, const char *name, const char *val);
void oracle_obs_property_list_insert_string(obs_property_t *p, size_t idx, const char *name, const char *val);
size_t oracle_obs_property_list_item_count(obs_property_t *p);
void oracle_obs_property_list_item_disable(obs_property_t *p, size_t idx, bool disabled);
const char *oracle_obs_property_list_item_string(obs_property_t *p, size_t idx);
obs_data_t *oracle_obs_data_create(void);
void oracle_obs_data_set_string(obs_data_t *data, const char *name, const char *val);
const char *oracle_obs_data_get_string(obs_data_t *data, const char *name);
void oracle_obs_data_release(obs_data_t *data);

/* The Win32 fakes the units call, with the Win32 signatures. */
HMODULE WINAPI oracle_list_fake_GetModuleHandleA(LPCSTR name);
void *oracle_list_fake_ms_get_obfuscated_func(HMODULE module, const char *str, uint64_t val);
DWORD WINAPI oracle_list_fake_GetWindowThreadProcessId(HWND hwnd, LPDWORD process_id);
DWORD WINAPI oracle_list_fake_GetCurrentProcessId(void);
DWORD WINAPI oracle_list_fake_GetProcessImageFileNameW(HANDLE process, LPWSTR image_name, DWORD size);
BOOL WINAPI oracle_list_fake_CloseHandle(HANDLE object);
int WINAPI oracle_list_fake_GetClassNameW(HWND hwnd, LPWSTR class_name, int max_count);
int WINAPI oracle_list_fake_GetWindowTextLengthW(HWND hwnd);
int WINAPI oracle_list_fake_GetWindowTextW(HWND hwnd, LPWSTR text, int max_count);
HWND WINAPI oracle_list_fake_FindWindowExW(HWND parent, HWND after, LPCWSTR class_name, LPCWSTR window_name);
BOOL WINAPI oracle_list_fake_IsWindowVisible(HWND hwnd);
BOOL WINAPI oracle_list_fake_IsIconic(HWND hwnd);
HRESULT WINAPI oracle_list_fake_DwmGetWindowAttribute(HWND hwnd, DWORD attribute, PVOID value, DWORD size);
BOOL WINAPI oracle_list_fake_GetClientRect(HWND hwnd, LPRECT rect);
HWND WINAPI oracle_list_fake_GetDesktopWindow(void);
HWND WINAPI oracle_list_fake_GetWindow(HWND hwnd, UINT command);
LONG_PTR WINAPI oracle_list_fake_GetWindowLongPtrW(HWND hwnd, int index);
LONG WINAPI oracle_list_fake_GetWindowLongPtrA(HWND hwnd, int index);
BOOL WINAPI oracle_list_fake_EnumWindows(WNDENUMPROC callback, LPARAM lparam);
HANDLE WINAPI oracle_list_fake_OpenProcess(DWORD desired_access, BOOL inherit_handle, DWORD process_id);

#include "util/windows/window-helpers-metadata.c.h"
#include "util/windows/window-helpers.c.h"

/* Fixed bounds: no setter allocates. The class buffer is the metadata unit's
 * own GetClassNameW() buffer (256 units), and the title buffers are its
 * 1024-unit stack one and the 1025-unit read the heap path makes, with room
 * for the NUL. */
enum {
	ORACLE_LIST_FAKE_WINDOWS = 8,
	ORACLE_LIST_FAKE_CHILDREN = 4,
	ORACLE_LIST_FAKE_TOP_LEVEL = 8,
	ORACLE_LIST_FAKE_PROCESSES = 8,
	ORACLE_LIST_FAKE_CLASS_CHARS = 256,
	ORACLE_LIST_FAKE_TITLE_CHARS = 2048,
	ORACLE_LIST_FAKE_IMAGE_CHARS = 512,
};

struct oracle_list_fake_window {
	bool used;
	HWND hwnd;
	DWORD process_id;
	/* GetWindowTextW() returns 0 while GetWindowTextLengthW() keeps the
	 * length. */
	bool text_fails;
	size_t class_len;
	wchar_t class_name[ORACLE_LIST_FAKE_CLASS_CHARS];
	size_t title_len;
	wchar_t title[ORACLE_LIST_FAKE_TITLE_CHARS];
	size_t child_count;
	HWND children[ORACLE_LIST_FAKE_CHILDREN];
	/* The window reads of check_window_valid(). */
	bool visible;
	bool iconic;
	bool cloaked;
	LONG right;
	LONG bottom;
	LONG_PTR style;
	LONG_PTR ex_style;
};

struct oracle_list_fake_process {
	bool used;
	DWORD process_id;
	bool open_fails;
	size_t image_len;
	wchar_t image[ORACLE_LIST_FAKE_IMAGE_CHARS];
};

struct oracle_list_fake_table {
	DWORD current_process_id;
	DWORD open_process_calls;
	HWND desktop;
	size_t top_level_count;
	HWND top_level[ORACLE_LIST_FAKE_TOP_LEVEL];
	struct oracle_list_fake_window windows[ORACLE_LIST_FAKE_WINDOWS];
	struct oracle_list_fake_process processes[ORACLE_LIST_FAKE_PROCESSES];
};

#if defined(_MSC_VER)
static __declspec(thread) struct oracle_list_fake_table oracle_list_fake;
#else
static _Thread_local struct oracle_list_fake_table oracle_list_fake;
#endif

static struct oracle_list_fake_window *fake_window(HWND hwnd)
{
	size_t i;

	if (!hwnd)
		return NULL;

	for (i = 0; i < (size_t)ORACLE_LIST_FAKE_WINDOWS; i++) {
		if (oracle_list_fake.windows[i].used && oracle_list_fake.windows[i].hwnd == hwnd)
			return &oracle_list_fake.windows[i];
	}

	return NULL;
}

static struct oracle_list_fake_window *fake_window_slot(HWND hwnd)
{
	struct oracle_list_fake_window *window = fake_window(hwnd);
	size_t i;

	if (window || !hwnd)
		return window;

	for (i = 0; i < (size_t)ORACLE_LIST_FAKE_WINDOWS; i++) {
		if (!oracle_list_fake.windows[i].used) {
			oracle_list_fake.windows[i].used = true;
			oracle_list_fake.windows[i].hwnd = hwnd;
			return &oracle_list_fake.windows[i];
		}
	}

	return NULL;
}

static struct oracle_list_fake_process *fake_process(DWORD process_id)
{
	size_t i;

	for (i = 0; i < (size_t)ORACLE_LIST_FAKE_PROCESSES; i++) {
		if (oracle_list_fake.processes[i].used && oracle_list_fake.processes[i].process_id == process_id)
			return &oracle_list_fake.processes[i];
	}

	return NULL;
}

static struct oracle_list_fake_process *fake_process_slot(DWORD process_id)
{
	struct oracle_list_fake_process *process = fake_process(process_id);
	size_t i;

	if (process)
		return process;

	for (i = 0; i < (size_t)ORACLE_LIST_FAKE_PROCESSES; i++) {
		if (!oracle_list_fake.processes[i].used) {
			oracle_list_fake.processes[i].used = true;
			oracle_list_fake.processes[i].process_id = process_id;
			return &oracle_list_fake.processes[i];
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

/* The child list of `hwnd`: the desktop's is the top-level list, every other
 * window's is its own. NULL for a window that was never added. */
static HWND *child_list(HWND hwnd, size_t *count)
{
	struct oracle_list_fake_window *window;

	if (!hwnd)
		return NULL;

	if (hwnd == oracle_list_fake.desktop) {
		*count = oracle_list_fake.top_level_count;
		return oracle_list_fake.top_level;
	}

	window = fake_window(hwnd);
	if (!window)
		return NULL;

	*count = window->child_count;
	return window->children;
}

/* The window after `hwnd` among its siblings, as GetWindow(GW_HWNDNEXT)
 * answers: NULL at the end and for a window no list holds. */
static HWND next_sibling(HWND hwnd)
{
	size_t count = 0;
	HWND *siblings = child_list(oracle_list_fake.desktop, &count);
	size_t i;

	for (i = 0; i + 1 < count; i++) {
		if (siblings[i] == hwnd)
			return siblings[i + 1];
	}

	for (i = 0; i < (size_t)ORACLE_LIST_FAKE_WINDOWS; i++) {
		struct oracle_list_fake_window *window = &oracle_list_fake.windows[i];
		size_t child;

		if (!window->used)
			continue;
		for (child = 0; child + 1 < window->child_count; child++) {
			if (window->children[child] == hwnd)
				return window->children[child + 1];
		}
	}

	return NULL;
}

/* The fake host the Rust side drives. Declared ahead of the definitions so
 * the oracle also builds under -Wmissing-prototypes. */
void oracle_list_fake_reset(void);
void oracle_list_fake_set_current_process_id(DWORD process_id);
bool oracle_list_fake_set_desktop(HWND desktop);
bool oracle_list_fake_add_window(HWND hwnd, DWORD process_id, const wchar_t *class_name, const wchar_t *title);
bool oracle_list_fake_set_window_state(HWND hwnd, bool visible, bool iconic, bool cloaked, LONG right, LONG bottom,
				       LONG_PTR style, LONG_PTR ex_style);
bool oracle_list_fake_set_children(HWND parent, const HWND *children, size_t count);
bool oracle_list_fake_set_top_level(const HWND *windows, size_t count);
bool oracle_list_fake_set_window_text_fails(HWND hwnd, bool fails);
bool oracle_list_fake_set_process_image(DWORD process_id, const wchar_t *image);

void oracle_list_fake_reset(void)
{
	memset(&oracle_list_fake, 0, sizeof(oracle_list_fake));
}

void oracle_list_fake_set_current_process_id(DWORD process_id)
{
	oracle_list_fake.current_process_id = process_id;
}

bool oracle_list_fake_set_desktop(HWND desktop)
{
	if (!desktop)
		return false;

	oracle_list_fake.desktop = desktop;
	return true;
}

bool oracle_list_fake_add_window(HWND hwnd, DWORD process_id, const wchar_t *class_name, const wchar_t *title)
{
	struct oracle_list_fake_window *window;

	if (!wide_fits(class_name, (size_t)ORACLE_LIST_FAKE_CLASS_CHARS) ||
	    !wide_fits(title, (size_t)ORACLE_LIST_FAKE_TITLE_CHARS))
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

bool oracle_list_fake_set_window_state(HWND hwnd, bool visible, bool iconic, bool cloaked, LONG right, LONG bottom,
				       LONG_PTR style, LONG_PTR ex_style)
{
	struct oracle_list_fake_window *window = fake_window(hwnd);

	if (!window)
		return false;

	window->visible = visible;
	window->iconic = iconic;
	window->cloaked = cloaked;
	window->right = right;
	window->bottom = bottom;
	window->style = style;
	window->ex_style = ex_style;
	return true;
}

bool oracle_list_fake_set_children(HWND parent, const HWND *children, size_t count)
{
	struct oracle_list_fake_window *window = fake_window(parent);
	size_t i;

	if (!window || (count && !children) || count > (size_t)ORACLE_LIST_FAKE_CHILDREN)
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

bool oracle_list_fake_set_top_level(const HWND *windows, size_t count)
{
	size_t i;

	if ((count && !windows) || count > (size_t)ORACLE_LIST_FAKE_TOP_LEVEL)
		return false;

	for (i = 0; i < count; i++) {
		if (!windows[i])
			return false;
	}

	oracle_list_fake.top_level_count = count;
	for (i = 0; i < count; i++)
		oracle_list_fake.top_level[i] = windows[i];

	return true;
}

bool oracle_list_fake_set_window_text_fails(HWND hwnd, bool fails)
{
	struct oracle_list_fake_window *window = fake_window(hwnd);

	if (!window)
		return false;

	window->text_fails = fails;
	return true;
}

bool oracle_list_fake_set_process_image(DWORD process_id, const wchar_t *image)
{
	struct oracle_list_fake_process *process;

	if (!wide_fits(image, (size_t)ORACLE_LIST_FAKE_IMAGE_CHARS))
		return false;

	process = fake_process_slot(process_id);
	if (!process)
		return false;

	wide_copy(process->image, image, &process->image_len);
	return true;
}

HMODULE WINAPI oracle_list_fake_GetModuleHandleA(LPCSTR name)
{
	/* Non-NULL, as kernel32's handle is: the unit only passes it back to the
	 * obfuscated lookup, which ignores it. */
	(void)name;
	return (HMODULE)(void *)&oracle_list_fake;
}

void *oracle_list_fake_ms_get_obfuscated_func(HMODULE module, const char *str, uint64_t val)
{
	/* The lookup resolves to the fake OpenProcess; none of its arguments
	 * play a part. The function pointer is copied, not cast: the repo's
	 * warning bar forbids the conversion. */
	HANDLE(WINAPI * open_process_proc)(DWORD, BOOL, DWORD) = oracle_list_fake_OpenProcess;
	void *func = NULL;

	(void)module;
	(void)str;
	(void)val;

	memcpy(&func, &open_process_proc, sizeof(func));
	return func;
}

HANDLE WINAPI oracle_list_fake_OpenProcess(DWORD desired_access, BOOL inherit_handle, DWORD process_id)
{
	struct oracle_list_fake_process *process = fake_process(process_id);

	(void)desired_access;
	(void)inherit_handle;
	oracle_list_fake.open_process_calls++;

	if (!process || process->open_fails || !process->image_len)
		return NULL;

	/* The handle is the process slot plus one, which
	 * oracle_list_fake_GetProcessImageFileNameW() maps back. */
	return (HANDLE)(DWORD_PTR)((size_t)(process - oracle_list_fake.processes) + 1);
}

DWORD WINAPI oracle_list_fake_GetWindowThreadProcessId(HWND hwnd, LPDWORD process_id)
{
	struct oracle_list_fake_window *window = fake_window(hwnd);

	if (process_id)
		*process_id = window ? window->process_id : 0;

	/* The thread id is of no interest to the units. */
	return 0;
}

DWORD WINAPI oracle_list_fake_GetCurrentProcessId(void)
{
	return oracle_list_fake.current_process_id;
}

DWORD WINAPI oracle_list_fake_GetProcessImageFileNameW(HANDLE process, LPWSTR image_name, DWORD size)
{
	struct oracle_list_fake_process *entry;
	size_t index;
	size_t count;
	size_t i;

	if (!process || !image_name || !size)
		return 0;

	index = (size_t)(DWORD_PTR)process - 1;
	if (index >= (size_t)ORACLE_LIST_FAKE_PROCESSES)
		return 0;

	entry = &oracle_list_fake.processes[index];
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

BOOL WINAPI oracle_list_fake_CloseHandle(HANDLE object)
{
	(void)object;
	return TRUE;
}

int WINAPI oracle_list_fake_GetClassNameW(HWND hwnd, LPWSTR class_name, int max_count)
{
	struct oracle_list_fake_window *window = fake_window(hwnd);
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

int WINAPI oracle_list_fake_GetWindowTextLengthW(HWND hwnd)
{
	struct oracle_list_fake_window *window = fake_window(hwnd);

	return window ? (int)window->title_len : 0;
}

int WINAPI oracle_list_fake_GetWindowTextW(HWND hwnd, LPWSTR text, int max_count)
{
	struct oracle_list_fake_window *window = fake_window(hwnd);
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

HWND WINAPI oracle_list_fake_FindWindowExW(HWND parent, HWND after, LPCWSTR class_name, LPCWSTR window_name)
{
	size_t count = 0;
	HWND *children = child_list(parent, &count);
	size_t index = 0;
	size_t i;

	/* The unit always passes NULL for both filters. */
	(void)class_name;
	(void)window_name;

	if (!children)
		return NULL;

	if (after) {
		for (i = 0; i < count; i++) {
			if (children[i] == after) {
				index = i + 1;
				break;
			}
		}

		if (!index)
			return NULL;
	}

	return index < count ? children[index] : NULL;
}

BOOL WINAPI oracle_list_fake_IsWindowVisible(HWND hwnd)
{
	struct oracle_list_fake_window *window = fake_window(hwnd);

	return window && window->visible;
}

BOOL WINAPI oracle_list_fake_IsIconic(HWND hwnd)
{
	struct oracle_list_fake_window *window = fake_window(hwnd);

	return window && window->iconic;
}

HRESULT WINAPI oracle_list_fake_DwmGetWindowAttribute(HWND hwnd, DWORD attribute, PVOID value, DWORD size)
{
	struct oracle_list_fake_window *window = fake_window(hwnd);

	(void)attribute;

	if (!window || !value || size < sizeof(DWORD))
		return E_INVALIDARG;

	*(DWORD *)value = window->cloaked ? 1u : 0u;
	return S_OK;
}

BOOL WINAPI oracle_list_fake_GetClientRect(HWND hwnd, LPRECT rect)
{
	struct oracle_list_fake_window *window = fake_window(hwnd);

	if (!window || !rect)
		return FALSE;

	rect->left = 0;
	rect->top = 0;
	rect->right = window->right;
	rect->bottom = window->bottom;
	return TRUE;
}

HWND WINAPI oracle_list_fake_GetDesktopWindow(void)
{
	return oracle_list_fake.desktop;
}

HWND WINAPI oracle_list_fake_GetWindow(HWND hwnd, UINT command)
{
	size_t count = 0;
	HWND *children;

	if (command == GW_HWNDNEXT)
		return next_sibling(hwnd);

	children = child_list(hwnd, &count);
	if (!children || !count)
		return NULL;

	return children[0];
}

LONG_PTR WINAPI oracle_list_fake_GetWindowLongPtrW(HWND hwnd, int index)
{
	struct oracle_list_fake_window *window = fake_window(hwnd);

	if (!window)
		return 0;

	return index == GWL_STYLE ? window->style : window->ex_style;
}

LONG WINAPI oracle_list_fake_GetWindowLongPtrA(HWND hwnd, int index)
{
	return (LONG)oracle_list_fake_GetWindowLongPtrW(hwnd, index);
}

BOOL WINAPI oracle_list_fake_EnumWindows(WNDENUMPROC callback, LPARAM lparam)
{
	size_t i;

	if (!callback)
		return FALSE;

	for (i = 0; i < oracle_list_fake.top_level_count; i++) {
		if (!callback(oracle_list_fake.top_level[i], lparam))
			break;
	}

	return TRUE;
}

/* ---- the harness the Tier 3 parity test drives ---- */

/* The `add_window_cb` the harness passes: NULL, or one that accepts or rejects
 * every window, so a list can be built without a Rust closure in C. */
static bool harness_reject(const char *title, const char *window_class, const char *exe)
{
	(void)title;
	(void)window_class;
	(void)exe;
	return false;
}

static bool harness_accept(const char *title, const char *window_class, const char *exe)
{
	(void)title;
	(void)window_class;
	(void)exe;
	return true;
}

/* A property list with one string combo named "window", as a capture source
 * makes it. */
static obs_property_t *harness_property(obs_properties_t **ppts)
{
	*ppts = obs_properties_create();
	return obs_properties_add_list(*ppts, "window", "Window", OBS_COMBO_TYPE_LIST, OBS_COMBO_FORMAT_STRING);
}

/* The harness entry points the Rust parity test calls. Declared ahead of the
 * definitions for -Wmissing-prototypes. */
obs_property_t *oracle_list_harness_fill(int mode, int callback, obs_properties_t **ppts);
obs_property_t *oracle_list_harness_check(const char *value, const char *const *items, size_t count, size_t idx,
					  obs_properties_t **ppts, bool *inserted);
void oracle_list_harness_destroy(obs_properties_t *ppts);
HWND oracle_list_find_window(int mode, int priority, const char *window_class, const char *title, const char *exe);
HWND oracle_list_find_window_top_level(int mode, int priority, const char *window_class, const char *title,
				       const char *exe);

obs_property_t *oracle_list_harness_fill(int mode, int callback, obs_properties_t **ppts)
{
	obs_property_t *p = harness_property(ppts);

	switch (callback) {
	case 1:
		ms_fill_window_list(p, (enum window_search_mode)mode, harness_reject);
		break;
	case 2:
		ms_fill_window_list(p, (enum window_search_mode)mode, harness_accept);
		break;
	default:
		ms_fill_window_list(p, (enum window_search_mode)mode, NULL);
		break;
	}

	return p;
}

/* One `ms_check_window_property_setting()` run: the list holds `items`, the
 * settings hold `value` under "window", `*inserted` is the result, and the
 * list property is returned so the caller can read the items back.
 */
obs_property_t *oracle_list_harness_check(const char *value, const char *const *items, size_t count, size_t idx,
					  obs_properties_t **ppts, bool *inserted)
{
	obs_property_t *p = harness_property(ppts);
	obs_data_t *settings = obs_data_create();
	size_t i;

	for (i = 0; i < count; i++)
		obs_property_list_add_string(p, items[i], items[i]);

	obs_data_set_string(settings, "window", value);
	*inserted = ms_check_window_property_setting(*ppts, p, settings, "window", idx);
	obs_data_release(settings);

	return p;
}

void oracle_list_harness_destroy(obs_properties_t *ppts)
{
	if (ppts)
		obs_properties_destroy(ppts);
}

HWND oracle_list_find_window(int mode, int priority, const char *window_class, const char *title, const char *exe)
{
	return ms_find_window((enum window_search_mode)mode, (enum window_priority)priority, window_class, title, exe);
}

HWND oracle_list_find_window_top_level(int mode, int priority, const char *window_class, const char *title,
				       const char *exe)
{
	return ms_find_window_top_level((enum window_search_mode)mode, (enum window_priority)priority, window_class,
					title, exe);
}
