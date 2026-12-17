#include "libobs/build/libobs-ported-windows-hotkeys.pch.h"

/* The C half of the Windows hotkey platform (#7074). Every allocation,
 * platform-context read and write, Win32 call, translation and name lookup,
 * dstr call and obs_windows_keys_* call of obs-windows-hotkeys.c.h is one
 * step here, so the reference file and the safe core in
 * rust/obs-hotkey/src/windows_hotkeys.rs ask for the same work in the same
 * order. The steps are not static because the Rust half of the unit links
 * against them; they carry no EXPORT and stay inside libobs. */

/* obs_key_to_virtual_key()'s table, read only for a key other than Meta. */
static const int *windows_vk_codes(void)
{
	return obs->hotkeys.platform_context->vk_codes;
}

void *windows_hotkeys_bzalloc(size_t size)
{
	return bzalloc(size);
}

void windows_hotkeys_bfree(void *ptr)
{
	bfree(ptr);
}

obs_hotkeys_platform_t *windows_hotkeys_platform_context(struct obs_core_hotkeys *hotkeys)
{
	return hotkeys->platform_context;
}

void windows_hotkeys_set_platform_context(struct obs_core_hotkeys *hotkeys, obs_hotkeys_platform_t *platform)
{
	hotkeys->platform_context = platform;
}

void windows_hotkeys_set_vk_code(obs_hotkeys_platform_t *platform, obs_key_t key, int vk)
{
	platform->vk_codes[key] = vk;
}

int windows_hotkeys_virtual_key(obs_key_t key)
{
	return obs_windows_keys_virtual_key(key);
}

bool windows_hotkeys_either_win(obs_key_t key)
{
	return obs_windows_keys_either_win(key);
}

enum obs_windows_keys_name windows_hotkeys_name(obs_key_t key, int *number)
{
	return obs_windows_keys_name(key, number);
}

uint32_t windows_hotkeys_scan_code(int vk, uint32_t mapped)
{
	return obs_windows_keys_scan_code(vk, mapped);
}

bool windows_hotkeys_system_name(obs_key_t key, uint32_t scan_code)
{
	return obs_windows_keys_system_name(key, scan_code);
}

obs_key_t windows_hotkeys_from_virtual_key(int code)
{
	obs_hotkeys_platform_t *platform = obs->hotkeys.platform_context;

	return obs_windows_keys_from_virtual_key(platform->vk_codes, code);
}

int windows_hotkeys_to_virtual_key(obs_key_t key)
{
	return obs_windows_keys_to_virtual_key(key, windows_vk_codes);
}

size_t windows_hotkeys_combination(uint32_t modifiers, obs_key_t key, obs_key_t *keys)
{
	return obs_windows_keys_combination(modifiers, key, keys);
}

short windows_hotkeys_get_async_key_state(int vk)
{
	return GetAsyncKeyState(vk);
}

uint32_t windows_hotkeys_map_virtual_key(int vk, uint32_t type)
{
	return MapVirtualKey(vk, type);
}

int windows_hotkeys_get_key_name_text_w(uint32_t scan_code, wchar_t *name, int size)
{
	return GetKeyNameTextW((LONG)scan_code, name, size);
}

const char *windows_hotkeys_translation(obs_key_t key)
{
	return obs->hotkeys.translations[key];
}

const char *windows_hotkeys_get_hotkey_translation(obs_key_t key, const char *def)
{
	return obs_get_hotkey_translation(key, def);
}

const char *windows_hotkeys_key_to_name(obs_key_t key)
{
	return obs_key_to_name(key);
}

void windows_hotkeys_dstr_printf_f(struct dstr *str, int number)
{
	dstr_printf(str, "F%d", number);
}

void windows_hotkeys_dstr_printf_mouse(struct dstr *str, int number)
{
	dstr_printf(str, "Mouse %d", number);
}

void windows_hotkeys_dstr_copy(struct dstr *str, const char *array)
{
	dstr_copy(str, array);
}

void windows_hotkeys_dstr_from_wcs(struct dstr *str, const wchar_t *wstr)
{
	dstr_from_wcs(str, wstr);
}

bool windows_hotkeys_dstr_is_empty(const struct dstr *str)
{
	return dstr_is_empty(str);
}

void windows_hotkeys_dstr_cat(struct dstr *str, const char *array)
{
	dstr_cat(str, array);
}

void windows_hotkeys_dstr_cat_dstr(struct dstr *dst, const struct dstr *src)
{
	dstr_cat_dstr(dst, src);
}

void windows_hotkeys_dstr_free(struct dstr *str)
{
	dstr_free(str);
}
