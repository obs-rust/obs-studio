//! Windows host for `obs_util::window_helpers`: the Win32 calls the window
//! list and the saved-window lookup make, with `HWND` as the [`Host`] handle.
//!
//! `IsWindowVisible()`, `IsIconic()`, `GetClientRect()`, `GetWindowLongPtr()`,
//! `GetDesktopWindow()`, `GetWindow()` and `EnumWindows()` are declared
//! against user32; `DwmGetWindowAttribute()` against dwmapi, as the C build
//! links them. The class, title, executable and UWP reads are the metadata
//! unit's and come from [`crate::platform::windows::window_helpers_metadata`],
//! which owns the `HWND` newtype.
//!
//! `GetWindowLongPtr()` is a macro in `<windows.h>`: it is `GetWindowLongPtrW`
//! on 64-bit and `GetWindowLongW` on 32-bit, so both are declared here and
//! [`window_long`] picks the one the C build would call.

use core::ffi::c_void;

use crate::platform::windows::window_helpers_metadata::Window;
use crate::window_helpers::Host;
use crate::window_helpers_metadata::Host as MetadataHost;

/// `GW_CHILD`: the parent's first child.
const GW_CHILD: u32 = 5;
/// `GW_HWNDNEXT`: the window after this one in Z order.
const GW_HWNDNEXT: u32 = 2;
/// `GWL_STYLE`.
const GWL_STYLE: i32 = -16;
/// `GWL_EXSTYLE`.
const GWL_EXSTYLE: i32 = -20;
/// `DWMWA_CLOAKED`.
const DWMWA_CLOAKED: u32 = 14;

type Hwnd = *mut c_void;

/// A `RECT`, as `GetClientRect()` fills it.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

/// The `WNDENUMPROC` `EnumWindows()` takes; `None` is rejected by the API.
type EnumWindowsProc = Option<unsafe extern "system" fn(Hwnd, isize) -> i32>;

#[link(name = "user32")]
#[allow(non_snake_case)]
unsafe extern "system" {
    fn IsWindowVisible(window: Hwnd) -> i32;
    fn IsIconic(window: Hwnd) -> i32;
    fn GetClientRect(window: Hwnd, rect: *mut Rect) -> i32;
    fn GetDesktopWindow() -> Hwnd;
    fn GetWindow(window: Hwnd, command: u32) -> Hwnd;
    fn EnumWindows(callback: EnumWindowsProc, lparam: isize) -> i32;
}

#[link(name = "user32")]
#[allow(non_snake_case)]
#[cfg(target_pointer_width = "64")]
unsafe extern "system" {
    fn GetWindowLongPtrW(window: Hwnd, index: i32) -> isize;
}

#[link(name = "user32")]
#[allow(non_snake_case)]
#[cfg(target_pointer_width = "32")]
unsafe extern "system" {
    fn GetWindowLongW(window: Hwnd, index: i32) -> i32;
}

#[link(name = "dwmapi")]
#[allow(non_snake_case)]
unsafe extern "system" {
    fn DwmGetWindowAttribute(window: Hwnd, attribute: u32, value: *mut c_void, size: u32) -> i32;
}

/// `GetWindowLongPtr(window, index)` of the 32- or 64-bit user32.
fn window_long(window: Hwnd, index: i32) -> isize {
    #[cfg(target_pointer_width = "64")]
    // SAFETY: a plain read of a window that may be invalid, which returns 0.
    unsafe {
        GetWindowLongPtrW(window, index)
    }

    #[cfg(target_pointer_width = "32")]
    // SAFETY: a plain read of a window that may be invalid, which returns 0.
    isize::from(unsafe { GetWindowLongW(window, index) })
}

/// `EnumWindows()`'s callback: appends the window to the list behind `lparam`.
///
/// # Safety
///
/// `lparam` is the `Vec<Window>` pointer [`Win32::top_level_windows`] passes,
/// alive for the whole enumeration.
unsafe extern "system" fn collect_window(window: Hwnd, lparam: isize) -> i32 {
    // SAFETY: the caller passes a live `Vec<Window>` pointer.
    let windows = unsafe { &mut *(lparam as *mut Vec<Window>) };
    // A list that cannot grow stops the enumeration rather than unwinding
    // across the C callback boundary.
    if windows.try_reserve(1).is_err() {
        return 0;
    }

    windows.push(Window::from_raw(window));
    1
}

/// The Win32 host: every method is the read `window-helpers.c` makes, with no
/// state.
#[derive(Debug, Default, Clone, Copy)]
pub struct Win32;

impl MetadataHost for Win32 {
    type Handle = Window;

    fn class_name(&self, window: Self::Handle) -> Option<Vec<u8>> {
        crate::platform::windows::window_helpers_metadata::Win32.class_name(window)
    }

    fn text_length(&self, window: Self::Handle) -> usize {
        crate::platform::windows::window_helpers_metadata::Win32.text_length(window)
    }

    fn window_text(&self, window: Self::Handle, len: usize) -> Option<Vec<u8>> {
        crate::platform::windows::window_helpers_metadata::Win32.window_text(window, len)
    }

    fn thread_process_id(&self, window: Self::Handle) -> u32 {
        crate::platform::windows::window_helpers_metadata::Win32.thread_process_id(window)
    }

    fn current_process_id(&self) -> u32 {
        crate::platform::windows::window_helpers_metadata::Win32.current_process_id()
    }

    fn process_image_name(&self, process_id: u32) -> Option<Vec<u8>> {
        crate::platform::windows::window_helpers_metadata::Win32.process_image_name(process_id)
    }

    fn find_window_ex(
        &self,
        parent: Self::Handle,
        after: Option<Self::Handle>,
    ) -> Option<Self::Handle> {
        crate::platform::windows::window_helpers_metadata::Win32.find_window_ex(parent, after)
    }
}

impl Host for Win32 {
    fn is_window_visible(&self, window: Self::Handle) -> bool {
        // SAFETY: a plain read; an invalid window answers false.
        unsafe { IsWindowVisible(window.as_raw()) != 0 }
    }

    fn is_iconic(&self, window: Self::Handle) -> bool {
        // SAFETY: a plain read; an invalid window answers false.
        unsafe { IsIconic(window.as_raw()) != 0 }
    }

    fn is_window_cloaked(&self, window: Self::Handle) -> bool {
        let mut cloaked = 0u32;
        // SAFETY: `cloaked` is a writable `DWORD`, as passed.
        let hr = unsafe {
            DwmGetWindowAttribute(
                window.as_raw(),
                DWMWA_CLOAKED,
                (&raw mut cloaked).cast::<c_void>(),
                u32::try_from(core::mem::size_of::<u32>()).unwrap_or(0),
            )
        };
        // SUCCEEDED(hr) && cloaked
        hr >= 0 && cloaked != 0
    }

    fn client_rect(&self, window: Self::Handle) -> (i32, i32) {
        let mut rect = Rect::default();
        // SAFETY: `rect` is writable; a failed call leaves it zeroed, as C's
        // uninitialized `RECT` is left when the call fails and the value is
        // never read back (C only tests the zeroes of a successful call).
        let ok = unsafe { GetClientRect(window.as_raw(), &mut rect) };
        if ok == 0 {
            return (0, 0);
        }

        (rect.right, rect.bottom)
    }

    fn window_style(&self, window: Self::Handle) -> u32 {
        // SAFETY: a plain read; an invalid window returns 0.
        let style = window_long(window.as_raw(), GWL_STYLE);
        u32::try_from(style & 0xFFFF_FFFF).unwrap_or(0)
    }

    fn window_ex_style(&self, window: Self::Handle) -> u32 {
        // SAFETY: a plain read; an invalid window returns 0.
        let style = window_long(window.as_raw(), GWL_EXSTYLE);
        u32::try_from(style & 0xFFFF_FFFF).unwrap_or(0)
    }

    fn desktop_window(&self) -> Self::Handle {
        // SAFETY: a plain read; the desktop window is never destroyed.
        Window::from_raw(unsafe { GetDesktopWindow() })
    }

    fn first_child(&self, parent: Self::Handle) -> Option<Self::Handle> {
        // SAFETY: a plain read; a parent without children answers NULL.
        let child = unsafe { GetWindow(parent.as_raw(), GW_CHILD) };
        (!child.is_null()).then(|| Window::from_raw(child))
    }

    fn next_sibling(&self, window: Self::Handle) -> Option<Self::Handle> {
        // SAFETY: a plain read; the last window answers NULL.
        let next = unsafe { GetWindow(window.as_raw(), GW_HWNDNEXT) };
        (!next.is_null()).then(|| Window::from_raw(next))
    }

    fn top_level_windows(&self) -> Vec<Self::Handle> {
        let mut windows = Vec::new();
        let lparam = (&raw mut windows).cast::<c_void>() as isize;
        // SAFETY: `lparam` points at `windows`, which outlives the call, and
        // the callback only appends to it.
        unsafe { EnumWindows(Some(collect_window), lparam) };
        windows
    }
}
