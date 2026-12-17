/* Test-only oracle host for libobs/obs-windows-hotkeys.c.h (#7074): the
 * Windows hotkey platform over a fake Win32 and fake obs core - the
 * GetAsyncKeyState/MapVirtualKey/GetKeyNameTextW calls, the
 * obs->hotkeys platform context and translations, and the allocation and
 * dstr calls the file and its adapter make all land in one ordered trace.
 *
 * Two translation units include this header: windows_hotkeys_windows.c
 * holds the fakes, the driver and the file under test, and
 * windows_hotkeys_adapter_windows.c compiles the adapter
 * (obs-windows-hotkeys-adapter.c.h) the hybrid keeps. Both need the renames
 * below to be active before their precompiled header, so the adapter's
 * calls resolve to the fakes here. The adapter's own windows_hotkeys_* step
 * names are not renamed: the two translation units share them, the
 * reference calling what the adapter defines. */
#pragma once

#include <stddef.h>

/* The fake obs core (the reference and the adapter both read `obs`). */
extern struct obs_core *oracle_windows_hotkeys_obs;
#define obs oracle_windows_hotkeys_obs

/* The allocation, dstr, translation and name calls the reference and the
 * adapter make, renamed before the precompiled header so its declarations
 * carry the oracle names. bzalloc() and the inline dstr_free()/dstr_cat()
 * reach bmalloc()/bfree() and dstr_ncat(); those are renamed too, so their
 * calls land in the fakes. obs_get_hotkey_translation is renamed to a
 * distinct lookup, not oracle_obs_get_hotkey_translation, which
 * oracle/hotkey_key_translation.c already defines over its own core. */
#define bmalloc oracle_windows_hotkeys_bmalloc
#define bfree oracle_windows_hotkeys_bfree
#define dstr_printf oracle_windows_hotkeys_dstr_printf
#define dstr_copy oracle_windows_hotkeys_dstr_copy
#define dstr_from_wcs oracle_windows_hotkeys_dstr_from_wcs
#define dstr_cat_dstr oracle_windows_hotkeys_dstr_cat_dstr
#define dstr_ncat oracle_windows_hotkeys_dstr_ncat
#define obs_get_hotkey_translation oracle_windows_hotkeys_get_hotkey_translation_lookup
#define obs_key_to_name oracle_windows_hotkeys_key_to_name_lookup

/* The already-Rust key map calls, renamed to recording wrappers of the
 * reference copies in oracle/windows_keys.c. */
#define obs_windows_keys_virtual_key oracle_windows_hotkeys_keys_virtual_key
#define obs_windows_keys_either_win oracle_windows_hotkeys_keys_either_win
#define obs_windows_keys_name oracle_windows_hotkeys_keys_name
#define obs_windows_keys_scan_code oracle_windows_hotkeys_keys_scan_code
#define obs_windows_keys_system_name oracle_windows_hotkeys_keys_system_name
#define obs_windows_keys_from_virtual_key oracle_windows_hotkeys_keys_from_virtual_key
#define obs_windows_keys_to_virtual_key oracle_windows_hotkeys_keys_to_virtual_key
#define obs_windows_keys_combination oracle_windows_hotkeys_keys_combination

/* The file's includes, in their own order (the adapter includes this pch
 * first). */
#include "build/libobs-ported-windows-hotkeys.pch.h"

/* The file's own functions, renamed only now, after the headers declared
 * the originals, so the oracle does not inherit their EXPORT; the
 * prototypes below are what -Wmissing-prototypes wants ahead of the
 * definitions. */
#define obs_hotkeys_platform_init oracle_windows_hotkeys_platform_init
#define obs_hotkeys_platform_free oracle_windows_hotkeys_platform_free
#define obs_hotkeys_platform_is_pressed oracle_windows_hotkeys_platform_is_pressed
#define obs_key_to_str oracle_windows_hotkeys_key_to_str
#define obs_key_combination_to_str oracle_windows_hotkeys_key_combination_to_str
#define obs_key_from_virtual_key oracle_windows_hotkeys_key_from_virtual_key
#define obs_key_to_virtual_key oracle_windows_hotkeys_key_to_virtual_key

bool oracle_windows_hotkeys_platform_init(struct obs_core_hotkeys *hotkeys);
void oracle_windows_hotkeys_platform_free(struct obs_core_hotkeys *hotkeys);
bool oracle_windows_hotkeys_platform_is_pressed(obs_hotkeys_platform_t *context, obs_key_t key);
void oracle_windows_hotkeys_key_to_str(obs_key_t key, struct dstr *str);
void oracle_windows_hotkeys_key_combination_to_str(obs_key_combination_t combination, struct dstr *str);
obs_key_t oracle_windows_hotkeys_key_from_virtual_key(int code);
int oracle_windows_hotkeys_key_to_virtual_key(obs_key_t key);

/* The Win32 calls the adapter makes, renamed only now for the same reason:
 * their declarations come from <windows.h>, which marks them
 * __declspec(dllimport), and a definition cannot be. winuser.h makes
 * MapVirtualKey() a macro (the A or W variant), so it is undefined first. */
#define GetAsyncKeyState oracle_windows_hotkeys_get_async_key_state_win32
#undef MapVirtualKey
#define MapVirtualKey oracle_windows_hotkeys_map_virtual_key_win32
#define GetKeyNameTextW oracle_windows_hotkeys_get_key_name_text_w_win32

short WINAPI oracle_windows_hotkeys_get_async_key_state_win32(int vk);
UINT WINAPI oracle_windows_hotkeys_map_virtual_key_win32(UINT vk, UINT type);
int WINAPI oracle_windows_hotkeys_get_key_name_text_w_win32(LONG lparam, LPWSTR buffer, int size);

/* The fakes the adapter's steps call, defined by
 * oracle/windows_hotkeys_windows.c. */
int oracle_windows_hotkeys_keys_virtual_key(obs_key_t key);
bool oracle_windows_hotkeys_keys_either_win(obs_key_t key);
enum obs_windows_keys_name oracle_windows_hotkeys_keys_name(obs_key_t key, int *number);
uint32_t oracle_windows_hotkeys_keys_scan_code(int vk, uint32_t mapped);
bool oracle_windows_hotkeys_keys_system_name(obs_key_t key, uint32_t scan_code);
obs_key_t oracle_windows_hotkeys_keys_from_virtual_key(const int *vk_codes, int code);
int oracle_windows_hotkeys_keys_to_virtual_key(obs_key_t key, obs_windows_keys_table_fn vk_codes);
size_t oracle_windows_hotkeys_keys_combination(uint32_t modifiers, obs_key_t key, obs_key_t *keys);

const char *oracle_windows_hotkeys_get_hotkey_translation_lookup(obs_key_t key, const char *def);
const char *oracle_windows_hotkeys_key_to_name_lookup(obs_key_t key);

/* ---- trace ---------------------------------------------------------- */

/* Every call the C makes that the Rust core also makes, in order. The names
 * are the ones tests/hotkey/windows_hotkeys_fake.rs records. */
void oracle_windows_hotkeys_trace(const char *event);
size_t oracle_windows_hotkeys_trace_len(void);
const char *oracle_windows_hotkeys_trace_at(size_t index);

/* ---- the driver ----------------------------------------------------- */

/* One scenario per branch of the platform and of the name routes. */
enum oracle_windows_hotkeys_scenario {
	ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_F = 0,
	ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_MOUSE_TRANSLATION = 1,
	ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_MOUSE_FALLBACK = 2,
	ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_PAUSE_TRANSLATION = 3,
	ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_PAUSE_DEFAULT = 4,
	ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_META_TRANSLATION = 5,
	ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_META_DEFAULT = 6,
	ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_SYSTEM_NAME = 7,
	ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_SYSTEM_NAME_FAILS = 8,
	ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_SYSTEM_NAME_EMPTY = 9,
	ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_VK_FALLBACK = 10,
	ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_NONE = 11,
	ORACLE_WINDOWS_HOTKEYS_COMBINATION_JOINS = 12,
	ORACLE_WINDOWS_HOTKEYS_COMBINATION_SKIPS_EMPTY = 13,
	ORACLE_WINDOWS_HOTKEYS_COMBINATION_EMPTY = 14,
	ORACLE_WINDOWS_HOTKEYS_PLATFORM_INIT_AND_FREE = 15,
	ORACLE_WINDOWS_HOTKEYS_PLATFORM_FREE_NULL = 16,
	ORACLE_WINDOWS_HOTKEYS_PRESSED_EITHER_WIN_LEFT = 17,
	ORACLE_WINDOWS_HOTKEYS_PRESSED_EITHER_WIN_RIGHT = 18,
	ORACLE_WINDOWS_HOTKEYS_PRESSED_EITHER_WIN_NONE = 19,
	ORACLE_WINDOWS_HOTKEYS_PRESSED_KEY_DOWN = 20,
	ORACLE_WINDOWS_HOTKEYS_PRESSED_KEY_OTHER_BIT = 21,
	ORACLE_WINDOWS_HOTKEYS_FROM_VIRTUAL_KEY = 22,
	ORACLE_WINDOWS_HOTKEYS_TO_VIRTUAL_KEY = 23,
	ORACLE_WINDOWS_HOTKEYS_TO_VIRTUAL_KEY_META = 24,
	ORACLE_WINDOWS_HOTKEYS_SCENARIO_COUNT = 25,
};

/* Runs one scenario from a clean host and leaves the trace and its one
 * result behind. */
void oracle_windows_hotkeys_run(int scenario);
/* The scenario's boolean result (pressed / init), or 0. */
int oracle_windows_hotkeys_result_bool(void);
/* The scenario's key text, or "". */
const char *oracle_windows_hotkeys_result_text(void);
/* The platform's vk_codes entry of key after the init scenario, or -1. */
int oracle_windows_hotkeys_result_vk_code(int key);
/* Whether the platform was allocated in the scenario. */
int oracle_windows_hotkeys_platform_allocated(void);
/* Whether platform_context is NULL after the scenario. */
int oracle_windows_hotkeys_platform_null_after_free(void);
