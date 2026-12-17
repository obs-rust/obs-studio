//! `oracle_*` build of `libobs/obs-windows-hotkeys.c.h` (#7074): the Windows
//! hotkey platform over the fake Win32 and fake obs core of
//! oracle/windows_hotkeys_windows.c: the unmodified C compiled with its
//! exported functions renamed, so it can link next to the Rust shims. The
//! adapter the hybrid keeps is compiled from
//! oracle/windows_hotkeys_adapter_windows.c, so its steps run against the
//! same fakes and land in the same trace.
//!
//! One driver, `oracle_windows_hotkeys_run()`, runs one scenario from a
//! clean host and leaves the trace of the calls it made and its results
//! behind for the parity test.

use core::ffi::{c_char, c_int};

unsafe extern "C" {
    /// Runs one `oracle_windows_hotkeys_scenario` from a clean host and
    /// leaves the trace and its results behind.
    pub fn oracle_windows_hotkeys_run(scenario: c_int);
    /// How many calls the scenario made.
    pub fn oracle_windows_hotkeys_trace_len() -> usize;
    /// The `index`th call; a NUL-terminated name.
    pub fn oracle_windows_hotkeys_trace_at(index: usize) -> *const c_char;
    /// The scenario's boolean result (`platform_is_pressed`, the platform
    /// init answer, a key or a virtual key), or 0.
    pub fn oracle_windows_hotkeys_result_bool() -> c_int;
    /// The scenario's key text, or `""`.
    pub fn oracle_windows_hotkeys_result_text() -> *const c_char;
    /// The platform's `vk_codes` entry of `key` after the init scenario, or
    /// -1.
    pub fn oracle_windows_hotkeys_result_vk_code(key: c_int) -> c_int;
    /// Whether the platform was allocated in the scenario.
    pub fn oracle_windows_hotkeys_platform_allocated() -> c_int;
    /// Whether the caller's `platform_context` is NULL after the scenario.
    pub fn oracle_windows_hotkeys_platform_null_after_free() -> c_int;
}

/// `ORACLE_WINDOWS_HOTKEYS_SCENARIO_COUNT` of
/// oracle/windows_hotkeys_host.h: one per scenario below.
pub const SCENARIO_COUNT: c_int = 25;

/// `ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_F`.
pub const KEY_TO_STR_F: c_int = 0;
/// `ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_MOUSE_TRANSLATION`.
pub const KEY_TO_STR_MOUSE_TRANSLATION: c_int = 1;
/// `ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_MOUSE_FALLBACK`.
pub const KEY_TO_STR_MOUSE_FALLBACK: c_int = 2;
/// `ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_PAUSE_TRANSLATION`.
pub const KEY_TO_STR_PAUSE_TRANSLATION: c_int = 3;
/// `ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_PAUSE_DEFAULT`.
pub const KEY_TO_STR_PAUSE_DEFAULT: c_int = 4;
/// `ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_META_TRANSLATION`.
pub const KEY_TO_STR_META_TRANSLATION: c_int = 5;
/// `ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_META_DEFAULT`.
pub const KEY_TO_STR_META_DEFAULT: c_int = 6;
/// `ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_SYSTEM_NAME`.
pub const KEY_TO_STR_SYSTEM_NAME: c_int = 7;
/// `ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_SYSTEM_NAME_FAILS`.
pub const KEY_TO_STR_SYSTEM_NAME_FAILS: c_int = 8;
/// `ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_SYSTEM_NAME_EMPTY`.
pub const KEY_TO_STR_SYSTEM_NAME_EMPTY: c_int = 9;
/// `ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_VK_FALLBACK`.
pub const KEY_TO_STR_VK_FALLBACK: c_int = 10;
/// `ORACLE_WINDOWS_HOTKEYS_KEY_TO_STR_NONE`.
pub const KEY_TO_STR_NONE: c_int = 11;
/// `ORACLE_WINDOWS_HOTKEYS_COMBINATION_JOINS`.
pub const COMBINATION_JOINS: c_int = 12;
/// `ORACLE_WINDOWS_HOTKEYS_COMBINATION_SKIPS_EMPTY`.
pub const COMBINATION_SKIPS_EMPTY: c_int = 13;
/// `ORACLE_WINDOWS_HOTKEYS_COMBINATION_EMPTY`.
pub const COMBINATION_EMPTY: c_int = 14;
/// `ORACLE_WINDOWS_HOTKEYS_PLATFORM_INIT_AND_FREE`.
pub const PLATFORM_INIT_AND_FREE: c_int = 15;
/// `ORACLE_WINDOWS_HOTKEYS_PLATFORM_FREE_NULL`.
pub const PLATFORM_FREE_NULL: c_int = 16;
/// `ORACLE_WINDOWS_HOTKEYS_PRESSED_EITHER_WIN_LEFT`.
pub const PRESSED_EITHER_WIN_LEFT: c_int = 17;
/// `ORACLE_WINDOWS_HOTKEYS_PRESSED_EITHER_WIN_RIGHT`.
pub const PRESSED_EITHER_WIN_RIGHT: c_int = 18;
/// `ORACLE_WINDOWS_HOTKEYS_PRESSED_EITHER_WIN_NONE`.
pub const PRESSED_EITHER_WIN_NONE: c_int = 19;
/// `ORACLE_WINDOWS_HOTKEYS_PRESSED_KEY_DOWN`.
pub const PRESSED_KEY_DOWN: c_int = 20;
/// `ORACLE_WINDOWS_HOTKEYS_PRESSED_KEY_OTHER_BIT`.
pub const PRESSED_KEY_OTHER_BIT: c_int = 21;
/// `ORACLE_WINDOWS_HOTKEYS_FROM_VIRTUAL_KEY`.
pub const FROM_VIRTUAL_KEY: c_int = 22;
/// `ORACLE_WINDOWS_HOTKEYS_TO_VIRTUAL_KEY`.
pub const TO_VIRTUAL_KEY: c_int = 23;
/// `ORACLE_WINDOWS_HOTKEYS_TO_VIRTUAL_KEY_META`.
pub const TO_VIRTUAL_KEY_META: c_int = 24;
