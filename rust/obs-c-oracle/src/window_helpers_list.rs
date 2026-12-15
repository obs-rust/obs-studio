//! `oracle_*` build of `libobs/util/windows/window-helpers.c.h`
//! (oracle/window_helpers_list_windows.c): the four window-helpers exports and
//! the harness the Tier 3 parity test drives them through.
//!
//! The harness builds the `obs_properties_t` / `obs_data_t` the exports take,
//! so those types never reach Rust: [`oracle_list_harness_fill`] returns the
//! list property of a string combo, [`oracle_list_harness_check`] runs one
//! saved-window check against a list of values, and
//! [`oracle_list_harness_destroy`] releases the properties. The list's items
//! are read back through [`crate::obs_properties`]'s item accessors, which are
//! the same property object.
//!
//! The fake Win32 table is thread-local, so parallel tests never race, and
//! every setter copies into fixed arrays without allocating. Handles are
//! opaque: the test hands out its own non-NULL values and never dereferences
//! them.
//!
//! Windows only, as the C file is.

use core::ffi::{c_char, c_int, c_void};

unsafe extern "C" {
    /// `ms_fill_window_list()` on a fresh string combo named `window`:
    /// `mode` is `window_search_mode`, `callback` is 0 for NULL, 1 for a
    /// callback that rejects every window and 2 for one that accepts them
    /// all. The property is the result; free it with
    /// [`oracle_list_harness_destroy`].
    pub fn oracle_list_harness_fill(
        mode: c_int,
        callback: c_int,
        properties: *mut *mut c_void,
    ) -> *mut c_void;

    /// `ms_check_window_property_setting()` on a fresh string combo holding
    /// the `count` values in `items`, with `value` stored under `window`:
    /// `*inserted` is its result, and the returned property is the list.
    pub fn oracle_list_harness_check(
        value: *const c_char,
        items: *const *const c_char,
        count: usize,
        index: usize,
        properties: *mut *mut c_void,
        inserted: *mut bool,
    ) -> *mut c_void;

    /// `obs_properties_destroy()`; NULL is ignored.
    pub fn oracle_list_harness_destroy(properties: *mut c_void);

    /// `ms_find_window()`.
    pub fn oracle_list_find_window(
        mode: c_int,
        priority: c_int,
        window_class: *const c_char,
        title: *const c_char,
        exe: *const c_char,
    ) -> *mut c_void;

    /// `ms_find_window_top_level()`.
    pub fn oracle_list_find_window_top_level(
        mode: c_int,
        priority: c_int,
        window_class: *const c_char,
        title: *const c_char,
        exe: *const c_char,
    ) -> *mut c_void;

    /// `GetWindowTextW()` returns 0 while `GetWindowTextLengthW()` keeps the
    /// length, so the title read fails.
    pub fn oracle_list_fake_set_window_text_fails(hwnd: *mut c_void, fails: bool) -> bool;

    /// Empties the fake table: no windows, no processes, no desktop.
    pub fn oracle_list_fake_reset();

    /// `GetCurrentProcessId()`.
    pub fn oracle_list_fake_set_current_process_id(process_id: u32);

    /// `GetDesktopWindow()`, and the parent whose children are the top-level
    /// list.
    pub fn oracle_list_fake_set_desktop(desktop: *mut c_void) -> bool;

    /// Adds or updates a window: its process id, class name and title, the
    /// last two as NUL-terminated wide strings (`null` is empty).
    pub fn oracle_list_fake_add_window(
        hwnd: *mut c_void,
        process_id: u32,
        class_name: *const u16,
        title: *const u16,
    ) -> bool;

    /// The window reads `check_window_valid()` makes: visibility, minimised,
    /// DWM cloaking, the client rect size, `GWL_STYLE` and `GWL_EXSTYLE`.
    #[allow(clippy::too_many_arguments)]
    pub fn oracle_list_fake_set_window_state(
        hwnd: *mut c_void,
        visible: bool,
        iconic: bool,
        cloaked: bool,
        right: i32,
        bottom: i32,
        style: isize,
        ex_style: isize,
    ) -> bool;

    /// The child list `FindWindowExW()` walks for this window.
    pub fn oracle_list_fake_set_children(
        parent: *mut c_void,
        children: *const *mut c_void,
        count: usize,
    ) -> bool;

    /// The top-level list, in `EnumWindows()` and Z order.
    pub fn oracle_list_fake_set_top_level(windows: *const *mut c_void, count: usize) -> bool;

    /// The image `GetProcessImageFileNameW()` answers for this process, and
    /// so whether `OpenProcess()` succeeds for it.
    pub fn oracle_list_fake_set_process_image(process_id: u32, image: *const u16) -> bool;
}
