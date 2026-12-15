//! Safe core of `libobs/util/windows/window-helpers.c.h`: the window list the
//! window and game capture properties show, and the saved-window lookup their
//! sources find their window by.
//!
//! The four exports walk the desktop's top-level windows in Z order. One
//! [`Walk`] carries the state between steps, because C returns a UWP frame's
//! content child in place of the frame itself and the next step has to hand
//! the frame back before it moves on. [`check_window_valid`] is the filter
//! every walk shares; [`fill_window_list`] adds one entry per window that
//! survives it and the caller's callback, and [`find_window`] and
//! [`find_window_top_level`] pick the window whose
//! [`rating`](crate::window_match::rating) is lowest.
//!
//! Every Win32 read, allocation and `obs_property_*`/`obs_data_*` call stays
//! in the caller: the core takes a [`Host`] of the reads and returns the
//! bytes C would copy. The window metadata reads are
//! [`crate::window_helpers_metadata`]'s and the pure decisions of the rating
//! and of the saved `title:class:exe` codec are [`crate::window_match`]'s.
//!
//! The RED commit leaves the bodies as `todo!()`; the GREEN commit replaces
//! them and removes this allow.
#![allow(dead_code, unused_imports)]

use crate::dstr::astrcmpi;
use crate::window_helpers_metadata::{self as metadata, Host as MetadataHost};
use crate::window_match::{self as matcher, NO_MATCH};

/// `INCLUDE_MINIMIZED`: a minimized window, a cloaked one and one with an
/// empty client rect are listed and rated like any other.
pub const INCLUDE_MINIMIZED: i32 = 0;
/// `EXCLUDE_MINIMIZED`: those three are skipped.
pub const EXCLUDE_MINIMIZED: i32 = 1;

/// The Win32 reads the window walk makes, on top of the metadata reads of
/// [`crate::window_helpers_metadata::Host`].
pub trait Host: MetadataHost {
    /// `IsWindowVisible()`.
    fn is_window_visible(&self, window: Self::Handle) -> bool;

    /// `IsIconic()`.
    fn is_iconic(&self, window: Self::Handle) -> bool;

    /// `DwmGetWindowAttribute(DWMWA_CLOAKED)`: false when the call failed.
    fn is_window_cloaked(&self, window: Self::Handle) -> bool;

    /// `GetClientRect()` as `(right, bottom)`, zeroes when it failed.
    fn client_rect(&self, window: Self::Handle) -> (i32, i32);

    /// `GetWindowLongPtr(GWL_STYLE)`.
    fn window_style(&self, window: Self::Handle) -> u32;

    /// `GetWindowLongPtr(GWL_EXSTYLE)`.
    fn window_ex_style(&self, window: Self::Handle) -> u32;

    /// `GetDesktopWindow()`.
    fn desktop_window(&self) -> Self::Handle;

    /// `GetWindow(parent, GW_CHILD)`: the parent's first child.
    fn first_child(&self, parent: Self::Handle) -> Option<Self::Handle>;

    /// `GetNextWindow(window, GW_HWNDNEXT)`: the window after this one.
    fn next_sibling(&self, window: Self::Handle) -> Option<Self::Handle>;

    /// `EnumWindows()`: every top-level window, in the order it visits them.
    fn top_level_windows(&self) -> Vec<Self::Handle>;
}

/// The walk's state between [`first_window`] and [`next_window`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Walk<H> {
    /// The UWP frame whose content child the last step returned, or `None`.
    pub parent: Option<H>,
    /// Whether the walk steps with `FindWindowExW(GetDesktopWindow(), ...)`
    /// rather than `GetNextWindow()`.
    pub use_find_window_ex: bool,
}

impl<H> Default for Walk<H> {
    fn default() -> Self {
        Self {
            parent: None,
            use_find_window_ex: false,
        }
    }
}

/// One entry `ms_fill_window_list()` adds to the property list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The name the list shows, `"[exe]: title"` with C's `(null)` for a
    /// field the window does not have.
    pub desc: Vec<u8>,
    /// The value the list stores: the encoded `title:class:exe` string.
    pub value: Vec<u8>,
}

/// What `ms_check_window_property_setting()` does with the setting's value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Setting {
    /// C returns `false`: the value is empty or already one of the list's.
    Kept,
    /// C inserts the value at the caller's index and disables the item.
    Preserved {
        /// The item name, `"[exe]: title"` decoded from the value.
        desc: Vec<u8>,
        /// The value itself, still encoded.
        value: Vec<u8>,
    },
}

/// `check_window_valid()`: whether the walk may show or rate this window.
///
/// A hidden window is never valid; a minimized or cloaked one, and one whose
/// client rect is empty, only under [`EXCLUDE_MINIMIZED`]. A tool window and
/// a child window are never valid.
pub fn check_window_valid<H: Host>(host: &H, window: H::Handle, mode: i32) -> bool {
    let _ = (host, window, mode);
    todo!("test the window's visibility, styles and client rect")
}

/// `first_window()`: the first window of a walk, and the state the next
/// [`next_window`] continues from.
pub fn first_window<H: Host>(host: &H, mode: i32, walk: &mut Walk<H::Handle>) -> Option<H::Handle> {
    let _ = (host, mode, walk);
    todo!("start the walk from the desktop")
}

/// `next_window()`: the window after this one, skipping the ones
/// [`check_window_valid`] rejects.
///
/// `window` is `None` only at the start of a walk, where C passes the NULL
/// `FindWindowExW()` or `GetWindow()` returned. A UWP frame's content child
/// comes back in the frame's place, and the frame follows it.
pub fn next_window<H: Host>(
    host: &H,
    window: Option<H::Handle>,
    mode: i32,
    walk: &mut Walk<H::Handle>,
) -> Option<H::Handle> {
    let _ = (host, window, mode, walk);
    todo!("step to the next valid top-level window")
}

/// `ms_fill_window_list()`: one [`Entry`] per window the walk reaches, the
/// validity filter and `accept(title, class, exe)` passed.
///
/// `accept` is C's `add_window_cb`: `None` where the window has no title, no
/// class or no readable executable, and `false` to leave the window out.
pub fn fill_window_list<H: Host>(
    host: &H,
    mode: i32,
    accept: &mut dyn FnMut(Option<&[u8]>, Option<&[u8]>, Option<&[u8]>) -> bool,
) -> Vec<Entry> {
    let _ = (host, mode, accept);
    todo!("walk the desktop and collect one entry per window")
}

/// `ms_find_window()`: the window with the lowest
/// [`rating`](crate::window_match::rating), or `None` when none beats
/// [`NO_MATCH`].
///
/// The walk starts before C tests `class` for NULL, and a NULL class matches
/// no window, so the result is `None`.
pub fn find_window<H: Host>(
    host: &H,
    mode: i32,
    priority: i32,
    class: Option<&[u8]>,
    title: Option<&[u8]>,
    exe: Option<&[u8]>,
) -> Option<H::Handle> {
    let _ = (host, mode, priority, class, title, exe);
    todo!("walk the desktop and keep the best rating")
}

/// `ms_find_window_top_level()`: the same choice over `EnumWindows()`, which
/// skips cloaked windows at every mode and stops at the first rating that is
/// not positive.
pub fn find_window_top_level<H: Host>(
    host: &H,
    mode: i32,
    priority: i32,
    class: Option<&[u8]>,
    title: Option<&[u8]>,
    exe: Option<&[u8]>,
) -> Option<H::Handle> {
    let _ = (host, mode, priority, class, title, exe);
    todo!("rate every top-level window and keep the best")
}

/// `ms_check_window_property_setting()`: whether the setting's value is a
/// window the list has to keep.
///
/// `items` are the list's values in order; the caller inserts a preserved
/// value at its own index. An empty value, a NULL one and one already in the
/// list are [`Setting::Kept`]; anything else is [`Setting::Preserved`] with the
/// value and the name C builds from it.
pub fn check_window_property_setting(current: Option<&[u8]>, items: &[Option<&[u8]>]) -> Setting {
    let _ = (current, items);
    todo!("test the setting's value against the list")
}
