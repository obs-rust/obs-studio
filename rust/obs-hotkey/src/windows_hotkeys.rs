//! Safe core of the Windows hotkey platform (#7074): the platform context
//! the hotkey engine fills and polls, and the key names `obs_key_to_str()`
//! and `obs_key_combination_to_str()` compose.
//!
//! The C half is `libobs/obs-windows-hotkeys.c.h`. It keeps the branches,
//! the order and the arguments; every allocation, `obs->hotkeys` read, Win32
//! call, translation and name lookup, `dstr` call and already-Rust
//! `obs_windows_keys_*` call is a step of `obs-windows-hotkeys-adapter.c.h`.
//! This module makes the decisions: which step runs, in what order, and
//! what a failed one means. The key map itself is [`crate::windows_keys`].
//!
//! What the core does not own is the `bzalloc`ed platform table, the
//! `obs->hotkeys.translations[]` strings and the `dstr`s: they stay behind
//! [`Host`], whose shipped implementation (`ffi/windows_hotkeys.rs` over
//! `obs-windows-hotkeys-adapter.c.h`) keeps every pointer on its side of the
//! ABI.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

use core::mem::size_of;

use crate::windows_keys::{self as wk, COMBINATION_MAX};

pub use crate::windows_keys::{OBS_KEY_LAST_VALUE, OBS_KEY_NONE, OBS_KEY_PAUSE, VK_LWIN, VK_RWIN};

/// `struct obs_key_combination`: the modifiers (`INTERACT_*` bits) and the
/// key `obs_key_combination_to_str()` names.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct KeyCombination {
    pub modifiers: u32,
    pub key: i32,
}

/// The C state the platform runs on. Each method is one step of
/// `obs-windows-hotkeys-adapter.c.h`.
pub trait Host {
    /// `struct obs_core_hotkeys *`.
    type Hotkeys: Copy;
    /// `struct obs_hotkeys_platform *`: the `bzalloc`ed table, or `None`
    /// for NULL.
    type Platform: Copy;
    /// `struct dstr`: the caller's text, or a combination key's.
    type Dstr: Default;

    /// `bzalloc(size)`, or `None` for NULL.
    fn bzalloc(&mut self, size: usize) -> Option<Self::Platform>;

    /// `bfree(ptr)`; `None` is the C's NULL.
    fn bfree(&mut self, ptr: Option<Self::Platform>);

    /// `hotkeys->platform_context` of the caller's `obs_core_hotkeys`.
    fn platform_context(&self, hotkeys: Self::Hotkeys) -> Option<Self::Platform>;

    /// `hotkeys->platform_context = platform` on the caller's
    /// `obs_core_hotkeys`.
    fn set_platform_context(&mut self, hotkeys: Self::Hotkeys, platform: Option<Self::Platform>);

    /// `platform->vk_codes[key] = vk`.
    fn set_vk_code(&mut self, platform: Self::Platform, key: i32, vk: i32);

    /// `obs_windows_keys_virtual_key(key)`.
    fn virtual_key(&mut self, key: i32) -> i32;

    /// `obs_windows_keys_either_win(key)`.
    fn either_win(&mut self, key: i32) -> bool;

    /// `obs_windows_keys_name(key, &number)`: the route and its number.
    fn name(&mut self, key: i32) -> wk::Name;

    /// `obs_windows_keys_scan_code(vk, mapped)`.
    fn scan_code(&mut self, vk: i32, mapped: u32) -> u32;

    /// `obs_windows_keys_system_name(key, scan_code)`.
    fn system_name(&mut self, key: i32, scan_code: u32) -> bool;

    /// `obs_windows_keys_from_virtual_key(platform->vk_codes, code)`,
    /// reading the table of `obs->hotkeys.platform_context` inside the
    /// step, as the adapter does.
    fn key_from_virtual_key(&mut self, code: i32) -> i32;

    /// `obs_windows_keys_to_virtual_key(key, windows_vk_codes)`, reading
    /// the table of `obs->hotkeys.platform_context` through the callback
    /// inside the step, as the adapter does.
    fn to_virtual_key(&mut self, key: i32) -> i32;

    /// `obs_windows_keys_combination(modifiers, key, keys)`: how many keys
    /// it wrote into `keys`.
    fn combination(&mut self, modifiers: u32, key: i32, keys: &mut [i32; COMBINATION_MAX])
    -> usize;

    /// `GetAsyncKeyState(vk)`.
    fn get_async_key_state(&mut self, vk: i32) -> i16;

    /// `MapVirtualKey(vk, type)`.
    fn map_virtual_key(&mut self, vk: i32, type_: u32) -> u32;

    /// `GetKeyNameTextW(scan_code, name, 128)`; the buffer is the C's
    /// 128-wide `wchar_t name[128]`, and the result is its return value.
    fn get_key_name_text_w(&mut self, scan_code: u32, name: &mut [u16; 128]) -> i32;

    /// `obs->hotkeys.translations[key]`, or `None` for NULL.
    fn translation(&mut self, key: i32) -> Option<Vec<u8>>;

    /// `obs_get_hotkey_translation(key, def)`, or `None` for NULL.
    fn get_hotkey_translation(
        &mut self,
        key: i32,
        def: &'static core::ffi::CStr,
    ) -> Option<Vec<u8>>;

    /// `obs_key_to_name(key)`, or `None` for NULL.
    fn key_to_name(&mut self, key: i32) -> Option<Vec<u8>>;

    /// `dstr_printf(str, "F%d", number)`.
    fn dstr_printf_f(&mut self, str: &mut Self::Dstr, number: i32);

    /// `dstr_printf(str, "Mouse %d", number)`.
    fn dstr_printf_mouse(&mut self, str: &mut Self::Dstr, number: i32);

    /// `dstr_copy(str, array)`; `None` is the C's NULL.
    fn dstr_copy(&mut self, str: &mut Self::Dstr, array: Option<&[u8]>);

    /// `dstr_from_wcs(str, wstr)`.
    fn dstr_from_wcs(&mut self, str: &mut Self::Dstr, wstr: &[u16]);

    /// `dstr_is_empty(str)`.
    fn dstr_is_empty(&self, str: &Self::Dstr) -> bool;

    /// `dstr_cat(str, array)`.
    fn dstr_cat(&mut self, str: &mut Self::Dstr, array: &[u8]);

    /// `dstr_cat_dstr(str, other)`.
    fn dstr_cat_dstr(&mut self, str: &mut Self::Dstr, other: &Self::Dstr);

    /// `dstr_free(str)`.
    fn dstr_free(&mut self, str: &mut Self::Dstr);
}

/// `obs_hotkeys_platform_init()`: allocate the platform, fill `vk_codes`
/// from `obs_windows_keys_virtual_key()` for every key, and store it.
/// Answers true even when the allocation fails, as the C does (it then
/// dereferences the NULL; the safe core stores `None` and skips the fill).
pub fn platform_init<H: Host>(host: &mut H, hotkeys: H::Hotkeys) -> bool {
    let platform = host.bzalloc(size_of::<[i32; OBS_KEY_LAST_VALUE]>());
    host.set_platform_context(hotkeys, platform);

    if let Some(platform) = platform {
        for index in 0..OBS_KEY_LAST_VALUE {
            let Ok(key) = i32::try_from(index) else {
                break;
            };
            let vk = host.virtual_key(key);
            host.set_vk_code(platform, key, vk);
        }
    }

    true
}

/// `obs_hotkeys_platform_free()`: free the platform and clear the pointer.
pub fn platform_free<H: Host>(host: &mut H, hotkeys: H::Hotkeys) {
    let platform = host.platform_context(hotkeys);
    host.bfree(platform);
    host.set_platform_context(hotkeys, None);
}

/// `vk_down(vk)`: whether the key's down bit (bit 15) is set.
fn vk_down<H: Host>(host: &mut H, vk: i32) -> bool {
    let state = host.get_async_key_state(vk);

    state < 0
}
/// `obs_hotkeys_platform_is_pressed()`: either Windows key for
/// `OBS_KEY_META`, else the key's own virtual key. The `context` argument
/// is ignored, as in the C.
pub fn platform_is_pressed<H: Host>(host: &mut H, key: i32) -> bool {
    if host.either_win(key) {
        return vk_down(host, VK_LWIN) || vk_down(host, VK_RWIN);
    }

    let vk = host.to_virtual_key(key);

    vk_down(host, vk)
}

/// `obs_key_to_str()`: name `key` into `str`.
pub fn key_to_str<H: Host>(host: &mut H, key: i32, str: &mut H::Dstr) {
    let mut name = [0u16; 128];

    match host.name(key) {
        wk::Name::None => return,
        wk::Name::F(number) => {
            host.dstr_printf_f(str, number);
            return;
        }
        wk::Name::Mouse(number) => {
            if let Some(text) = host.translation(key) {
                host.dstr_copy(str, Some(&text));
            } else {
                host.dstr_printf_mouse(str, number);
            }
            return;
        }
        wk::Name::Pause => {
            let text = host.get_hotkey_translation(key, c"Pause");
            host.dstr_copy(str, text.as_deref());
            return;
        }
        wk::Name::Meta => {
            let text = host.get_hotkey_translation(key, c"Windows");
            host.dstr_copy(str, text.as_deref());
            return;
        }
        wk::Name::System => {}
    }

    let vk = host.to_virtual_key(key);
    let mapped = host.map_virtual_key(vk, 0);
    let scan_code = host.scan_code(vk, mapped);

    if host.system_name(key, scan_code) && host.get_key_name_text_w(scan_code, &mut name) != 0 {
        host.dstr_from_wcs(str, &name);
    } else if key != OBS_KEY_NONE {
        let fallback = host.key_to_name(key);
        host.dstr_copy(str, fallback.as_deref());
    }
}

/// `obs_key_from_virtual_key()`: the first key whose `vk_codes` entry is
/// `code`, or `OBS_KEY_NONE`.
pub fn key_from_virtual_key<H: Host>(host: &mut H, code: i32) -> i32 {
    host.key_from_virtual_key(code)
}

/// `obs_key_to_virtual_key()`: `VK_LWIN` for `OBS_KEY_META`, else the key's
/// entry in the platform's `vk_codes` table.
pub fn key_to_virtual_key<H: Host>(host: &mut H, key: i32) -> i32 {
    host.to_virtual_key(key)
}

/// `add_combo_key()`: name one combination part into `str`, joining with
/// `" + "` when both the part and `str` are non-empty.
fn add_combo_key<H: Host>(host: &mut H, key: i32, str: &mut H::Dstr) {
    let mut key_str = H::Dstr::default();

    key_to_str(host, key, &mut key_str);

    if !host.dstr_is_empty(&key_str) {
        if !host.dstr_is_empty(str) {
            host.dstr_cat(str, b" + ");
        }
        host.dstr_cat_dstr(str, &key_str);
    }

    host.dstr_free(&mut key_str);
}
/// `obs_key_combination_to_str()`: name every part of `combination()` into
/// `str`, in order.
pub fn key_combination_to_str<H: Host>(
    host: &mut H,
    combination: KeyCombination,
    str: &mut H::Dstr,
) {
    let mut keys = [OBS_KEY_NONE; COMBINATION_MAX];
    let num = host.combination(combination.modifiers, combination.key, &mut keys);

    for key in keys.iter().take(num) {
        add_combo_key(host, *key, str);
    }
}
