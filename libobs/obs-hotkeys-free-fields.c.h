/******************************************************************************
    Copyright (C) 2014-2015 by Ruwen Hahn <palana@stunned.de>

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#include "libobs/build/libobs.pch.h"

/* Private storage operations for the Rust registry teardown
 * (rust/obs-hotkey/src/ffi/hotkeys_free.rs). The hotkey and pair hashes, the
 * bindings array and the translation table keep their layouts here. */
extern void obs_hotkey_unregister_release_registerer(obs_hotkey_t *hotkey);

obs_hotkey_t *obs_hotkeys_free_first_hotkey(void);
void obs_hotkeys_free_remove_hotkey(obs_hotkey_t *hotkey);
void obs_hotkeys_free_free_name(obs_hotkey_t *hotkey);
void obs_hotkeys_free_free_description(obs_hotkey_t *hotkey);
void obs_hotkeys_free_release_registerer(obs_hotkey_t *hotkey);
void obs_hotkeys_free_free_hotkey(obs_hotkey_t *hotkey);
obs_hotkey_pair_t *obs_hotkeys_free_first_pair(void);
void obs_hotkeys_free_remove_pair(obs_hotkey_pair_t *pair);
void obs_hotkeys_free_free_pair(obs_hotkey_pair_t *pair);
void obs_hotkeys_free_free_bindings(void);
size_t obs_hotkeys_free_translation_count(void);
bool obs_hotkeys_free_has_translation(size_t key);
void obs_hotkeys_free_clear_translation(size_t key);

obs_hotkey_t *obs_hotkeys_free_first_hotkey(void)
{
	return obs->hotkeys.hotkeys;
}

void obs_hotkeys_free_remove_hotkey(obs_hotkey_t *hotkey)
{
	HASH_DEL(obs->hotkeys.hotkeys, hotkey);
}

void obs_hotkeys_free_free_name(obs_hotkey_t *hotkey)
{
	bfree(hotkey->name);
}

void obs_hotkeys_free_free_description(obs_hotkey_t *hotkey)
{
	bfree(hotkey->description);
}

void obs_hotkeys_free_release_registerer(obs_hotkey_t *hotkey)
{
	obs_hotkey_unregister_release_registerer(hotkey);
}

void obs_hotkeys_free_free_hotkey(obs_hotkey_t *hotkey)
{
	bfree(hotkey);
}

obs_hotkey_pair_t *obs_hotkeys_free_first_pair(void)
{
	return obs->hotkeys.hotkey_pairs;
}

void obs_hotkeys_free_remove_pair(obs_hotkey_pair_t *pair)
{
	HASH_DEL(obs->hotkeys.hotkey_pairs, pair);
}

void obs_hotkeys_free_free_pair(obs_hotkey_pair_t *pair)
{
	bfree(pair);
}

void obs_hotkeys_free_free_bindings(void)
{
	da_free(obs->hotkeys.bindings);
}

size_t obs_hotkeys_free_translation_count(void)
{
	return OBS_KEY_LAST_VALUE;
}

bool obs_hotkeys_free_has_translation(size_t key)
{
	return obs->hotkeys.translations[key] != NULL;
}

void obs_hotkeys_free_clear_translation(size_t key)
{
	bfree(obs->hotkeys.translations[key]);
	obs->hotkeys.translations[key] = NULL;
}
