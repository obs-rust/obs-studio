//! `oracle_*` build of `libobs/util/windows/window-helpers-metadata.c.h`
//! (oracle/window_helpers_metadata_windows.c): the six metadata exports over a
//! thread-local fake Win32 table, plus the setters and getters the Tier 3
//! parity test fills it with.
//!
//! `struct dstr` stays opaque here: the three `name` outputs are `*mut c_void`,
//! and the test passes `obs_util::ffi::dstr::dstr`, whose layout is the C's.
//! Every `oracle_fake_*` setter copies its strings into fixed arrays and none
//! allocates; the table is thread-local, so parallel tests never race.
//!
//! Windows only, as the C file is.

use core::ffi::{c_char, c_void};

unsafe extern "C" {
    /// The C unit's `ms_build_window_strings()`, renamed. Pure: it decodes the
    /// saved string and allocates the three outputs through the Rust `bmalloc`
    /// shim, so the caller frees each non-NULL one with `bfree`.
    pub fn oracle_ms_build_window_strings(
        str: *const c_char,
        class: *mut *mut c_char,
        title: *mut *mut c_char,
        exe: *mut *mut c_char,
    );

    /// The C unit's `ms_get_window_exe()`, renamed. `false` only when the
    /// window belongs to the fake current process, leaving `name` untouched;
    /// every other case writes a name and returns `true`.
    pub fn oracle_ms_get_window_exe(name: *mut c_void, window: *mut c_void) -> bool;

    /// The C unit's `ms_get_window_title()`, renamed: `name` is untouched when
    /// the title is empty or `GetWindowTextW()` returned 0.
    pub fn oracle_ms_get_window_title(name: *mut c_void, window: *mut c_void);

    /// The C unit's `ms_get_window_class()`, renamed: `name` is untouched when
    /// `GetClassNameW()` returned 0.
    pub fn oracle_ms_get_window_class(name: *mut c_void, window: *mut c_void);

    /// The C unit's `ms_is_uwp_window()`, renamed.
    pub fn oracle_ms_is_uwp_window(window: *mut c_void) -> bool;

    /// The C unit's `ms_get_uwp_actual_window()`, renamed: the first child
    /// whose process differs from the parent's, or NULL.
    pub fn oracle_ms_get_uwp_actual_window(parent: *mut c_void) -> *mut c_void;

    /// Clears the whole fake table: no windows, no processes, a current
    /// process id of 0 and the `OpenProcess` call count at 0.
    pub fn oracle_fake_reset();

    /// `GetCurrentProcessId()`.
    pub fn oracle_fake_set_current_process_id(process_id: u32);

    /// Adds a window, or replaces the class, title and process id of one
    /// already added. `class_name` and `title` are NUL-terminated UTF-16, as
    /// `dstr_from_wcs()` converts them back; either may be NULL for an empty
    /// one. `false` for a NULL handle, a full table, a class over 255 units or
    /// a title over 2047. A window's child list survives a second add.
    pub fn oracle_fake_add_window(
        hwnd: *mut c_void,
        process_id: u32,
        class_name: *const u16,
        title: *const u16,
    ) -> bool;

    /// Makes `GetWindowTextW()` return 0 for `hwnd` while
    /// `GetWindowTextLengthW()` keeps its length. `false` for a window that
    /// was not added.
    pub fn oracle_fake_set_window_text_fails(hwnd: *mut c_void, fails: bool) -> bool;

    /// Replaces `parent`'s child list, in `FindWindowExW()` order. `false` for
    /// a window that was not added, more than 4 children, or a NULL child.
    pub fn oracle_fake_set_children(
        parent: *mut c_void,
        children: *const *mut c_void,
        count: usize,
    ) -> bool;

    /// Sets `process_id`'s `GetProcessImageFileNameW()` path, NUL-terminated
    /// UTF-16. `false` for a full table or a path over 511 units.
    pub fn oracle_fake_set_process_image(process_id: u32, image: *const u16) -> bool;

    /// Makes `OpenProcess()` fail for `process_id` even when it has an image.
    /// `false` for a full table.
    pub fn oracle_fake_fail_open_process(process_id: u32, fails: bool) -> bool;

    /// How many times the fake `OpenProcess()` ran since the last reset. The
    /// unit reaches it through the obfuscated lookup, so a non-zero count says
    /// the hybrid path ran, not a shortcut.
    pub fn oracle_fake_open_process_calls() -> u32;
}
