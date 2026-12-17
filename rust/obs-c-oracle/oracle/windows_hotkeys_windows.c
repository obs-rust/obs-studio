/* Test-only oracle: the unmodified libobs/obs-windows-hotkeys.c.h (#7074),
 * the Windows hotkey platform, over a fake Win32 and fake obs core: the
 * GetAsyncKeyState/MapVirtualKey/GetKeyNameTextW calls, the
 * obs->hotkeys platform context and translations, and the allocation and
 * dstr calls land in one ordered trace.
 *
 * The driver runs one scenario from a clean host and leaves the trace and
 * its result behind for the parity test, which runs the same scenario
 * through the Rust core.
 *
 * The adapter's windows_hotkeys_* steps are defined by
 * oracle/windows_hotkeys_adapter_windows.c, which this file's reference
 * calls; the fakes those steps reach are here. Windows-only. */
#include "windows_hotkeys_host.h"

/* The real allocators: the header renamed their declarations and the inline
 * bzalloc()/dstr_free() bodies to the fakes below, so undo the two macros
 * here, or the fakes would call themselves. */
#undef bmalloc
#undef bfree
void *bmalloc(size_t size);
void bfree(void *ptr);

/* The real-named dstr storage of oracle/dstr.c and oracle/dstr_libc.c. */
void oracle_dstr_vprintf(struct dstr *dst, const char *format, va_list args);
void oracle_dstr_copy(struct dstr *dst, const char *array);
void oracle_dstr_from_wcs(struct dstr *dst, const wchar_t *wstr);
void oracle_dstr_cat_dstr(struct dstr *dst, const struct dstr *str);
void oracle_dstr_ncat(struct dstr *dst, const char *array, const size_t len);

/* The reference copies of the key map, from oracle/windows_keys.c. */
int oracle_obs_windows_keys_virtual_key(obs_key_t key);
bool oracle_obs_windows_keys_either_win(obs_key_t key);
enum obs_windows_keys_name oracle_obs_windows_keys_name(obs_key_t key, int *number);
uint32_t oracle_obs_windows_keys_scan_code(int vk, uint32_t mapped);
bool oracle_obs_windows_keys_system_name(obs_key_t key, uint32_t scan_code);
obs_key_t oracle_obs_windows_keys_from_virtual_key(const int *vk_codes, int code);
int oracle_obs_windows_keys_to_virtual_key(obs_key_t key, obs_windows_keys_table_fn vk_codes);
size_t oracle_obs_windows_keys_combination(uint32_t modifiers, obs_key_t key, obs_key_t *keys);

/* ---- the trace ------------------------------------------------------ */

#define ORACLE_WINDOWS_HOTKEYS_TRACE_MAX 2048
#define ORACLE_WINDOWS_HOTKEYS_EVENT_MAX 256

static char trace_events[ORACLE_WINDOWS_HOTKEYS_TRACE_MAX][ORACLE_WINDOWS_HOTKEYS_EVENT_MAX];
static size_t trace_len;

void oracle_windows_hotkeys_trace(const char *event)
{
	size_t len;

	if (trace_len >= ORACLE_WINDOWS_HOTKEYS_TRACE_MAX)
		return;
	len = strlen(event);
	if (len >= ORACLE_WINDOWS_HOTKEYS_EVENT_MAX)
		len = ORACLE_WINDOWS_HOTKEYS_EVENT_MAX - 1;
	memcpy(trace_events[trace_len], event, len);
	trace_events[trace_len][len] = '\0';
	trace_len++;
}

size_t oracle_windows_hotkeys_trace_len(void)
{
	return trace_len;
}

const char *oracle_windows_hotkeys_trace_at(size_t index)
{
	return index < trace_len ? trace_events[index] : "";
}

static void tracef(const char *event)
{
	oracle_windows_hotkeys_trace(event);
}

/* ---- the fake obs core ---------------------------------------------- */

static struct obs_core fake_core;
static struct obs_hotkeys_platform fake_platform;
struct obs_core *oracle_windows_hotkeys_obs = &fake_core;

/* ---- the knobs ------------------------------------------------------ */

static bool left_win_down;
static bool right_win_down;
static short normal_key_state;
static bool key_name_text_succeeds;
static bool key_name_text_empty;

/* ---- the results ---------------------------------------------------- */

static int result_bool;
static char result_text_buf[ORACLE_WINDOWS_HOTKEYS_EVENT_MAX];
static int platform_allocated;
static int platform_null;
static int result_vk_codes[OBS_KEY_LAST_VALUE];
static int result_vk_codes_valid;

/* ---- the allocators ------------------------------------------------- */

void *oracle_windows_hotkeys_bmalloc(size_t size)
{
	char buf[64];
	snprintf(buf, sizeof(buf), "bzalloc:%zu", size);
	tracef(buf);
	return bmalloc(size);
}

void oracle_windows_hotkeys_bfree(void *ptr)
{
	tracef("bfree");
	bfree(ptr);
}

/* ---- the key map, recorded ------------------------------------------ */

int oracle_windows_hotkeys_keys_virtual_key(obs_key_t key)
{
	int vk = oracle_obs_windows_keys_virtual_key(key);
	char buf[64];
	snprintf(buf, sizeof(buf), "virtual_key:%d:%d", (int)key, vk);
	tracef(buf);
	return vk;
}

bool oracle_windows_hotkeys_keys_either_win(obs_key_t key)
{
	bool either = oracle_obs_windows_keys_either_win(key);
	char buf[64];
	snprintf(buf, sizeof(buf), "either_win:%d:%d", (int)key, either ? 1 : 0);
	tracef(buf);
	return either;
}

enum obs_windows_keys_name oracle_windows_hotkeys_keys_name(obs_key_t key, int *number)
{
	int n = 0;
	enum obs_windows_keys_name name = oracle_obs_windows_keys_name(key, &n);
	char buf[64];
	snprintf(buf, sizeof(buf), "name:%d:%d:%d", (int)key, (int)name, n);
	tracef(buf);
	if (number)
		*number = n;
	return name;
}

uint32_t oracle_windows_hotkeys_keys_scan_code(int vk, uint32_t mapped)
{
	uint32_t scan_code = oracle_obs_windows_keys_scan_code(vk, mapped);
	char buf[96];
	snprintf(buf, sizeof(buf), "scan_code:%d:%u:%u", vk, mapped, scan_code);
	tracef(buf);
	return scan_code;
}

bool oracle_windows_hotkeys_keys_system_name(obs_key_t key, uint32_t scan_code)
{
	bool system = oracle_obs_windows_keys_system_name(key, scan_code);
	char buf[96];
	snprintf(buf, sizeof(buf), "system_name:%d:%u:%d", (int)key, scan_code, system ? 1 : 0);
	tracef(buf);
	return system;
}

obs_key_t oracle_windows_hotkeys_keys_from_virtual_key(const int *vk_codes, int code)
{
	obs_key_t key = oracle_obs_windows_keys_from_virtual_key(vk_codes, code);
	char buf[64];
	snprintf(buf, sizeof(buf), "from_virtual_key:%d:%d", code, (int)key);
	tracef(buf);
	return key;
}

int oracle_windows_hotkeys_keys_to_virtual_key(obs_key_t key, obs_windows_keys_table_fn vk_codes)
{
	int vk = oracle_obs_windows_keys_to_virtual_key(key, vk_codes);
	char buf[64];
	snprintf(buf, sizeof(buf), "to_virtual_key:%d:%d", (int)key, vk);
	tracef(buf);
	return vk;
}

size_t oracle_windows_hotkeys_keys_combination(uint32_t modifiers, obs_key_t key, obs_key_t *keys)
{
	size_t num = oracle_obs_windows_keys_combination(modifiers, key, keys);
	char buf[96];
	snprintf(buf, sizeof(buf), "combination:%u:%d:%zu", modifiers, (int)key, num);
	tracef(buf);
	return num;
}

/* ---- the Win32 fakes ------------------------------------------------ */

short WINAPI oracle_windows_hotkeys_get_async_key_state_win32(int vk)
{
	char buf[64];
	snprintf(buf, sizeof(buf), "get_async_key_state:%d", vk);
	tracef(buf);
	if (vk == VK_LWIN)
		return left_win_down ? (short)-0x8000 : 0;
	if (vk == VK_RWIN)
		return right_win_down ? (short)-0x8000 : 0;
	return normal_key_state;
}

UINT WINAPI oracle_windows_hotkeys_map_virtual_key_win32(UINT vk, UINT type)
{
	char buf[64];
	snprintf(buf, sizeof(buf), "map_virtual_key:%d:%u", (int)vk, type);
	tracef(buf);
	return vk + 1;
}

int WINAPI oracle_windows_hotkeys_get_key_name_text_w_win32(LONG lparam, LPWSTR buffer, int size)
{
	char buf[64];
	char text[64];
	int len;
	snprintf(buf, sizeof(buf), "get_key_name_text_w:%ld", lparam);
	tracef(buf);
	if (!key_name_text_succeeds)
		return 0;
	if (key_name_text_empty)
		return 1;
	snprintf(text, sizeof(text), "name-%ld", lparam);
	len = (int)strlen(text);
	if (len >= size)
		len = size - 1;
	for (int i = 0; i < len; i++)
		buffer[i] = (wchar_t)(unsigned char)text[i];
	buffer[len] = L'\0';
	return len;
}

/* ---- the translation and name lookups ------------------------------- */

const char *oracle_windows_hotkeys_get_hotkey_translation_lookup(obs_key_t key, const char *def)
{
	const char *stored = fake_core.hotkeys.translations[key];
	const char *text = (key == OBS_KEY_NONE) ? NULL : (stored ? stored : def);
	char buf[ORACLE_WINDOWS_HOTKEYS_EVENT_MAX];
	snprintf(buf, sizeof(buf), "get_hotkey_translation:%d:%s:%s", (int)key, def, text ? text : "null");
	tracef(buf);
	return text;
}

const char *oracle_windows_hotkeys_key_to_name_lookup(obs_key_t key)
{
	static char name[64];
	char buf[ORACLE_WINDOWS_HOTKEYS_EVENT_MAX];
	if (key == OBS_KEY_CONTROL) {
		name[0] = '\0';
	} else {
		snprintf(name, sizeof(name), "key-name-%d", (int)key);
	}
	snprintf(buf, sizeof(buf), "key_to_name:%d:%s", (int)key, name);
	tracef(buf);
	return name;
}

/* ---- the dstr fakes ------------------------------------------------- */

void oracle_windows_hotkeys_dstr_printf(struct dstr *dst, const char *format, ...)
{
	char formatted[ORACLE_WINDOWS_HOTKEYS_EVENT_MAX];
	char buf[ORACLE_WINDOWS_HOTKEYS_EVENT_MAX];
	va_list args;
	va_list copy;
	va_start(args, format);
	va_copy(copy, args);
	vsnprintf(formatted, sizeof(formatted), format, copy);
	va_end(copy);
	snprintf(buf, sizeof(buf), "dstr_printf:%s", formatted);
	tracef(buf);
	oracle_dstr_vprintf(dst, format, args);
	va_end(args);
}

void oracle_windows_hotkeys_dstr_copy(struct dstr *dst, const char *array)
{
	char buf[ORACLE_WINDOWS_HOTKEYS_EVENT_MAX];
	snprintf(buf, sizeof(buf), "dstr_copy:%s", array ? array : "null");
	tracef(buf);
	oracle_dstr_copy(dst, array);
}

void oracle_windows_hotkeys_dstr_from_wcs(struct dstr *dst, const wchar_t *wstr)
{
	char buf[ORACLE_WINDOWS_HOTKEYS_EVENT_MAX];
	oracle_dstr_from_wcs(dst, wstr);
	snprintf(buf, sizeof(buf), "dstr_from_wcs:%s", dst->array ? dst->array : "");
	tracef(buf);
}

void oracle_windows_hotkeys_dstr_ncat(struct dstr *dst, const char *array, const size_t len)
{
	char buf[ORACLE_WINDOWS_HOTKEYS_EVENT_MAX];
	snprintf(buf, sizeof(buf), "dstr_cat:%.*s", (int)len, array);
	tracef(buf);
	oracle_dstr_ncat(dst, array, len);
}

void oracle_windows_hotkeys_dstr_cat_dstr(struct dstr *dst, const struct dstr *str)
{
	char buf[ORACLE_WINDOWS_HOTKEYS_EVENT_MAX];
	snprintf(buf, sizeof(buf), "dstr_cat_dstr:%s", str->array ? str->array : "");
	tracef(buf);
	oracle_dstr_cat_dstr(dst, str);
}

/* ---- the file under test -------------------------------------------- */

#include "libobs/obs-windows-hotkeys.c.h"

/* ---- the driver ----------------------------------------------------- */

static void reset_host(void)
{
	for (size_t i = 0; i < OBS_KEY_LAST_VALUE; i++)
		fake_core.hotkeys.translations[i] = NULL;
	memset(&fake_platform, 0, sizeof(fake_platform));
	for (size_t i = 0; i < OBS_KEY_LAST_VALUE; i++)
		fake_platform.vk_codes[i] = oracle_obs_windows_keys_virtual_key((obs_key_t)i);
	fake_core.hotkeys.platform_context = &fake_platform;
	left_win_down = false;
	right_win_down = false;
	normal_key_state = 0;
	key_name_text_succeeds = true;
	key_name_text_empty = false;
	result_bool = 0;
	result_text_buf[0] = '\0';
	platform_allocated = 0;
	platform_null = 0;
	result_vk_codes_valid = 0;
	trace_len = 0;
}

/* The caller frees the dstr after the two naming calls; the Rust test frees
 * its own after comparing, so the cleanup's bfree is dropped from the
 * compared trace (the key_str frees inside add_combo_key() stay). */
static void run_key_to_str(obs_key_t key)
{
	struct dstr str = {0};
	size_t after;
	oracle_windows_hotkeys_key_to_str(key, &str);
	snprintf(result_text_buf, sizeof(result_text_buf), "%s", str.array ? str.array : "");
	after = trace_len;
	dstr_free(&str);
	trace_len = after;
}

static void run_combination(uint32_t modifiers, obs_key_t key)
{
	struct dstr str = {0};
	obs_key_combination_t combination = {0};
	size_t after;
	combination.modifiers = modifiers;
	combination.key = key;
	oracle_windows_hotkeys_key_combination_to_str(combination, &str);
	snprintf(result_text_buf, sizeof(result_text_buf), "%s", str.array ? str.array : "");
	after = trace_len;
	dstr_free(&str);
	trace_len = after;
}

void oracle_windows_hotkeys_run(int scenario)
{
	reset_host();

	switch (scenario) {
	case ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_F:
		run_key_to_str(OBS_KEY_F13);
		break;
	case ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_MOUSE_TRANSLATION:
		fake_core.hotkeys.translations[OBS_KEY_MOUSE1] = "Left click";
		run_key_to_str(OBS_KEY_MOUSE1);
		break;
	case ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_MOUSE_FALLBACK:
		run_key_to_str(OBS_KEY_MOUSE2);
		break;
	case ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_PAUSE_TRANSLATION:
		fake_core.hotkeys.translations[OBS_KEY_PAUSE] = "Pausa";
		run_key_to_str(OBS_KEY_PAUSE);
		break;
	case ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_PAUSE_DEFAULT:
		run_key_to_str(OBS_KEY_PAUSE);
		break;
	case ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_META_TRANSLATION:
		fake_core.hotkeys.translations[OBS_KEY_META] = "Win";
		run_key_to_str(OBS_KEY_META);
		break;
	case ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_META_DEFAULT:
		run_key_to_str(OBS_KEY_META);
		break;
	case ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_SYSTEM_NAME:
		run_key_to_str(OBS_KEY_A);
		break;
	case ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_SYSTEM_NAME_FAILS:
		key_name_text_succeeds = false;
		run_key_to_str(OBS_KEY_A);
		break;
	case ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_SYSTEM_NAME_EMPTY:
		key_name_text_empty = true;
		run_key_to_str(OBS_KEY_A);
		break;
	case ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_VK_FALLBACK:
		/* An OBS_KEY_VK_* key fails the system-name gate, so the name
		 * falls back without asking GetKeyNameTextW(). */
		run_key_to_str(OBS_KEY_VK_CANCEL);
		break;
	case ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_NONE:
		run_key_to_str(OBS_KEY_NONE);
		break;
	case ORACLE_WINDOWS_HOTKEYS_COMBINATION_JOINS:
		/* INTERACT_ALT_KEY | INTERACT_CONTROL_KEY. */
		run_combination(0x8 | 0x4, OBS_KEY_A);
		break;
	case ORACLE_WINDOWS_HOTKEYS_COMBINATION_SKIPS_EMPTY:
		/* INTERACT_CONTROL_KEY: Control's key name is empty, so its part is
		 * skipped and no join is written before Shift. */
		key_name_text_succeeds = false;
		run_combination(0x4, OBS_KEY_SHIFT);
		break;
	case ORACLE_WINDOWS_HOTKEYS_COMBINATION_EMPTY:
		run_combination(0, OBS_KEY_NONE);
		break;
	case ORACLE_WINDOWS_HOTKEYS_PLATFORM_INIT_AND_FREE: {
		struct obs_core_hotkeys hotkeys = {0};
		result_bool = oracle_windows_hotkeys_platform_init(&hotkeys) ? 1 : 0;
		platform_allocated = hotkeys.platform_context != NULL;
		if (platform_allocated) {
			for (size_t i = 0; i < OBS_KEY_LAST_VALUE; i++)
				result_vk_codes[i] = hotkeys.platform_context->vk_codes[i];
			result_vk_codes_valid = 1;
		}
		oracle_windows_hotkeys_platform_free(&hotkeys);
		platform_null = hotkeys.platform_context == NULL;
		break;
	}
	case ORACLE_WINDOWS_HOTKEYS_PLATFORM_FREE_NULL: {
		struct obs_core_hotkeys hotkeys = {0};
		oracle_windows_hotkeys_platform_free(&hotkeys);
		platform_null = hotkeys.platform_context == NULL;
		break;
	}
	case ORACLE_WINDOWS_HOTKEYS_PRESSED_EITHER_WIN_LEFT:
		left_win_down = true;
		result_bool = oracle_windows_hotkeys_platform_is_pressed(NULL, OBS_KEY_META) ? 1 : 0;
		break;
	case ORACLE_WINDOWS_HOTKEYS_PRESSED_EITHER_WIN_RIGHT:
		right_win_down = true;
		result_bool = oracle_windows_hotkeys_platform_is_pressed(NULL, OBS_KEY_META) ? 1 : 0;
		break;
	case ORACLE_WINDOWS_HOTKEYS_PRESSED_EITHER_WIN_NONE:
		result_bool = oracle_windows_hotkeys_platform_is_pressed(NULL, OBS_KEY_META) ? 1 : 0;
		break;
	case ORACLE_WINDOWS_HOTKEYS_PRESSED_KEY_DOWN:
		normal_key_state = (short)-0x8000;
		result_bool = oracle_windows_hotkeys_platform_is_pressed(NULL, OBS_KEY_A) ? 1 : 0;
		break;
	case ORACLE_WINDOWS_HOTKEYS_PRESSED_KEY_OTHER_BIT:
		normal_key_state = 1;
		result_bool = oracle_windows_hotkeys_platform_is_pressed(NULL, OBS_KEY_A) ? 1 : 0;
		break;
	case ORACLE_WINDOWS_HOTKEYS_FROM_VIRTUAL_KEY:
		result_bool = (int)oracle_windows_hotkeys_key_from_virtual_key(
			oracle_obs_windows_keys_virtual_key(OBS_KEY_A));
		break;
	case ORACLE_WINDOWS_HOTKEYS_TO_VIRTUAL_KEY:
		result_bool = oracle_windows_hotkeys_key_to_virtual_key(OBS_KEY_A);
		break;
	case ORACLE_WINDOWS_HOTKEYS_TO_VIRTUAL_KEY_META:
		result_bool = oracle_windows_hotkeys_key_to_virtual_key(OBS_KEY_META);
		break;
	default:
		break;
	}
}

int oracle_windows_hotkeys_result_bool(void)
{
	return result_bool;
}

const char *oracle_windows_hotkeys_result_text(void)
{
	return result_text_buf;
}

int oracle_windows_hotkeys_result_vk_code(int key)
{
	if (!result_vk_codes_valid || key < 0 || key >= (int)OBS_KEY_LAST_VALUE)
		return -1;
	return result_vk_codes[key];
}

int oracle_windows_hotkeys_platform_allocated(void)
{
	return platform_allocated;
}

int oracle_windows_hotkeys_platform_null_after_free(void)
{
	return platform_null;
}
