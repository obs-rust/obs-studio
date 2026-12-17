//! C ABI for `libobs/obs-windows-hotkeys.c.h` (#7074): the Windows hotkey
//! platform's context, pressed check and key names.
//!
//! `obs_hotkeys_platform_init()`, `obs_hotkeys_platform_free()` and
//! `obs_hotkeys_platform_is_pressed()` are declared in `obs-internal.h`
//! without `EXPORT`, so the shims stay hidden
//! (`libobs/cmake/rust-hidden.d/obs-hotkey-windows_hotkeys.txt`).
//! `obs_key_to_str()`, `obs_key_from_virtual_key()`,
//! `obs_key_to_virtual_key()` and `obs_key_combination_to_str()` are
//! declared `EXPORT` in `obs-hotkey.h`, so
//! `libobs/cmake/rust-exports.d/obs-hotkey-windows_hotkeys.txt` lists them
//! and Windows exports them. `obs_key_combination_to_str()` is also
//! defined by `ffi::key_combination` on Unix; each platform lists it for
//! its own build.
//!
//! Every Win32 call, `dstr` call, allocation, translation and name lookup
//! and already-Rust `obs_windows_keys_*` call is a `windows_hotkeys_*`
//! step of `obs-windows-hotkeys-adapter.c.h`, compiled in the
//! `libobs.rust-windows-hotkeys` group. The safe core in
//! [`crate::windows_hotkeys`] makes the decisions; this file keeps every
//! pointer, allocation and C string on its side of the ABI. The module is
//! `#[cfg(windows)]`: elsewhere the C definition stays and this file has no
//! code.
//!
//! `obs_key_t` and `enum obs_windows_keys_name` are C enums, passed as
//! `int`; `short`, `UINT` and `wchar_t` are `i16`, `u32` and `u16` on
//! Windows. The platform and `obs_core_hotkeys` pointers are opaque.
//!
//! Intentional differences from C, only where C has undefined behavior:
//! a null `str` to `obs_key_to_str()` or `obs_key_combination_to_str()`
//! does nothing (C dereferences it), as the Unix shim in
//! `obs-key-combination-host-posix.c.h` does.

#[cfg(windows)]
mod shims {
    use std::ffi::{CStr, c_char, c_int, c_void};
    use std::ptr;

    use obs_util::ffi::dstr::dstr;

    use crate::ffi::nix_hotkey_state::obs_key_combination;
    use crate::ffi::portal_shortcut_ids::DstrText;
    use crate::ffi::windows_keys::{
        OBS_WINDOWS_KEYS_NAME_F, OBS_WINDOWS_KEYS_NAME_META, OBS_WINDOWS_KEYS_NAME_MOUSE,
        OBS_WINDOWS_KEYS_NAME_PAUSE, OBS_WINDOWS_KEYS_NAME_SYSTEM,
    };
    use crate::windows_hotkeys::{self as core, Host, KeyCombination};
    use crate::windows_keys::{self as wk, COMBINATION_MAX};

    unsafe extern "C" {
        fn windows_hotkeys_bzalloc(size: usize) -> *mut c_void;
        fn windows_hotkeys_bfree(ptr: *mut c_void);
        fn windows_hotkeys_platform_context(hotkeys: *mut c_void) -> *mut c_void;
        fn windows_hotkeys_set_platform_context(hotkeys: *mut c_void, platform: *mut c_void);
        fn windows_hotkeys_set_vk_code(platform: *mut c_void, key: c_int, vk: c_int);
        fn windows_hotkeys_virtual_key(key: c_int) -> c_int;
        fn windows_hotkeys_either_win(key: c_int) -> bool;
        fn windows_hotkeys_name(key: c_int, number: *mut c_int) -> c_int;
        fn windows_hotkeys_scan_code(vk: c_int, mapped: u32) -> u32;
        fn windows_hotkeys_system_name(key: c_int, scan_code: u32) -> bool;
        fn windows_hotkeys_from_virtual_key(code: c_int) -> c_int;
        fn windows_hotkeys_to_virtual_key(key: c_int) -> c_int;
        fn windows_hotkeys_combination(modifiers: u32, key: c_int, keys: *mut c_int) -> usize;
        fn windows_hotkeys_get_async_key_state(vk: c_int) -> i16;
        fn windows_hotkeys_map_virtual_key(vk: c_int, type_: u32) -> u32;
        fn windows_hotkeys_get_key_name_text_w(
            scan_code: u32,
            name: *mut u16,
            size: c_int,
        ) -> c_int;
        fn windows_hotkeys_translation(key: c_int) -> *const c_char;
        fn windows_hotkeys_get_hotkey_translation(key: c_int, def: *const c_char) -> *const c_char;
        fn windows_hotkeys_key_to_name(key: c_int) -> *const c_char;
        fn windows_hotkeys_dstr_printf_f(str: *mut dstr, number: c_int);
        fn windows_hotkeys_dstr_printf_mouse(str: *mut dstr, number: c_int);
        fn windows_hotkeys_dstr_copy(str: *mut dstr, array: *const c_char);
        fn windows_hotkeys_dstr_from_wcs(str: *mut dstr, wstr: *const u16);
        fn windows_hotkeys_dstr_is_empty(str: *const dstr) -> bool;
        fn windows_hotkeys_dstr_cat(str: *mut dstr, array: *const c_char);
        fn windows_hotkeys_dstr_cat_dstr(dst: *mut dstr, src: *const dstr);
        fn windows_hotkeys_dstr_free(str: *mut dstr);
    }

    /// The adapter: each `Host` step is one `windows_hotkeys_*` function
    /// of `obs-windows-hotkeys-adapter.c.h`.
    struct Adapter;

    /// The bytes of a NUL-terminated string, or `None` for NULL.
    ///
    /// # Safety
    ///
    /// `text` is null or a NUL-terminated string.
    unsafe fn cstr(text: *const c_char) -> Option<Vec<u8>> {
        if text.is_null() {
            return None;
        }
        // SAFETY: the caller's guarantee.
        Some(unsafe { CStr::from_ptr(text) }.to_bytes().to_vec())
    }

    /// A NUL-terminated copy of `bytes`, for a `const char *` argument.
    fn nul_terminated(bytes: &[u8]) -> Vec<u8> {
        let mut text = bytes.to_vec();
        text.push(0);
        text
    }

    /// A caller's `struct dstr` as the pointer the adapter takes.
    fn dstr_ptr(str: &mut DstrText) -> *mut dstr {
        ptr::from_mut(str).cast::<dstr>()
    }

    impl Host for Adapter {
        type Hotkeys = *mut c_void;
        type Platform = *mut c_void;
        type Dstr = DstrText;

        fn bzalloc(&mut self, size: usize) -> Option<Self::Platform> {
            // SAFETY: a zeroed allocation of `size` bytes, freed once by
            // `bfree`.
            let platform = unsafe { windows_hotkeys_bzalloc(size) };
            if platform.is_null() {
                None
            } else {
                Some(platform)
            }
        }

        fn bfree(&mut self, platform: Option<Self::Platform>) {
            let platform = platform.unwrap_or(ptr::null_mut());
            // SAFETY: `platform` came from `bzalloc` or is null, freed once.
            unsafe { windows_hotkeys_bfree(platform) };
        }

        fn platform_context(&self, hotkeys: Self::Hotkeys) -> Option<Self::Platform> {
            // SAFETY: `hotkeys` is the caller's live `obs_core_hotkeys`.
            let platform = unsafe { windows_hotkeys_platform_context(hotkeys) };
            if platform.is_null() {
                None
            } else {
                Some(platform)
            }
        }

        fn set_platform_context(
            &mut self,
            hotkeys: Self::Hotkeys,
            platform: Option<Self::Platform>,
        ) {
            // SAFETY: `hotkeys` is the caller's live `obs_core_hotkeys`;
            // `platform` came from `bzalloc` or is null.
            unsafe {
                windows_hotkeys_set_platform_context(hotkeys, platform.unwrap_or(ptr::null_mut()))
            };
        }

        fn set_vk_code(&mut self, platform: Self::Platform, key: i32, vk: i32) {
            // SAFETY: `platform` is the table `bzalloc` returned, `key` is
            // one of its `OBS_KEY_LAST_VALUE` entries.
            unsafe { windows_hotkeys_set_vk_code(platform, key, vk) };
        }

        fn virtual_key(&mut self, key: i32) -> i32 {
            // SAFETY: `obs_windows_keys_virtual_key()` reads the key map.
            unsafe { windows_hotkeys_virtual_key(key) }
        }

        fn either_win(&mut self, key: i32) -> bool {
            // SAFETY: `obs_windows_keys_either_win()` reads the key map.
            unsafe { windows_hotkeys_either_win(key) }
        }

        fn name(&mut self, key: i32) -> wk::Name {
            let mut number = 0;
            // SAFETY: `number` is writable for the call.
            let route = unsafe { windows_hotkeys_name(key, &raw mut number) };
            match route {
                OBS_WINDOWS_KEYS_NAME_F => wk::Name::F(number),
                OBS_WINDOWS_KEYS_NAME_MOUSE => wk::Name::Mouse(number),
                OBS_WINDOWS_KEYS_NAME_PAUSE => wk::Name::Pause,
                OBS_WINDOWS_KEYS_NAME_META => wk::Name::Meta,
                OBS_WINDOWS_KEYS_NAME_SYSTEM => wk::Name::System,
                // OBS_WINDOWS_KEYS_NAME_NONE, and any route C never returns.
                _ => wk::Name::None,
            }
        }

        fn scan_code(&mut self, vk: i32, mapped: u32) -> u32 {
            // SAFETY: `obs_windows_keys_scan_code()` reads the key map.
            unsafe { windows_hotkeys_scan_code(vk, mapped) }
        }

        fn system_name(&mut self, key: i32, scan_code: u32) -> bool {
            // SAFETY: `obs_windows_keys_system_name()` reads the key map.
            unsafe { windows_hotkeys_system_name(key, scan_code) }
        }

        fn key_from_virtual_key(&mut self, code: i32) -> i32 {
            // SAFETY: the platform table is initialized and live.
            unsafe { windows_hotkeys_from_virtual_key(code) }
        }

        fn to_virtual_key(&mut self, key: i32) -> i32 {
            // SAFETY: the platform table is initialized and live.
            unsafe { windows_hotkeys_to_virtual_key(key) }
        }

        fn combination(
            &mut self,
            modifiers: u32,
            key: i32,
            keys: &mut [i32; COMBINATION_MAX],
        ) -> usize {
            // SAFETY: `keys` holds `COMBINATION_MAX` writable `obs_key_t`s.
            unsafe { windows_hotkeys_combination(modifiers, key, keys.as_mut_ptr()) }
        }

        fn get_async_key_state(&mut self, vk: i32) -> i16 {
            // SAFETY: `GetAsyncKeyState(vk)` for a virtual key.
            unsafe { windows_hotkeys_get_async_key_state(vk) }
        }

        fn map_virtual_key(&mut self, vk: i32, type_: u32) -> u32 {
            // SAFETY: `MapVirtualKey(vk, type)` for a virtual key.
            unsafe { windows_hotkeys_map_virtual_key(vk, type_) }
        }

        fn get_key_name_text_w(&mut self, scan_code: u32, name: &mut [u16; 128]) -> i32 {
            // SAFETY: `name` is the C's 128-`wchar_t` buffer, writable for
            // the call.
            unsafe { windows_hotkeys_get_key_name_text_w(scan_code, name.as_mut_ptr(), 128) }
        }

        fn translation(&mut self, key: i32) -> Option<Vec<u8>> {
            // SAFETY: the adapter returns a string that stays live for the
            // call, or null.
            let text = unsafe { windows_hotkeys_translation(key) };
            // SAFETY: the adapter returns null or a NUL-terminated string.
            unsafe { cstr(text) }
        }

        fn get_hotkey_translation(&mut self, key: i32, def: &'static CStr) -> Option<Vec<u8>> {
            // SAFETY: `def` is NUL-terminated; the adapter returns a string
            // that stays live for the call, or null.
            let text = unsafe { windows_hotkeys_get_hotkey_translation(key, def.as_ptr()) };
            // SAFETY: the adapter returns null or a NUL-terminated string.
            unsafe { cstr(text) }
        }

        fn key_to_name(&mut self, key: i32) -> Option<Vec<u8>> {
            // SAFETY: the adapter returns a string that stays live for the
            // call, or null.
            let text = unsafe { windows_hotkeys_key_to_name(key) };
            // SAFETY: the adapter returns null or a NUL-terminated string.
            unsafe { cstr(text) }
        }

        fn dstr_printf_f(&mut self, str: &mut Self::Dstr, number: i32) {
            // SAFETY: `str` is a live dstr for the call.
            unsafe { windows_hotkeys_dstr_printf_f(dstr_ptr(str), number) };
        }

        fn dstr_printf_mouse(&mut self, str: &mut Self::Dstr, number: i32) {
            // SAFETY: `str` is a live dstr for the call.
            unsafe { windows_hotkeys_dstr_printf_mouse(dstr_ptr(str), number) };
        }

        fn dstr_copy(&mut self, str: &mut Self::Dstr, array: Option<&[u8]>) {
            let text = array.map(nul_terminated);
            let array = text
                .as_ref()
                .map_or(ptr::null(), |text| text.as_ptr().cast::<c_char>());
            // SAFETY: `str` is a live dstr and `array` is null or
            // NUL-terminated for the call.
            unsafe { windows_hotkeys_dstr_copy(dstr_ptr(str), array) };
        }

        fn dstr_from_wcs(&mut self, str: &mut Self::Dstr, wstr: &[u16]) {
            // SAFETY: `str` is a live dstr and `wstr` is the C's
            // NUL-terminated 128-`wchar_t` name buffer.
            unsafe { windows_hotkeys_dstr_from_wcs(dstr_ptr(str), wstr.as_ptr()) };
        }

        fn dstr_is_empty(&self, str: &Self::Dstr) -> bool {
            // SAFETY: `str` is a live dstr, read only.
            unsafe { windows_hotkeys_dstr_is_empty(ptr::from_ref(str).cast::<dstr>()) }
        }

        fn dstr_cat(&mut self, str: &mut Self::Dstr, array: &[u8]) {
            let text = nul_terminated(array);
            // SAFETY: `str` is a live dstr and `text` is NUL-terminated for
            // the call.
            unsafe { windows_hotkeys_dstr_cat(dstr_ptr(str), text.as_ptr().cast::<c_char>()) };
        }

        fn dstr_cat_dstr(&mut self, str: &mut Self::Dstr, other: &Self::Dstr) {
            // SAFETY: two live dstrs.
            unsafe {
                windows_hotkeys_dstr_cat_dstr(dstr_ptr(str), ptr::from_ref(other).cast::<dstr>())
            };
        }

        fn dstr_free(&mut self, str: &mut Self::Dstr) {
            // SAFETY: `str` is a live dstr, freed once.
            unsafe { windows_hotkeys_dstr_free(dstr_ptr(str)) };
        }
    }

    /// Same contract as C `obs_hotkeys_platform_init`.
    ///
    /// # Safety
    ///
    /// Called by libobs with a live `obs` core; `hotkeys` is its
    /// `struct obs_core_hotkeys` (`&obs->hotkeys`). The pointer is passed
    /// through untouched to the safe core, whose adapter steps act on the
    /// global core.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn obs_hotkeys_platform_init(hotkeys: *mut c_void) -> bool {
        core::platform_init(&mut Adapter, hotkeys)
    }

    /// Same contract as C `obs_hotkeys_platform_free`.
    ///
    /// # Safety
    ///
    /// Called by libobs with a live `obs` core; `hotkeys` is its
    /// `struct obs_core_hotkeys` (`&obs->hotkeys`). The pointer is passed
    /// through untouched to the safe core, whose adapter steps act on the
    /// global core.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn obs_hotkeys_platform_free(hotkeys: *mut c_void) {
        core::platform_free(&mut Adapter, hotkeys);
    }

    /// Same contract as C `obs_hotkeys_platform_is_pressed`; `context` is
    /// ignored, as in the C.
    ///
    /// # Safety
    ///
    /// Called by libobs with a live `obs` core and the platform initialized
    /// (the adapter maps the key through `obs->hotkeys.platform_context`).
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn obs_hotkeys_platform_is_pressed(
        _context: *mut c_void,
        key: c_int,
    ) -> bool {
        core::platform_is_pressed(&mut Adapter, key)
    }

    /// Same contract as C `obs_key_to_str`.
    ///
    /// # Safety
    ///
    /// `str` is null or a valid `struct dstr`; the platform is initialized
    /// when `key` has a system name (the C reads
    /// `obs->hotkeys.platform_context`).
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn obs_key_to_str(key: c_int, str: *mut dstr) {
        if str.is_null() {
            return;
        }
        // SAFETY: a valid dstr, the caller's for this call.
        let text = unsafe { DstrText::of(str) };
        core::key_to_str(&mut Adapter, key, text);
    }

    /// Same contract as C `obs_key_from_virtual_key`.
    ///
    /// # Safety
    ///
    /// Called with the platform initialized (the adapter reads
    /// `obs->hotkeys.platform_context`).
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn obs_key_from_virtual_key(code: c_int) -> c_int {
        core::key_from_virtual_key(&mut Adapter, code)
    }

    /// Same contract as C `obs_key_to_virtual_key`.
    ///
    /// # Safety
    ///
    /// Called with the platform initialized for any key other than Meta
    /// (the adapter reads `obs->hotkeys.platform_context`).
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn obs_key_to_virtual_key(key: c_int) -> c_int {
        core::key_to_virtual_key(&mut Adapter, key)
    }

    /// Same contract as C `obs_key_combination_to_str`.
    ///
    /// # Safety
    ///
    /// `str` is null or a valid `struct dstr`; the platform is initialized
    /// when a part names a key (the C reads
    /// `obs->hotkeys.platform_context`).
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn obs_key_combination_to_str(
        combination: obs_key_combination,
        str: *mut dstr,
    ) {
        if str.is_null() {
            return;
        }
        let combination = KeyCombination {
            modifiers: combination.modifiers,
            key: combination.key,
        };
        // SAFETY: a valid dstr, the caller's for this call.
        let text = unsafe { DstrText::of(str) };
        core::key_combination_to_str(&mut Adapter, combination, text);
    }
}

#[cfg(windows)]
pub use shims::*;
