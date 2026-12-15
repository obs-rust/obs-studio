//! C ABI for `libobs/util/windows/window-helpers-metadata.c.h`.
//!
//! The six functions are `EXPORT`ed from libobs (`window-helpers.h`), so the
//! hybrid libobs emits them from `rust-exports.d`. `ms_build_window_strings()`
//! allocates its three outputs with `bmalloc()`, as C does, and the caller
//! frees them with `bfree()`. The title, class and executable outputs of the
//! other functions are written through a `struct dstr`; the Windows host and
//! adapter keep `HWND` and the dstr layout behind this boundary.
//!
//! A NULL title or class dstr is left alone. A NULL `name` out-pointer in
//! `ms_build_window_strings()` is skipped rather than dereferenced.

use core::ffi::{CStr, c_char, c_void};
use core::ptr;

use crate::dstr::Dstr;
use crate::ffi::bmem::bmalloc;
use crate::ffi::dstr as ffi_dstr;
use crate::ffi::dstr::dstr;
use crate::platform::windows::window_helpers_metadata::{Win32, Window};
use crate::window_helpers_metadata::{
    build_window_strings, is_uwp_window, uwp_actual_window, window_class, window_exe, window_title,
};

/// The bytes of a C string, or `None` for NULL.
///
/// # Safety
///
/// `p` is null or a NUL-terminated string that outlives `'a`.
unsafe fn opt_cstr<'a>(p: *const c_char) -> Option<&'a [u8]> {
    // SAFETY: null or NUL-terminated, as the caller promises.
    (!p.is_null()).then(|| unsafe { CStr::from_ptr(p) }.to_bytes())
}

/// `bmalloc` of `bytes` plus a NUL, the allocation `dstr_ncopy()` leaves.
///
/// # Safety
///
/// The result must be released with `bfree()`.
unsafe fn alloc_c_bytes(bytes: &[u8]) -> *mut c_char {
    // SAFETY: the size is `len + 1`, never zero.
    let out = unsafe { bmalloc(bytes.len().saturating_add(1)) }.cast::<u8>();
    // SAFETY: `out` holds `len + 1` bytes.
    unsafe {
        ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len());
        *out.add(bytes.len()) = 0;
    }
    out.cast()
}

/// Stores one `ms_build_window_strings()` output: NULL for an absent field,
/// else a `bmalloc` copy.
///
/// # Safety
///
/// `out` is null or points to a writable `char *`.
unsafe fn write_saved(out: *mut *mut c_char, bytes: Option<&[u8]>) {
    if out.is_null() {
        return;
    }

    let value = match bytes {
        // SAFETY: the allocation is returned to the caller, which frees it.
        Some(bytes) => unsafe { alloc_c_bytes(bytes) },
        None => ptr::null_mut(),
    };
    // SAFETY: `out` is writable, as the caller promises.
    unsafe { *out = value };
}

/// Stores `bytes` in `*d` as `dstr_from_wcs()` stores a converted wide string:
/// an empty result frees the dstr, and a non-empty one keeps its existing
/// capacity when it fits, else grows it like `dstr_resize()`.
///
/// # Safety
///
/// `d` is null or points to a valid `dstr` whose `array` is null or came from
/// `bmalloc`/`brealloc`.
unsafe fn write_dstr(d: *mut dstr, bytes: &[u8]) {
    if d.is_null() {
        return;
    }
    if bytes.is_empty() {
        // SAFETY: the caller guarantees `d` is valid.
        unsafe { ffi_dstr::free(d) };
        return;
    }

    // SAFETY: the caller guarantees `d` is valid.
    let mut model = unsafe { ffi_dstr::read_model(d) };
    model.ensure_capacity(bytes.len().saturating_add(1));
    let capacity = model.capacity();
    // SAFETY: `capacity` is at least `bytes.len() + 1`.
    unsafe { ffi_dstr::write_model(d, Dstr::from_parts(bytes.to_vec(), capacity)) };
}

/// Same contract as C `ms_build_window_strings`.
///
/// # Safety
///
/// `str` is null or a NUL-terminated string; each out-pointer is null or
/// points to a writable `char *`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ms_build_window_strings(
    str: *const c_char,
    class: *mut *mut c_char,
    title: *mut *mut c_char,
    exe: *mut *mut c_char,
) {
    // SAFETY: forwarded to the caller.
    let fields = build_window_strings(unsafe { opt_cstr(str) });
    // SAFETY: each out-pointer is null or writable, as the caller promises.
    unsafe {
        write_saved(class, fields.class.as_deref());
        write_saved(title, fields.title.as_deref());
        write_saved(exe, fields.exe.as_deref());
    }
}

/// Same contract as C `ms_get_window_exe`: `false`, with `name` untouched,
/// only when the window belongs to this process.
///
/// # Safety
///
/// `name` is null or a valid `dstr`; `window` is a window handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ms_get_window_exe(name: *mut dstr, window: *mut c_void) -> bool {
    let host = Win32;
    let Some(exe) = window_exe(&host, Window::from_raw(window)) else {
        return false;
    };

    // SAFETY: forwarded to the caller.
    unsafe { write_dstr(name, &exe) };
    true
}

/// Same contract as C `ms_get_window_title`.
///
/// # Safety
///
/// `name` is null or a valid `dstr`; `window` is a window handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ms_get_window_title(name: *mut dstr, window: *mut c_void) {
    let host = Win32;
    let Some(title) = window_title(&host, Window::from_raw(window)) else {
        return;
    };

    // SAFETY: forwarded to the caller.
    unsafe { write_dstr(name, &title) };
}

/// Same contract as C `ms_get_window_class`.
///
/// # Safety
///
/// `name` is null or a valid `dstr`; `window` is a window handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ms_get_window_class(name: *mut dstr, window: *mut c_void) {
    let host = Win32;
    let Some(class) = window_class(&host, Window::from_raw(window)) else {
        return;
    };

    // SAFETY: forwarded to the caller.
    unsafe { write_dstr(name, &class) };
}

/// Same contract as C `ms_is_uwp_window`.
///
/// # Safety
///
/// `window` is a window handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ms_is_uwp_window(window: *mut c_void) -> bool {
    is_uwp_window(&Win32, Window::from_raw(window))
}

/// Same contract as C `ms_get_uwp_actual_window`.
///
/// # Safety
///
/// `parent` is a window handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ms_get_uwp_actual_window(parent: *mut c_void) -> *mut c_void {
    uwp_actual_window(&Win32, Window::from_raw(parent)).map_or(ptr::null_mut(), Window::as_raw)
}
