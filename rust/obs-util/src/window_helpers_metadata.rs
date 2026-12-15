//! Safe core of `libobs/util/windows/window-helpers-metadata.c.h`: the
//! window helpers' metadata functions, split from `window-helpers.c`.
//!
//! The six exports build the saved window string, read a window's executable,
//! title and class, and recognize a UWP frame and its content child. Every
//! Win32 call, allocation and `dstr` write stays in the caller: the safe core
//! takes a [`Host`] of the reads and returns the bytes C would copy, so it can
//! be tested without a window. [`build_window_strings`] is pure and reuses
//! [`crate::window_match`] for the split and the escapes.
//!
//! The C returns a title or class only when the Win32 read succeeded, and
//! writes "unknown" as the executable when the process or its image name
//! cannot be read. [`window_exe`] returns `None` for the C's `false` (the
//! window belongs to this process) and `Some` for every other case.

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

use core::ops::Range;

use crate::window_match::{decode, split};

/// `ApplicationFrameWindow`, one of the two classes `ms_is_uwp_window()`
/// compares with.
const UWP_FRAME_CLASS: &[u8] = b"ApplicationFrameWindow";
/// `WinUIDesktopWin32WindowClass`, the other class `ms_is_uwp_window()`
/// compares with.
const UWP_WINUI_CLASS: &[u8] = b"WinUIDesktopWin32WindowClass";

/// The Win32 reads the metadata functions need.
///
/// `Handle` is the host's window handle. The core never dereferences it: the
/// host maps it to the bytes and ids below, and `find_window_ex` returns the
/// same kind of handle.
pub trait Host {
    /// The host's window handle, `HWND` on Windows.
    type Handle: Copy + Eq;

    /// `GetClassNameW()` as UTF-8, or `None` when it returned 0.
    fn class_name(&self, window: Self::Handle) -> Option<Vec<u8>>;

    /// `GetWindowTextLengthW()`.
    fn text_length(&self, window: Self::Handle) -> usize;

    /// `GetWindowTextW()` with room for `len + 1` UTF-16 units, as UTF-8, or
    /// `None` when it returned 0.
    fn window_text(&self, window: Self::Handle, len: usize) -> Option<Vec<u8>>;

    /// `GetWindowThreadProcessId()`.
    fn thread_process_id(&self, window: Self::Handle) -> u32;

    /// `GetCurrentProcessId()`.
    fn current_process_id(&self) -> u32;

    /// Opens the process, reads `GetProcessImageFileNameW()` and closes it,
    /// as UTF-8, or `None` when either call failed.
    fn process_image_name(&self, process_id: u32) -> Option<Vec<u8>>;

    /// `FindWindowExW(parent, after, NULL, NULL)`.
    fn find_window_ex(
        &self,
        parent: Self::Handle,
        after: Option<Self::Handle>,
    ) -> Option<Self::Handle>;
}

/// The three fields `ms_build_window_strings()` returns, each `None` where C
/// leaves its output NULL.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SavedFields {
    /// The class, the second field of the saved string.
    pub class: Option<Vec<u8>>,
    /// The title, the first field.
    pub title: Option<Vec<u8>>,
    /// The executable, the third field.
    pub exe: Option<Vec<u8>>,
}

/// `ms_build_window_strings()`: splits `saved` at its first two `:` and
/// decodes each field. `None` or a string with fewer than three fields leaves
/// every output `None`; an empty field is `None` too.
pub fn build_window_strings(saved: Option<&[u8]>) -> SavedFields {
    let Some(saved) = saved else {
        return SavedFields::default();
    };
    let Some([title, class, exe]) = split(saved) else {
        return SavedFields::default();
    };

    SavedFields {
        class: decode_field(saved, class),
        title: decode_field(saved, title),
        exe: decode_field(saved, exe),
    }
}

/// `ms_get_window_exe()`: `None` when the window belongs to this process (C
/// returns `false` without touching the name); otherwise the executable
/// basename, or `b"unknown"` when the process or its image name cannot be
/// read.
pub fn window_exe<H: Host>(host: &H, window: H::Handle) -> Option<Vec<u8>> {
    let process_id = host.thread_process_id(window);
    if process_id == host.current_process_id() {
        return None;
    }

    let Some(path) = host.process_image_name(process_id) else {
        return Some(b"unknown".to_vec());
    };

    match path.iter().rposition(|&c| c == b'\\') {
        Some(slash) => Some(
            path.get(slash.saturating_add(1)..)
                .unwrap_or_default()
                .to_vec(),
        ),
        None => Some(b"unknown".to_vec()),
    }
}

/// `ms_get_window_title()`: the title, or `None` when the window has no title
/// or `GetWindowTextW()` failed.
pub fn window_title<H: Host>(host: &H, window: H::Handle) -> Option<Vec<u8>> {
    let len = host.text_length(window);
    if len == 0 {
        return None;
    }

    host.window_text(window, len)
}

/// `ms_get_window_class()`: the class, or `None` when `GetClassNameW()`
/// failed.
pub fn window_class<H: Host>(host: &H, window: H::Handle) -> Option<Vec<u8>> {
    host.class_name(window)
}

/// `ms_is_uwp_window()`: whether the class is `ApplicationFrameWindow` or
/// `WinUIDesktopWin32WindowClass`.
pub fn is_uwp_window<H: Host>(host: &H, window: H::Handle) -> bool {
    let Some(window_class) = host.class_name(window) else {
        return false;
    };

    window_class == UWP_FRAME_CLASS || window_class == UWP_WINUI_CLASS
}

/// `ms_get_uwp_actual_window()`: the first child whose process differs from
/// the parent's, or `None` when every child has the parent's process.
pub fn uwp_actual_window<H: Host>(host: &H, parent: H::Handle) -> Option<H::Handle> {
    let parent_id = host.thread_process_id(parent);
    let mut child = host.find_window_ex(parent, None);

    while let Some(window) = child {
        if host.thread_process_id(window) != parent_id {
            return Some(window);
        }
        child = host.find_window_ex(parent, Some(window));
    }

    None
}

/// One decoded field: C copies the `len` bytes into a `dstr` and decodes them
/// in place. An empty range is C's NULL array.
fn decode_field(saved: &[u8], range: Range<usize>) -> Option<Vec<u8>> {
    let mut bytes = saved.get(range)?.to_vec();
    let len = decode(&mut bytes);
    bytes.truncate(len);

    (!bytes.is_empty()).then_some(bytes)
}
