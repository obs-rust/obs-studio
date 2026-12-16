//! C ABI for `libobs/util/windows/window-helpers.c.h`.
//!
//! The four functions are `EXPORT`ed from libobs (`window-helpers.h`), so the
//! hybrid libobs emits them from `rust-exports.d`. The walk, the rating and
//! the saved-window codec are [`crate::window_helpers`]'s; the Win32 reads are
//! the Windows host's, and the `obs_property_*` / `obs_data_*` calls go back
//! to C through `window-helpers-adapter.c.h`, because obs-util cannot depend
//! on obs-properties.
//!
//! A NULL property list, settings object or value is left alone rather than
//! dereferenced: C's callers always pass them, and a NULL `p` would have
//! crashed C too.

use core::ffi::{CStr, c_char, c_void};
use core::ptr;

use crate::ffi::bmem::{bfree, bmalloc};
use crate::platform::windows::window_helpers::Win32;
use crate::platform::windows::window_helpers_metadata::Window;
use crate::window_helpers::{
    Setting, check_window_property_setting, fill_window_list, find_window, find_window_top_level,
};

// The property and settings calls the C adapter makes.
unsafe extern "C" {
    fn ms_window_helpers_list_add(p: *mut c_void, desc: *const c_char, value: *const c_char);
    fn ms_window_helpers_list_item(p: *mut c_void, idx: usize) -> *const c_char;
    fn ms_window_helpers_list_insert_preserved(
        p: *mut c_void,
        idx: usize,
        desc: *const c_char,
        value: *const c_char,
    );
    fn ms_window_helpers_setting_value(settings: *mut c_void, val: *const c_char) -> *const c_char;
}

/// The bytes of a C string, or `None` for NULL.
///
/// # Safety
///
/// `p` is null or a NUL-terminated string that outlives `'a`.
unsafe fn opt_cstr<'a>(p: *const c_char) -> Option<&'a [u8]> {
    // SAFETY: null or NUL-terminated, as the caller promises.
    (!p.is_null()).then(|| unsafe { CStr::from_ptr(p) }.to_bytes())
}

/// A NUL-terminated `bmalloc` copy of `bytes`, freed by the caller.
///
/// # Safety
///
/// The result must be released with `bfree()`.
unsafe fn alloc_c_str(bytes: &[u8]) -> *mut c_char {
    // SAFETY: the size is `len + 1`, never zero.
    let out = unsafe { bmalloc(bytes.len().saturating_add(1)) }.cast::<u8>();
    // SAFETY: `out` holds `len + 1` bytes.
    unsafe {
        ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len());
        *out.add(bytes.len()) = 0;
    }
    out.cast()
}

/// Runs `f` with a NUL-terminated `bmalloc` copy of `bytes`, freed after.
///
/// # Safety
///
/// `f` must not keep the pointer it is given.
unsafe fn with_c_str<R>(bytes: &[u8], f: impl FnOnce(*const c_char) -> R) -> R {
    // SAFETY: the allocation is released below.
    let ptr = unsafe { alloc_c_str(bytes) };
    let result = f(ptr);
    // SAFETY: `ptr` came from `bmalloc` and is not used again.
    unsafe { bfree(ptr.cast()) };
    result
}

/// Runs `f` with `bytes` as a NUL-terminated `bmalloc` copy, or with NULL.
///
/// # Safety
///
/// `f` must not keep the pointer it is given.
unsafe fn with_opt_c_str<R>(bytes: Option<&[u8]>, f: impl FnOnce(*const c_char) -> R) -> R {
    match bytes {
        // SAFETY: the allocation is released inside `with_c_str`.
        Some(bytes) => unsafe { with_c_str(bytes, f) },
        None => f(ptr::null()),
    }
}

/// Same contract as C `ms_fill_window_list`.
///
/// # Safety
///
/// `p` is null or a valid property list; `callback` is null or a valid
/// `add_window_cb`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ms_fill_window_list(
    p: *mut c_void,
    mode: i32,
    callback: Option<unsafe extern "C" fn(*const c_char, *const c_char, *const c_char) -> bool>,
) {
    if p.is_null() {
        return;
    }

    let mut accept = |title: Option<&[u8]>, class: Option<&[u8]>, exe: Option<&[u8]>| match callback
    {
        // SAFETY: the callback is valid for the call, as the caller promises,
        // and each pointer it is given lives until it returns. An absent
        // field is NULL, as C passes an empty dstr's array.
        Some(callback) => unsafe {
            with_opt_c_str(title, |title| {
                with_opt_c_str(class, |class| {
                    with_opt_c_str(exe, |exe| callback(title, class, exe))
                })
            })
        },
        None => true,
    };

    for entry in fill_window_list(&Win32, mode, &mut accept) {
        // SAFETY: `p` is a valid property list and both strings are
        // NUL-terminated for the call.
        unsafe {
            with_c_str(&entry.desc, |desc| {
                with_c_str(&entry.value, |value| {
                    ms_window_helpers_list_add(p, desc, value);
                })
            });
        }
    }
}

/// Same contract as C `ms_check_window_property_setting`.
///
/// # Safety
///
/// `p` is null or a valid property list; `settings` is null or a valid
/// settings object; `val` is null or a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ms_check_window_property_setting(
    ppts: *mut c_void,
    p: *mut c_void,
    settings: *mut c_void,
    val: *const c_char,
    idx: usize,
) -> bool {
    let _ = ppts;
    if p.is_null() || settings.is_null() {
        return false;
    }

    // SAFETY: the adapter forwards to `obs_data_get_string()`.
    let current = unsafe { opt_cstr(ms_window_helpers_setting_value(settings, val)) };

    let mut items = Vec::new();
    let mut i = 0usize;
    loop {
        // SAFETY: `p` is a valid property list, as the caller promises.
        let item = unsafe { opt_cstr(ms_window_helpers_list_item(p, i)) };
        let Some(item) = item else { break };
        items.push(Some(item));
        i = i.saturating_add(1);
    }

    match check_window_property_setting(current, &items) {
        Setting::Kept => false,
        Setting::Preserved { desc, value } => {
            // SAFETY: `p` is a valid property list and both strings are
            // NUL-terminated for the call.
            unsafe {
                with_c_str(&desc, |desc| {
                    with_c_str(&value, |value| {
                        ms_window_helpers_list_insert_preserved(p, idx, desc, value);
                    })
                });
            }
            true
        }
    }
}

/// Same contract as C `ms_find_window`.
///
/// # Safety
///
/// Each of `class`, `title` and `exe` is null or a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ms_find_window(
    mode: i32,
    priority: i32,
    class: *const c_char,
    title: *const c_char,
    exe: *const c_char,
) -> *mut c_void {
    // SAFETY: each pointer is null or NUL-terminated, as the caller promises.
    let (class, title, exe) = unsafe { (opt_cstr(class), opt_cstr(title), opt_cstr(exe)) };

    find_window(&Win32, mode, priority, class, title, exe).map_or(ptr::null_mut(), Window::as_raw)
}

/// Same contract as C `ms_find_window_top_level`.
///
/// # Safety
///
/// Each of `class`, `title` and `exe` is null or a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ms_find_window_top_level(
    mode: i32,
    priority: i32,
    class: *const c_char,
    title: *const c_char,
    exe: *const c_char,
) -> *mut c_void {
    // SAFETY: each pointer is null or NUL-terminated, as the caller promises.
    let (class, title, exe) = unsafe { (opt_cstr(class), opt_cstr(title), opt_cstr(exe)) };

    find_window_top_level(&Win32, mode, priority, class, title, exe)
        .map_or(ptr::null_mut(), Window::as_raw)
}
