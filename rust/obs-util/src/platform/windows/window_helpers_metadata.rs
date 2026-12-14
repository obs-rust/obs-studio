//! Windows host for `obs_util::window_helpers_metadata`: the Win32 calls the
//! metadata exports make, with `HWND` as the [`Host`] handle.
//!
//! `GetClassNameW()`, `GetWindowTextW()`, `GetWindowThreadProcessId()` and
//! `FindWindowExW()` are declared against user32; `GetCurrentProcessId()` and
//! `CloseHandle()` against kernel32; `GetProcessImageFileNameW()` against
//! psapi, as the C build links it. `OpenProcess()` stays behind the hybrid C
//! adapter `ms_window_helpers_metadata_open_process`, which keeps the
//! obfuscated lookup in C and lets the C reference keep its own copy.
//!
//! Wide strings become UTF-8 with [`utf8::wchar_to_utf8`], the same conversion
//! `dstr_from_wcs()` uses, so lone surrogates become U+FFFD and an empty
//! result is an unallocated dstr in the caller.

use core::ffi::c_void;
use core::ptr;

use crate::platform::windows::utf8;
use crate::window_helpers_metadata::Host;

const MAX_PATH: usize = 260;
const CLASS_NAME_MAX: usize = 256;

type Hwnd = *mut c_void;
type ProcessHandle = *mut c_void;

/// An `HWND`, opaque to the safe core.
///
/// The core only copies and compares it; every method below unwraps it for
/// the Win32 call, so a raw pointer never appears in a public safe signature.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Window(*mut c_void);

impl Window {
    pub(crate) fn from_raw(hwnd: *mut c_void) -> Self {
        Self(hwnd)
    }

    pub(crate) fn as_raw(self) -> *mut c_void {
        self.0
    }
}

#[link(name = "user32")]
#[allow(non_snake_case)]
unsafe extern "system" {
    fn GetClassNameW(window: Hwnd, class_name: *mut u16, max_count: i32) -> i32;
    fn GetWindowTextLengthW(window: Hwnd) -> i32;
    fn GetWindowTextW(window: Hwnd, text: *mut u16, max_count: i32) -> i32;
    fn GetWindowThreadProcessId(window: Hwnd, process_id: *mut u32) -> u32;
    fn FindWindowExW(
        parent: Hwnd,
        after: Hwnd,
        class_name: *const u16,
        window_name: *const u16,
    ) -> Hwnd;
}

#[link(name = "kernel32")]
#[allow(non_snake_case)]
unsafe extern "system" {
    fn GetCurrentProcessId() -> u32;
    fn CloseHandle(object: ProcessHandle) -> i32;
    // <psapi.h> maps GetProcessImageFileNameW to the kernel32 export
    // K32GetProcessImageFileNameW (PSAPI_VERSION 2), so the C build never
    // links psapi.lib. A staticlib's #[link] does not reach obs.dll's CMake
    // link line, so name the kernel32 symbol here.
    #[link_name = "K32GetProcessImageFileNameW"]
    fn GetProcessImageFileNameW(process: ProcessHandle, image_name: *mut u16, size: u32) -> u32;
}

unsafe extern "C" {
    /// The hybrid C adapter around the obfuscated `OpenProcess` lookup.
    fn ms_window_helpers_metadata_open_process(process_id: u32) -> ProcessHandle;
}

/// The Win32 host: every method is the read `window-helpers-metadata.c`
/// makes, with no state.
#[derive(Debug, Default, Clone, Copy)]
pub struct Win32;

/// The UTF-8 of a wide string without its NUL, as `dstr_from_wcs()` converts
/// it. An empty or unconvertible string is empty, which the caller stores as
/// an unallocated dstr.
fn from_wide(wide: &[u16]) -> Vec<u8> {
    // `dstr_from_wcs()` converts with `wcslen()`: nothing past the first NUL
    // is part of the string, whatever count the Win32 call returned.
    let wide = match wide.iter().position(|&unit| unit == 0) {
        Some(end) => wide.get(..end).unwrap_or_default(),
        None => wide,
    };
    let len = utf8::wchar_to_utf8(wide, None);
    if len == 0 {
        return Vec::new();
    }

    let mut out = vec![0u8; len.saturating_add(1)];
    let written = utf8::wchar_to_utf8(wide, Some(&mut out[..len.saturating_add(1)]));
    out.truncate(written);
    out
}

impl Host for Win32 {
    type Handle = Window;

    fn class_name(&self, window: Self::Handle) -> Option<Vec<u8>> {
        let mut class_name = [0u16; CLASS_NAME_MAX];
        // SAFETY: `class_name` holds `CLASS_NAME_MAX` units, as passed.
        let len = unsafe {
            GetClassNameW(
                window.as_raw(),
                class_name.as_mut_ptr(),
                i32::try_from(CLASS_NAME_MAX).ok()?,
            )
        };
        let len = usize::try_from(len).ok()?;
        if len == 0 {
            return None;
        }

        Some(from_wide(class_name.get(..len.min(CLASS_NAME_MAX))?))
    }

    fn text_length(&self, window: Self::Handle) -> usize {
        // SAFETY: a plain read; an invalid window returns 0.
        usize::try_from(unsafe { GetWindowTextLengthW(window.as_raw()) }).unwrap_or(0)
    }

    fn window_text(&self, window: Self::Handle, len: usize) -> Option<Vec<u8>> {
        let max_count = i32::try_from(len.checked_add(1)?).ok()?;
        // C `malloc`s the same count and returns when it fails, leaving the
        // caller's dstr alone; `vec!` would abort the process instead.
        let mut text = Vec::new();
        text.try_reserve_exact(len.checked_add(1)?).ok()?;
        text.resize(len.checked_add(1)?, 0);
        // SAFETY: `text` holds `max_count` units, as passed.
        let copied = unsafe { GetWindowTextW(window.as_raw(), text.as_mut_ptr(), max_count) };
        let copied = usize::try_from(copied).ok()?;
        if copied == 0 {
            return None;
        }

        Some(from_wide(text.get(..copied.min(text.len()))?))
    }

    fn thread_process_id(&self, window: Self::Handle) -> u32 {
        let mut process_id = 0u32;
        // SAFETY: `process_id` is writable; the return value is ignored as C
        // ignores it.
        unsafe { GetWindowThreadProcessId(window.as_raw(), &mut process_id) };
        process_id
    }

    fn current_process_id(&self) -> u32 {
        // SAFETY: a plain read.
        unsafe { GetCurrentProcessId() }
    }

    fn process_image_name(&self, process_id: u32) -> Option<Vec<u8>> {
        // SAFETY: the adapter returns a handle or NULL.
        let process = unsafe { ms_window_helpers_metadata_open_process(process_id) };

        let mut image_name = [0u16; MAX_PATH];
        let size = u32::try_from(MAX_PATH).ok()?;
        // SAFETY: `image_name` holds `MAX_PATH` units, as passed. A NULL
        // handle skips the read, as C's `goto fail` does.
        let len = if process.is_null() {
            0
        } else {
            unsafe { GetProcessImageFileNameW(process, image_name.as_mut_ptr(), size) }
        };
        // SAFETY: C closes the handle even when `OpenProcess()` returned NULL.
        unsafe { CloseHandle(process) };

        let len = usize::try_from(len).ok()?;
        if len == 0 {
            return None;
        }

        Some(from_wide(image_name.get(..len.min(MAX_PATH))?))
    }

    fn find_window_ex(
        &self,
        parent: Self::Handle,
        after: Option<Self::Handle>,
    ) -> Option<Self::Handle> {
        // SAFETY: both class and title filters are NULL, as C passes them.
        let found = unsafe {
            FindWindowExW(
                parent.as_raw(),
                after.map_or(ptr::null_mut(), Window::as_raw),
                ptr::null(),
                ptr::null(),
            )
        };
        (!found.is_null()).then_some(Window::from_raw(found))
    }
}

#[cfg(test)]
mod tests {
    use super::from_wide;

    #[test]
    fn from_wide_keeps_everything_without_a_nul() {
        assert_eq!(
            from_wide(&[u16::from(b'O'), u16::from(b'B'), u16::from(b'S')]),
            b"OBS".to_vec()
        );
    }

    #[test]
    fn from_wide_stops_at_the_first_nul() {
        assert_eq!(
            from_wide(&[u16::from(b'A'), 0, u16::from(b'B'), u16::from(b'C'),]),
            b"A".to_vec()
        );
    }

    #[test]
    fn from_wide_of_an_empty_or_nul_only_string_is_empty() {
        assert!(from_wide(&[]).is_empty());
        assert!(from_wide(&[0]).is_empty());
    }
}
