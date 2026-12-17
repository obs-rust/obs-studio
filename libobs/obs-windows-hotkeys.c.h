#include "libobs/build/libobs-ported-windows-hotkeys.pch.h"

/* The Windows hotkey platform (#7074): the platform context, whether a key
 * is pressed, and the key names. Every Win32 call, dstr call, allocation,
 * translation lookup and already-Rust windows_keys call is a
 * windows_hotkeys_* step of obs-windows-hotkeys-adapter.c.h, so the safe
 * core in rust/obs-hotkey/src/windows_hotkeys.rs can ask for the same work
 * in the same order. */

bool obs_hotkeys_platform_init(struct obs_core_hotkeys *hotkeys)
{
	hotkeys->platform_context = windows_hotkeys_bzalloc(sizeof(obs_hotkeys_platform_t));

	for (size_t i = 0; i < OBS_KEY_LAST_VALUE; i++)
		windows_hotkeys_set_vk_code(hotkeys->platform_context, (obs_key_t)i,
					    windows_hotkeys_virtual_key((obs_key_t)i));

	return true;
}

void obs_hotkeys_platform_free(struct obs_core_hotkeys *hotkeys)
{
	windows_hotkeys_bfree(hotkeys->platform_context);
	hotkeys->platform_context = NULL;
}

static bool vk_down(DWORD vk)
{
	short state = windows_hotkeys_get_async_key_state((int)vk);
	bool down = (state & 0x8000) != 0;

	return down;
}

bool obs_hotkeys_platform_is_pressed(obs_hotkeys_platform_t *context, obs_key_t key)
{
	if (windows_hotkeys_either_win(key)) {
		return vk_down(VK_LWIN) || vk_down(VK_RWIN);
	}

	UNUSED_PARAMETER(context);
	return vk_down((DWORD)windows_hotkeys_to_virtual_key(key));
}

void obs_key_to_str(obs_key_t key, struct dstr *str)
{
	wchar_t name[128] = L"";
	UINT scan_code;
	int vk;
	int number = 0;

	switch (windows_hotkeys_name(key, &number)) {
	case OBS_WINDOWS_KEYS_NAME_NONE:
		return;

	case OBS_WINDOWS_KEYS_NAME_F:
		windows_hotkeys_dstr_printf_f(str, number);
		return;
	case OBS_WINDOWS_KEYS_NAME_MOUSE:
		if (windows_hotkeys_translation(key)) {
			windows_hotkeys_dstr_copy(str, windows_hotkeys_translation(key));
		} else {
			windows_hotkeys_dstr_printf_mouse(str, number);
		}
		return;
	case OBS_WINDOWS_KEYS_NAME_PAUSE:
		windows_hotkeys_dstr_copy(str, windows_hotkeys_get_hotkey_translation(key, "Pause"));
		return;

	case OBS_WINDOWS_KEYS_NAME_META:
		windows_hotkeys_dstr_copy(str, windows_hotkeys_get_hotkey_translation(key, "Windows"));
		return;

	case OBS_WINDOWS_KEYS_NAME_SYSTEM:
		break;
	}

	vk = windows_hotkeys_to_virtual_key(key);
	scan_code = windows_hotkeys_scan_code(vk, windows_hotkeys_map_virtual_key(vk, 0));

	if (windows_hotkeys_system_name(key, scan_code) &&
	    windows_hotkeys_get_key_name_text_w(scan_code, name, 128) != 0) {
		windows_hotkeys_dstr_from_wcs(str, name);
	} else if (key != OBS_KEY_NONE) {
		windows_hotkeys_dstr_copy(str, windows_hotkeys_key_to_name(key));
	}
}

obs_key_t obs_key_from_virtual_key(int code)
{
	return windows_hotkeys_from_virtual_key(code);
}

int obs_key_to_virtual_key(obs_key_t key)
{
	return windows_hotkeys_to_virtual_key(key);
}

static inline void add_combo_key(obs_key_t key, struct dstr *str)
{
	struct dstr key_str = {0};

	obs_key_to_str(key, &key_str);

	if (!windows_hotkeys_dstr_is_empty(&key_str)) {
		if (!windows_hotkeys_dstr_is_empty(str)) {
			windows_hotkeys_dstr_cat(str, " + ");
		}
		windows_hotkeys_dstr_cat_dstr(str, &key_str);
	}

	windows_hotkeys_dstr_free(&key_str);
}

void obs_key_combination_to_str(obs_key_combination_t combination, struct dstr *str)
{
	obs_key_t keys[OBS_WINDOWS_KEYS_COMBINATION_MAX];
	size_t num = windows_hotkeys_combination(combination.modifiers, combination.key, keys);

	for (size_t i = 0; i < num; i++) {
		add_combo_key(keys[i], str);
	}
}
