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

use crate::dstr::astrcmpi;
use crate::window_helpers_metadata::{self as metadata, Host as MetadataHost, SavedFields};
use crate::window_match::{self as matcher, NO_MATCH};

/// `INCLUDE_MINIMIZED`: a minimized window, a cloaked one and one with an
/// empty client rect are listed and rated like any other.
pub const INCLUDE_MINIMIZED: i32 = 0;
/// `EXCLUDE_MINIMIZED`: those three are skipped.
pub const EXCLUDE_MINIMIZED: i32 = 1;

/// `WS_EX_TOOLWINDOW`: a tool window is never valid.
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
/// `WS_CHILD`: a child window is never valid.
const WS_CHILD: u32 = 0x4000_0000;

/// What C prints for a NULL `%s`.
const NULL_FIELD: &[u8] = b"(null)";

/// The Win32 reads the window walk makes, on top of the metadata reads of
/// [`crate::window_helpers_metadata::Host`].
pub trait Host: MetadataHost
where
    Self::Handle: Copy,
{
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

/// `add_window_cb`: whether the list may show one window, given its title,
/// class and executable, each `None` where the window has none.
pub type Accept<'a> = dyn FnMut(Option<&[u8]>, Option<&[u8]>, Option<&[u8]>) -> bool + 'a;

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

/// The saved window a walk rates every window it reaches against.
struct Saved<'a> {
    priority: i32,
    class: &'a [u8],
    title: Option<&'a [u8]>,
    exe: Option<&'a [u8]>,
    uwp_window: bool,
    generic_class: bool,
}

impl<'a> Saved<'a> {
    /// The saved window of a lookup, or `None` for a NULL class, which C tests
    /// for after it has started the walk and which matches no window.
    fn new(
        priority: i32,
        class: Option<&'a [u8]>,
        title: Option<&'a [u8]>,
        exe: Option<&'a [u8]>,
    ) -> Option<Self> {
        let class = class?;
        Some(Self {
            priority,
            class,
            title,
            exe,
            uwp_window: matcher::is_uwp_class(class),
            generic_class: matcher::is_generic_class(Some(class)),
        })
    }
}

/// `check_window_valid()`: whether the walk may show or rate this window.
///
/// A hidden window is never valid; a minimized or cloaked one, and one whose
/// client rect is empty, only under [`EXCLUDE_MINIMIZED`]. A tool window and
/// a child window are never valid.
pub fn check_window_valid<H: Host>(host: &H, window: H::Handle, mode: i32) -> bool {
    if !host.is_window_visible(window)
        || (mode == EXCLUDE_MINIMIZED && (host.is_iconic(window) || host.is_window_cloaked(window)))
    {
        return false;
    }

    let (right, bottom) = host.client_rect(window);
    let styles = host.window_style(window);
    let ex_styles = host.window_ex_style(window);

    if ex_styles & WS_EX_TOOLWINDOW != 0 {
        return false;
    }
    if styles & WS_CHILD != 0 {
        return false;
    }
    if mode == EXCLUDE_MINIMIZED && (bottom == 0 || right == 0) {
        return false;
    }

    true
}

/// `first_window()`: the first window of a walk, and the state the next
/// [`next_window`] continues from.
pub fn first_window<H: Host>(host: &H, mode: i32, walk: &mut Walk<H::Handle>) -> Option<H::Handle> {
    let desktop = host.desktop_window();
    let found = host.find_window_ex(desktop, None);
    let mut window = match found {
        Some(window) => {
            walk.use_find_window_ex = true;
            Some(window)
        }
        None => {
            walk.use_find_window_ex = false;
            host.first_child(desktop)
        }
    };
    walk.parent = None;

    if !window.is_some_and(|window| check_window_valid(host, window, mode)) {
        window = next_window(host, window, mode, walk);

        // `FindWindowExW()` found nothing to advance from: C starts the walk
        // again from the desktop's first child and steps with `GetWindow()`.
        if window.is_none() && walk.use_find_window_ex {
            walk.use_find_window_ex = false;
            window = host.first_child(desktop);
            if !window.is_some_and(|window| check_window_valid(host, window, mode)) {
                window = next_window(host, window, mode, walk);
            }
        }
    }

    show_uwp_content(host, window, walk)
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
    // A frame handed back last step is where this step continues from, past
    // the content child the walk already returned.
    let mut window = match walk.parent.take() {
        Some(parent) => Some(parent),
        None => window,
    };

    loop {
        window = if walk.use_find_window_ex {
            host.find_window_ex(host.desktop_window(), window)
        } else {
            window.and_then(|window| host.next_sibling(window))
        };

        match window {
            Some(window) if !check_window_valid(host, window, mode) => {}
            _ => break,
        }
    }

    show_uwp_content(host, window, walk)
}

/// The UWP substitution `first_window()` and `next_window()` end with: a
/// frame's content child, with the frame remembered for the next step.
fn show_uwp_content<H: Host>(
    host: &H,
    window: Option<H::Handle>,
    walk: &mut Walk<H::Handle>,
) -> Option<H::Handle> {
    let frame = window?;
    if !metadata::is_uwp_window(host, frame) {
        return Some(frame);
    }

    match metadata::uwp_actual_window(host, frame) {
        Some(child) => {
            walk.parent = Some(frame);
            Some(child)
        }
        None => Some(frame),
    }
}

/// `ms_fill_window_list()`: one [`Entry`] per window the walk reaches, the
/// validity filter and `accept(title, class, exe)` passed.
///
/// `accept` is C's `add_window_cb`: `None` where the window has no title, no
/// class or no readable executable, and `false` to leave the window out.
pub fn fill_window_list<H: Host>(host: &H, mode: i32, accept: &mut Accept<'_>) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut walk = Walk::default();
    let mut window = first_window(host, mode, &mut walk);

    while let Some(current) = window {
        if let Some(entry) = list_entry(host, current, accept) {
            entries.push(entry);
        }

        window = next_window(host, Some(current), mode, &mut walk);
    }

    entries
}

/// `add_window()`: the entry C adds for one window, or `None` where it
/// returns without one.
fn list_entry<H: Host>(host: &H, window: H::Handle, accept: &mut Accept<'_>) -> Option<Entry> {
    // C leaves a window it cannot name out of the list, so a hidden executable
    // is the one field the list cannot do without.
    let exe = metadata::window_exe(host, window)?;
    // An image path that ends in a separator leaves the C's `dstr` NULL, which
    // the list prints as `(null)` and encodes as empty; keep that apart from an
    // executable literally named nothing.
    let exe = (!exe.is_empty()).then_some(exe);
    if matcher::is_internal_exe(exe.as_deref()) {
        return None;
    }

    let title = metadata::window_title(host, window);
    if matcher::is_untitled_explorer(exe.as_deref(), title.is_none()) {
        return None;
    }

    let class = metadata::window_class(host, window);
    if !accept(title.as_deref(), class.as_deref(), exe.as_deref()) {
        return None;
    }

    let mut value = matcher::encode(title.as_deref().unwrap_or_default());
    for field in [class.as_deref(), exe.as_deref()] {
        value.push(b':');
        value.extend(matcher::encode(field.unwrap_or_default()));
    }

    Some(Entry {
        desc: desc(exe.as_deref(), title.as_deref()),
        value,
    })
}

/// `dstr_printf(&desc, "[%s]: %s", exe, title)` with C's `(null)` for a NULL
/// field.
fn desc(exe: Option<&[u8]>, title: Option<&[u8]>) -> Vec<u8> {
    let mut desc = Vec::new();
    desc.push(b'[');
    desc.extend(exe.unwrap_or(NULL_FIELD));
    desc.extend(b"]: ");
    desc.extend(title.unwrap_or(NULL_FIELD));
    desc
}

/// `window_rating()`: how well one window matches the saved one, or
/// [`NO_MATCH`] when its executable cannot be read.
fn window_rating<H: Host>(host: &H, window: H::Handle, saved: &Saved<'_>) -> i32 {
    let Some(cur_exe) = metadata::window_exe(host, window) else {
        return NO_MATCH;
    };

    let cur_title = metadata::window_title(host, window);
    let cur_class = metadata::window_class(host, window);

    let class_matches = astrcmpi(cur_class.as_deref(), Some(saved.class)) == 0;
    let exe_matches = astrcmpi(Some(&cur_exe), saved.exe) == 0;
    let title_cmp = astrcmpi(cur_title.as_deref(), saved.title);

    matcher::rating(
        saved.priority,
        saved.uwp_window,
        saved.generic_class,
        class_matches,
        exe_matches,
        title_cmp,
    )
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
    let mut walk = Walk::default();
    let mut window = first_window(host, mode, &mut walk);

    let saved = Saved::new(priority, class, title, exe)?;

    let mut best_window = None;
    let mut best_rating = NO_MATCH;

    while let Some(current) = window {
        let rating = window_rating(host, current, &saved);
        if rating < best_rating {
            best_rating = rating;
            best_window = Some(current);
            if rating == 0 {
                break;
            }
        }

        window = next_window(host, Some(current), mode, &mut walk);
    }

    best_window
}

/// `ms_find_window_top_level()`: the same choice over `EnumWindows()`, which
/// skips cloaked windows at every mode, and stops the scan at the first rating
/// that is not positive.
pub fn find_window_top_level<H: Host>(
    host: &H,
    mode: i32,
    priority: i32,
    class: Option<&[u8]>,
    title: Option<&[u8]>,
    exe: Option<&[u8]>,
) -> Option<H::Handle> {
    let saved = Saved::new(priority, class, title, exe)?;

    let mut best_window = None;
    let mut best_rating = NO_MATCH;

    for window in host.top_level_windows() {
        if !check_window_valid(host, window, mode) || host.is_window_cloaked(window) {
            continue;
        }

        let rating = window_rating(host, window, &saved);
        if rating < best_rating {
            best_rating = rating;
            best_window = Some(window);
        }

        // C's callback returns `rating > 0`: a window that matched as well as
        // it can stops the enumeration.
        if rating <= 0 {
            break;
        }
    }

    best_window
}

/// `ms_check_window_property_setting()`: whether the setting's value is a
/// window the list has to keep.
///
/// `items` are the list's values in order, up to the first NULL one; the
/// caller inserts a preserved value at its own index. An empty value, a NULL
/// one and one already in the list are [`Setting::Kept`]; anything else is
/// [`Setting::Preserved`] with the value and the name C builds from it.
pub fn check_window_property_setting(current: Option<&[u8]>, items: &[Option<&[u8]>]) -> Setting {
    let Some(current) = current else {
        return Setting::Kept;
    };

    let found = items
        .iter()
        .take_while(|item| item.is_some())
        .flatten()
        .any(|item| *item == current);

    if current.is_empty() || found {
        return Setting::Kept;
    }

    Setting::Preserved {
        desc: saved_desc(metadata::build_window_strings(Some(current))),
        value: current.to_vec(),
    }
}

/// `insert_preserved_val()`'s `"[%s]: %s"` of a decoded saved window.
fn saved_desc(fields: SavedFields) -> Vec<u8> {
    desc(fields.exe.as_deref(), fields.title.as_deref())
}
