//! Tier 1: `obs_util::window_helpers`, the window list the window and game
//! capture properties show and the saved-window lookup of
//! `libobs/util/windows/window-helpers.c`.
//!
//! The `characterize_*` cases port `test/cmocka/test_window_helpers_list.c`
//! 1:1: the own-process window the list hides, the rejecting callback, the
//! NULL-class lookup and the `ms_check_window_property_setting()` paths, with
//! a fake [`WindowHost`] standing in for the real windows and Win32 calls.
//!
//! The `walk_*` and `edge_*` cases cover the branches Tier 2 cannot reach
//! because every window it can create belongs to the test binary: the Z-order
//! walk, the `FindWindowExW()` fallback, a UWP frame and its content child, a
//! window of another process with its title, class and executable, and the
//! escapes of the saved string.

use std::collections::HashMap;

use obs_util::window_helpers::{
    EXCLUDE_MINIMIZED, Entry, Host as WindowHost, INCLUDE_MINIMIZED, Setting, Walk,
    check_window_property_setting, check_window_valid, fill_window_list, find_window,
    find_window_top_level, first_window, next_window,
};
use obs_util::window_helpers_metadata::Host as MetadataHost;
use obs_util::window_match::{INTERNAL_EXES_EXACT, PRIORITY_CLASS};

const CURRENT_PROCESS: u32 = 100;
const FOREIGN_PROCESS: u32 = 200;

/// The handle of the desktop window; every other handle is an index into
/// `FakeHost::windows`.
const DESKTOP: Handle = 0;

type Handle = usize;

const WS_CHILD: u32 = 0x4000_0000;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;

/// One window as the Win32 reads answer for it.
#[derive(Clone)]
struct FakeWindow {
    class: Option<Vec<u8>>,
    title: Option<Vec<u8>>,
    process_id: u32,
    visible: bool,
    iconic: bool,
    cloaked: bool,
    client: (i32, i32),
    style: u32,
    ex_style: u32,
}

impl Default for FakeWindow {
    fn default() -> Self {
        Self {
            class: Some(b"MyClass".to_vec()),
            title: Some(b"MyTitle".to_vec()),
            process_id: FOREIGN_PROCESS,
            visible: true,
            iconic: false,
            cloaked: false,
            client: (100, 100),
            style: 0,
            ex_style: 0,
        }
    }
}

/// A fake desktop: the top-level windows in Z order, each window's children,
/// and the image name of every process.
struct FakeHost {
    windows: Vec<FakeWindow>,
    /// `children[parent]` is `parent`'s child list, as `FindWindowExW()` finds
    /// it; `children[DESKTOP]` is the top-level list.
    children: Vec<Vec<Handle>>,
    /// Process id to image name, as `GetProcessImageFileNameW()` reads it.
    images: HashMap<u32, Vec<u8>>,
    /// When set, `FindWindowExW(GetDesktopWindow(), ...)` finds no top-level
    /// window, the desktop variant of the Win32 call C falls back from.
    no_find_window_ex: bool,
    /// When set, `FindWindowExW()` stops after this many top-level windows
    /// while `GetWindow()` still walks them all.
    find_window_ex_limit: Option<usize>,
}

impl FakeHost {
    fn new() -> Self {
        let mut images = HashMap::new();
        images.insert(FOREIGN_PROCESS, b"C:\\app.exe".to_vec());

        Self {
            windows: vec![FakeWindow::default()],
            children: vec![Vec::new()],
            images,
            no_find_window_ex: false,
            find_window_ex_limit: None,
        }
    }

    /// A desktop with one valid top-level window of another process.
    fn with_window() -> Self {
        let mut host = Self::new();
        host.top_level(FakeWindow::default());
        host
    }

    /// Adds `window` to the desktop's top-level list, in Z order.
    fn top_level(&mut self, window: FakeWindow) -> Handle {
        self.add(DESKTOP, window)
    }

    /// Adds `window` to `parent`'s child list.
    fn child(&mut self, parent: Handle, window: FakeWindow) -> Handle {
        self.add(parent, window)
    }

    fn add(&mut self, parent: Handle, window: FakeWindow) -> Handle {
        let handle = self.windows.len();
        self.windows.push(window);
        self.children.push(Vec::new());
        self.children[parent].push(handle);
        handle
    }

    /// Replaces a window's reads, keeping its place in the walk.
    fn set(&mut self, handle: Handle, window: FakeWindow) {
        self.windows[handle] = window;
    }

    fn window(&self, handle: Handle) -> &FakeWindow {
        &self.windows[handle]
    }
}

impl MetadataHost for FakeHost {
    type Handle = Handle;

    fn class_name(&self, window: Handle) -> Option<Vec<u8>> {
        self.window(window).class.clone()
    }

    fn text_length(&self, window: Handle) -> usize {
        self.window(window)
            .title
            .as_ref()
            .map_or(0, |title| title.len())
    }

    fn window_text(&self, window: Handle, _len: usize) -> Option<Vec<u8>> {
        self.window(window).title.clone()
    }

    fn thread_process_id(&self, window: Handle) -> u32 {
        self.window(window).process_id
    }

    fn current_process_id(&self) -> u32 {
        CURRENT_PROCESS
    }

    fn process_image_name(&self, process_id: u32) -> Option<Vec<u8>> {
        self.images.get(&process_id).cloned()
    }

    fn find_window_ex(&self, parent: Handle, after: Option<Handle>) -> Option<Handle> {
        if parent == DESKTOP && self.no_find_window_ex {
            return None;
        }

        let children = &self.children[parent];
        let start = match after {
            Some(after) => children.iter().position(|&child| child == after)? + 1,
            None => 0,
        };
        if self
            .find_window_ex_limit
            .is_some_and(|limit| parent == DESKTOP && start >= limit)
        {
            return None;
        }

        children.get(start).copied()
    }
}

impl WindowHost for FakeHost {
    fn is_window_visible(&self, window: Handle) -> bool {
        self.window(window).visible
    }

    fn is_iconic(&self, window: Handle) -> bool {
        self.window(window).iconic
    }

    fn is_window_cloaked(&self, window: Handle) -> bool {
        self.window(window).cloaked
    }

    fn client_rect(&self, window: Handle) -> (i32, i32) {
        self.window(window).client
    }

    fn window_style(&self, window: Handle) -> u32 {
        self.window(window).style
    }

    fn window_ex_style(&self, window: Handle) -> u32 {
        self.window(window).ex_style
    }

    fn desktop_window(&self) -> Handle {
        DESKTOP
    }

    fn first_child(&self, parent: Handle) -> Option<Handle> {
        self.children[parent].first().copied()
    }

    fn next_sibling(&self, window: Handle) -> Option<Handle> {
        let siblings = &self.children[DESKTOP];
        let index = siblings.iter().position(|&sibling| sibling == window)?;
        siblings.get(index + 1).copied()
    }

    fn top_level_windows(&self) -> Vec<Handle> {
        self.children[DESKTOP].clone()
    }
}

/// A window of another process whose executable `app.exe` the fake image name
/// resolves to.
fn app_window(class: &[u8], title: &[u8]) -> FakeWindow {
    FakeWindow {
        class: Some(class.to_vec()),
        title: Some(title.to_vec()),
        ..FakeWindow::default()
    }
}

fn accept_all(_: Option<&[u8]>, _: Option<&[u8]>, _: Option<&[u8]>) -> bool {
    true
}

fn entry(desc: &[u8], value: &[u8]) -> Entry {
    Entry {
        desc: desc.to_vec(),
        value: value.to_vec(),
    }
}

/* check_window_valid: the visibility, style and rect filter of the walk. */

#[test]
fn characterize_valid_visible_window() {
    let host = FakeHost::with_window();

    assert!(check_window_valid(&host, 1, INCLUDE_MINIMIZED));
    assert!(check_window_valid(&host, 1, EXCLUDE_MINIMIZED));
}

#[test]
fn characterize_valid_invisible_window() {
    let mut host = FakeHost::with_window();
    host.set(
        1,
        FakeWindow {
            visible: false,
            ..FakeWindow::default()
        },
    );

    assert!(!check_window_valid(&host, 1, INCLUDE_MINIMIZED));
    assert!(!check_window_valid(&host, 1, EXCLUDE_MINIMIZED));
}

#[test]
fn characterize_valid_iconic_window() {
    let mut host = FakeHost::with_window();
    host.set(
        1,
        FakeWindow {
            iconic: true,
            ..FakeWindow::default()
        },
    );

    assert!(check_window_valid(&host, 1, INCLUDE_MINIMIZED));
    assert!(!check_window_valid(&host, 1, EXCLUDE_MINIMIZED));
}

#[test]
fn characterize_valid_cloaked_window() {
    let mut host = FakeHost::with_window();
    host.set(
        1,
        FakeWindow {
            cloaked: true,
            ..FakeWindow::default()
        },
    );

    assert!(check_window_valid(&host, 1, INCLUDE_MINIMIZED));
    assert!(!check_window_valid(&host, 1, EXCLUDE_MINIMIZED));
}

#[test]
fn characterize_valid_tool_window() {
    let mut host = FakeHost::with_window();
    host.set(
        1,
        FakeWindow {
            ex_style: WS_EX_TOOLWINDOW,
            ..FakeWindow::default()
        },
    );

    assert!(!check_window_valid(&host, 1, INCLUDE_MINIMIZED));
    assert!(!check_window_valid(&host, 1, EXCLUDE_MINIMIZED));
}

#[test]
fn characterize_valid_child_window() {
    let mut host = FakeHost::with_window();
    host.set(
        1,
        FakeWindow {
            style: WS_CHILD,
            ..FakeWindow::default()
        },
    );

    assert!(!check_window_valid(&host, 1, INCLUDE_MINIMIZED));
    assert!(!check_window_valid(&host, 1, EXCLUDE_MINIMIZED));
}

#[test]
fn characterize_valid_empty_client_rect() {
    let mut host = FakeHost::with_window();
    host.set(
        1,
        FakeWindow {
            client: (0, 100),
            ..FakeWindow::default()
        },
    );

    assert!(check_window_valid(&host, 1, INCLUDE_MINIMIZED));
    assert!(!check_window_valid(&host, 1, EXCLUDE_MINIMIZED));
}

/* first_window and next_window: the Z-order walk. */

#[test]
fn walk_first_window_is_the_first_top_level() {
    let mut host = FakeHost::with_window();
    host.top_level(app_window(b"Second", b"SecondTitle"));
    let mut walk = Walk::default();

    assert_eq!(first_window(&host, INCLUDE_MINIMIZED, &mut walk), Some(1));
    assert!(walk.use_find_window_ex);
    assert_eq!(walk.parent, None);
}

#[test]
fn walk_first_window_skips_invalid() {
    let mut host = FakeHost::new();
    host.top_level(FakeWindow {
        visible: false,
        ..FakeWindow::default()
    });
    host.top_level(app_window(b"Second", b"SecondTitle"));
    let mut walk = Walk::default();

    assert_eq!(first_window(&host, INCLUDE_MINIMIZED, &mut walk), Some(2));
}

#[test]
fn walk_first_window_without_find_window_ex() {
    let mut host = FakeHost::with_window();
    host.no_find_window_ex = true;
    let mut walk = Walk::default();

    assert_eq!(first_window(&host, INCLUDE_MINIMIZED, &mut walk), Some(1));
    assert!(!walk.use_find_window_ex);
    assert_eq!(walk.parent, None);
}

#[test]
fn walk_first_window_restarts_from_the_desktop_child() {
    let mut host = FakeHost::new();
    host.top_level(FakeWindow {
        visible: false,
        ..FakeWindow::default()
    });
    host.top_level(app_window(b"Second", b"SecondTitle"));
    host.find_window_ex_limit = Some(1);
    let mut walk = Walk::default();

    assert_eq!(first_window(&host, INCLUDE_MINIMIZED, &mut walk), Some(2));
    assert!(!walk.use_find_window_ex);
}

#[test]
fn walk_next_window_skips_invalid() {
    let mut host = FakeHost::with_window();
    host.top_level(FakeWindow {
        visible: false,
        ..FakeWindow::default()
    });
    host.top_level(app_window(b"Third", b"ThirdTitle"));
    let mut walk = Walk::default();

    assert_eq!(first_window(&host, INCLUDE_MINIMIZED, &mut walk), Some(1));
    assert_eq!(
        next_window(&host, Some(1), INCLUDE_MINIMIZED, &mut walk),
        Some(3)
    );
    assert_eq!(
        next_window(&host, Some(3), INCLUDE_MINIMIZED, &mut walk),
        None
    );
}

#[test]
fn walk_next_window_returns_uwp_content_child() {
    let mut host = FakeHost::new();
    host.top_level(app_window(b"First", b"FirstTitle"));
    let frame = host.top_level(app_window(b"ApplicationFrameWindow", b"FrameTitle"));
    let child = host.child(
        frame,
        FakeWindow {
            class: Some(b"Windows.UI.Core.CoreWindow".to_vec()),
            process_id: 300,
            ..FakeWindow::default()
        },
    );
    let mut walk = Walk::default();

    assert_eq!(first_window(&host, INCLUDE_MINIMIZED, &mut walk), Some(1));
    assert_eq!(
        next_window(&host, Some(1), INCLUDE_MINIMIZED, &mut walk),
        Some(child)
    );
    assert_eq!(walk.parent, Some(frame));
}

#[test]
fn walk_next_window_hands_the_frame_back() {
    let mut host = FakeHost::new();
    let frame = host.top_level(app_window(b"ApplicationFrameWindow", b"FrameTitle"));
    let child = host.child(
        frame,
        FakeWindow {
            class: Some(b"Windows.UI.Core.CoreWindow".to_vec()),
            process_id: 300,
            ..FakeWindow::default()
        },
    );
    let last = host.top_level(app_window(b"Last", b"LastTitle"));
    let mut walk = Walk::default();

    assert_eq!(
        first_window(&host, INCLUDE_MINIMIZED, &mut walk),
        Some(child)
    );
    assert_eq!(walk.parent, Some(frame));
    assert_eq!(
        next_window(&host, Some(child), INCLUDE_MINIMIZED, &mut walk),
        Some(last)
    );
    assert_eq!(walk.parent, None);
}

/* ms_fill_window_list: one entry per window the callback accepts. */

#[test]
fn characterize_fill_list_skips_own_window() {
    let mut host = FakeHost::with_window();
    host.set(
        1,
        FakeWindow {
            process_id: CURRENT_PROCESS,
            ..FakeWindow::default()
        },
    );

    assert_eq!(
        fill_window_list(&host, INCLUDE_MINIMIZED, &mut accept_all),
        Vec::new()
    );
}

#[test]
fn characterize_fill_list_callback_rejects() {
    let host = FakeHost::with_window();
    let mut reject = |_: Option<&[u8]>, _: Option<&[u8]>, _: Option<&[u8]>| false;

    assert_eq!(
        fill_window_list(&host, INCLUDE_MINIMIZED, &mut reject),
        Vec::new()
    );
}

#[test]
fn edge_fill_list_hides_internal_exe() {
    let mut host = FakeHost::new();
    let internal = INTERNAL_EXES_EXACT[0];
    host.images
        .insert(FOREIGN_PROCESS, [b"C:\\".as_slice(), internal].concat());
    host.top_level(app_window(b"InternalClass", b"InternalTitle"));

    assert_eq!(
        fill_window_list(&host, INCLUDE_MINIMIZED, &mut accept_all),
        Vec::new()
    );
}

#[test]
fn edge_fill_list_hides_untitled_explorer() {
    let mut host = FakeHost::new();
    host.images
        .insert(FOREIGN_PROCESS, b"C:\\explorer.exe".to_vec());
    host.top_level(FakeWindow {
        title: None,
        ..FakeWindow::default()
    });

    assert_eq!(
        fill_window_list(&host, INCLUDE_MINIMIZED, &mut accept_all),
        Vec::new()
    );
}

#[test]
fn edge_fill_list_lists_titled_explorer() {
    let mut host = FakeHost::new();
    host.images
        .insert(FOREIGN_PROCESS, b"C:\\explorer.exe".to_vec());
    host.top_level(app_window(b"CabinetWClass", b"Downloads"));

    assert_eq!(
        fill_window_list(&host, INCLUDE_MINIMIZED, &mut accept_all),
        vec![entry(
            b"[explorer.exe]: Downloads",
            b"Downloads:CabinetWClass:explorer.exe"
        )]
    );
}

#[test]
fn characterize_fill_list_entry_name_and_value() {
    let host = FakeHost::with_window();

    assert_eq!(
        fill_window_list(&host, INCLUDE_MINIMIZED, &mut accept_all),
        vec![entry(b"[app.exe]: MyTitle", b"MyTitle:MyClass:app.exe")]
    );
}

#[test]
fn edge_fill_list_prints_a_separator_terminated_exe_as_null() {
    let mut host = FakeHost::with_window();
    host.images.insert(FOREIGN_PROCESS, b"C:\\app\\".to_vec());

    // The C copies the bytes after the last separator, which are none, so its
    // `dstr` stays NULL: the name prints as `(null)` and encodes as nothing.
    assert_eq!(
        fill_window_list(&host, INCLUDE_MINIMIZED, &mut accept_all),
        vec![entry(b"[(null)]: MyTitle", b"MyTitle:MyClass:")]
    );
}

#[test]
fn edge_fill_list_encodes_escapes() {
    let mut host = FakeHost::new();
    host.top_level(app_window(b"My#Class", b"My:Title"));

    assert_eq!(
        fill_window_list(&host, INCLUDE_MINIMIZED, &mut accept_all),
        vec![entry(
            b"[app.exe]: My:Title",
            b"My#3ATitle:My#22Class:app.exe"
        )]
    );
}

#[test]
fn edge_fill_list_missing_class() {
    let mut host = FakeHost::new();
    host.top_level(FakeWindow {
        class: None,
        ..FakeWindow::default()
    });

    assert_eq!(
        fill_window_list(&host, INCLUDE_MINIMIZED, &mut accept_all),
        vec![entry(b"[app.exe]: MyTitle", b"MyTitle::app.exe")]
    );
}

#[test]
fn edge_fill_list_missing_title() {
    let mut host = FakeHost::new();
    host.top_level(FakeWindow {
        title: None,
        ..FakeWindow::default()
    });

    assert_eq!(
        fill_window_list(&host, INCLUDE_MINIMIZED, &mut accept_all),
        vec![entry(b"[app.exe]: (null)", b":MyClass:app.exe")]
    );
}

#[test]
fn edge_fill_list_callback_sees_the_fields() {
    let host = FakeHost::with_window();
    let mut seen = Vec::new();
    let mut record = |title: Option<&[u8]>, class: Option<&[u8]>, exe: Option<&[u8]>| {
        seen.push((
            title.map(<[u8]>::to_vec),
            class.map(<[u8]>::to_vec),
            exe.map(<[u8]>::to_vec),
        ));
        true
    };

    let _ = fill_window_list(&host, INCLUDE_MINIMIZED, &mut record);

    assert_eq!(
        seen,
        vec![(
            Some(b"MyTitle".to_vec()),
            Some(b"MyClass".to_vec()),
            Some(b"app.exe".to_vec())
        )]
    );
}

/* ms_check_window_property_setting: the preserved saved window. */

#[test]
fn characterize_check_setting_match_is_kept() {
    let items = [Some(b"MyTitle:MyClass:app.exe".as_slice())];

    assert_eq!(
        check_window_property_setting(Some(b"MyTitle:MyClass:app.exe"), &items),
        Setting::Kept
    );
}

#[test]
fn characterize_check_setting_empty_is_kept() {
    let items = [Some(b"Other:OtherClass:other.exe".as_slice())];

    assert_eq!(
        check_window_property_setting(Some(b""), &items),
        Setting::Kept
    );
}

#[test]
fn characterize_check_setting_null_is_kept() {
    assert_eq!(check_window_property_setting(None, &[]), Setting::Kept);
}

#[test]
fn characterize_check_setting_inserts_preserved() {
    let items = [Some(b"Other:OtherClass:other.exe".as_slice())];

    assert_eq!(
        check_window_property_setting(Some(b"MyTitle:MyClass:app.exe"), &items),
        Setting::Preserved {
            desc: b"[app.exe]: MyTitle".to_vec(),
            value: b"MyTitle:MyClass:app.exe".to_vec(),
        }
    );
}

#[test]
fn edge_check_setting_decodes_the_name() {
    assert_eq!(
        check_window_property_setting(Some(b"My#3ATitle:My#22Class:app.exe"), &[]),
        Setting::Preserved {
            desc: b"[app.exe]: My:Title".to_vec(),
            value: b"My#3ATitle:My#22Class:app.exe".to_vec(),
        }
    );
}

#[test]
fn edge_check_setting_short_saved_string_has_no_fields() {
    assert_eq!(
        check_window_property_setting(Some(b"MyTitle:MyClass"), &[]),
        Setting::Preserved {
            desc: b"[(null)]: (null)".to_vec(),
            value: b"MyTitle:MyClass".to_vec(),
        }
    );
}

/* ms_find_window: the best rating of the Z-order walk. */

#[test]
fn characterize_find_window_exact_match() {
    let mut host = FakeHost::new();
    host.top_level(app_window(b"OtherClass", b"OtherTitle"));
    let target = host.top_level(app_window(b"MyClass", b"MyTitle"));

    assert_eq!(
        find_window(
            &host,
            INCLUDE_MINIMIZED,
            PRIORITY_CLASS,
            Some(b"MyClass"),
            Some(b"MyTitle"),
            Some(b"app.exe")
        ),
        Some(target)
    );
}

#[test]
fn characterize_find_window_null_class_is_none() {
    let host = FakeHost::with_window();

    assert_eq!(
        find_window(
            &host,
            INCLUDE_MINIMIZED,
            PRIORITY_CLASS,
            None,
            Some(b"MyTitle"),
            Some(b"app.exe")
        ),
        None
    );
}

#[test]
fn edge_find_window_no_match_is_none() {
    let host = FakeHost::with_window();

    assert_eq!(
        find_window(
            &host,
            INCLUDE_MINIMIZED,
            PRIORITY_CLASS,
            Some(b"AbsentClass"),
            Some(b"AbsentTitle"),
            Some(b"absent.exe")
        ),
        None
    );
}

#[test]
fn edge_find_window_prefers_the_lower_rating() {
    let mut host = FakeHost::new();
    host.top_level(app_window(b"MyClass", b"Another title"));
    let target = host.top_level(app_window(b"MyClass", b"MyTitle"));

    assert_eq!(
        find_window(
            &host,
            INCLUDE_MINIMIZED,
            PRIORITY_CLASS,
            Some(b"MyClass"),
            Some(b"MyTitle"),
            Some(b"app.exe")
        ),
        Some(target)
    );
}

/* ms_find_window_top_level: the same choice over EnumWindows(). */

#[test]
fn characterize_find_window_top_level_exact_match() {
    let mut host = FakeHost::new();
    host.top_level(app_window(b"OtherClass", b"OtherTitle"));
    let target = host.top_level(app_window(b"MyClass", b"MyTitle"));

    assert_eq!(
        find_window_top_level(
            &host,
            INCLUDE_MINIMIZED,
            PRIORITY_CLASS,
            Some(b"MyClass"),
            Some(b"MyTitle"),
            Some(b"app.exe")
        ),
        Some(target)
    );
}

#[test]
fn characterize_find_window_top_level_null_class_is_none() {
    let host = FakeHost::with_window();

    assert_eq!(
        find_window_top_level(
            &host,
            INCLUDE_MINIMIZED,
            PRIORITY_CLASS,
            None,
            Some(b"MyTitle"),
            Some(b"app.exe")
        ),
        None
    );
}

#[test]
fn edge_find_window_top_level_skips_cloaked() {
    let mut host = FakeHost::new();
    host.top_level(FakeWindow {
        cloaked: true,
        ..FakeWindow::default()
    });
    let target = host.top_level(app_window(b"MyClass", b"Another title"));

    assert_eq!(
        find_window_top_level(
            &host,
            INCLUDE_MINIMIZED,
            PRIORITY_CLASS,
            Some(b"MyClass"),
            Some(b"MyTitle"),
            Some(b"app.exe")
        ),
        Some(target)
    );
}

#[test]
fn edge_find_window_top_level_skips_invisible() {
    let mut host = FakeHost::new();
    host.top_level(FakeWindow {
        visible: false,
        ..FakeWindow::default()
    });
    let target = host.top_level(app_window(b"MyClass", b"Another title"));

    assert_eq!(
        find_window_top_level(
            &host,
            INCLUDE_MINIMIZED,
            PRIORITY_CLASS,
            Some(b"MyClass"),
            Some(b"MyTitle"),
            Some(b"app.exe")
        ),
        Some(target)
    );
}
