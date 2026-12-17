#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <windows.h>

#include "obs-internal.h"
#include "obs.h"
#include "obs-hotkey.h"
#include "obs-windows-keys.h"
#include "util/dstr.h"

/* The C half of obs-windows-hotkeys.c.h (#7074): the allocation, the
 * platform context, the Win32 key calls and name lookup, the key
 * translations and names, every dstr call and the eight already-Rust
 * obs_windows_keys_* calls, one step each:
 * windows_hotkeys_bzalloc(), windows_hotkeys_bfree(),
 * windows_hotkeys_platform_context(), windows_hotkeys_set_platform_context(),
 * windows_hotkeys_set_vk_code(), windows_hotkeys_virtual_key(),
 * windows_hotkeys_either_win(), windows_hotkeys_name(),
 * windows_hotkeys_scan_code(), windows_hotkeys_system_name(),
 * windows_hotkeys_from_virtual_key(), windows_hotkeys_to_virtual_key(),
 * windows_hotkeys_combination(), windows_hotkeys_get_async_key_state(),
 * windows_hotkeys_map_virtual_key(), windows_hotkeys_get_key_name_text_w(),
 * windows_hotkeys_translation(), windows_hotkeys_get_hotkey_translation(),
 * windows_hotkeys_key_to_name(), windows_hotkeys_dstr_printf_f(),
 * windows_hotkeys_dstr_printf_mouse(), windows_hotkeys_dstr_copy(),
 * windows_hotkeys_dstr_from_wcs(), windows_hotkeys_dstr_is_empty(),
 * windows_hotkeys_dstr_cat(), windows_hotkeys_dstr_cat_dstr() and
 * windows_hotkeys_dstr_free(). The reference file keeps the branches and
 * their order; the safe core in rust/obs-hotkey/src/windows_hotkeys.rs
 * makes the decisions, so the two can be compared call for call.
 *
 * The steps carry no EXPORT and stay inside libobs; the Rust half of the
 * unit links against them. windows_hotkeys_to_virtual_key() and
 * windows_hotkeys_from_virtual_key() read the vk_codes table of
 * obs->hotkeys.platform_context here, through the windows_vk_codes()
 * callback and the direct field read the C made. */

struct obs_hotkeys_platform {
	int vk_codes[OBS_KEY_LAST_VALUE];
};

/* The Rust half allocates this block from OBS_KEY_LAST_VALUE, so the two
 * sizes have to stay equal: a member added to the struct above has to be
 * mirrored in rust/obs-hotkey/src/windows_hotkeys.rs. */
_Static_assert(sizeof(struct obs_hotkeys_platform) == sizeof(int[OBS_KEY_LAST_VALUE]),
	       "the platform block holds one int per key");

void *windows_hotkeys_bzalloc(size_t size);
void windows_hotkeys_bfree(void *ptr);
obs_hotkeys_platform_t *windows_hotkeys_platform_context(struct obs_core_hotkeys *hotkeys);
void windows_hotkeys_set_platform_context(struct obs_core_hotkeys *hotkeys, obs_hotkeys_platform_t *platform);
void windows_hotkeys_set_vk_code(obs_hotkeys_platform_t *platform, obs_key_t key, int vk);

int windows_hotkeys_virtual_key(obs_key_t key);
bool windows_hotkeys_either_win(obs_key_t key);
enum obs_windows_keys_name windows_hotkeys_name(obs_key_t key, int *number);
uint32_t windows_hotkeys_scan_code(int vk, uint32_t mapped);
bool windows_hotkeys_system_name(obs_key_t key, uint32_t scan_code);
obs_key_t windows_hotkeys_from_virtual_key(int code);
int windows_hotkeys_to_virtual_key(obs_key_t key);
size_t windows_hotkeys_combination(uint32_t modifiers, obs_key_t key, obs_key_t *keys);

short windows_hotkeys_get_async_key_state(int vk);
uint32_t windows_hotkeys_map_virtual_key(int vk, uint32_t type);
int windows_hotkeys_get_key_name_text_w(uint32_t scan_code, wchar_t *name, int size);

const char *windows_hotkeys_translation(obs_key_t key);
const char *windows_hotkeys_get_hotkey_translation(obs_key_t key, const char *def);
const char *windows_hotkeys_key_to_name(obs_key_t key);

void windows_hotkeys_dstr_printf_f(struct dstr *str, int number);
void windows_hotkeys_dstr_printf_mouse(struct dstr *str, int number);
void windows_hotkeys_dstr_copy(struct dstr *str, const char *array);
void windows_hotkeys_dstr_from_wcs(struct dstr *str, const wchar_t *wstr);
bool windows_hotkeys_dstr_is_empty(const struct dstr *str);
void windows_hotkeys_dstr_cat(struct dstr *str, const char *array);
void windows_hotkeys_dstr_cat_dstr(struct dstr *dst, const struct dstr *src);
void windows_hotkeys_dstr_free(struct dstr *str);
