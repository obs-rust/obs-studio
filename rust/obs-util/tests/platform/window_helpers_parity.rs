//! Tier 3 parity: `obs_util::window_helpers` against the original
//! `window-helpers.c.h` (oracle/window_helpers_list_windows.c), both over the
//! same fake desktop.
//!
//! Tier 2 (`test/cmocka/test_window_helpers_list.c`) can only create windows
//! of the test binary itself, so the walk never reaches a window of another
//! process, the UWP frame's content child, the tool-window and child-window
//! rejections of `check_window_valid()` or the rating of a foreign executable;
//! and it cannot make `GetClassNameW()` or `GetWindowTextW()` fail. This file
//! drives the unchanged C unit through the oracle's thread-local fake table --
//! every window's class, title, process id, child list, visibility, style,
//! client rect and DWM cloaking, and every process's image name -- and a
//! [`FakeHost`] holding the same data through the safe core, and compares what
//! the four exports do: the entries `ms_fill_window_list()` adds, whether
//! `ms_check_window_property_setting()` inserts the saved window and what it
//! inserts, and which window `ms_find_window()` and
//! `ms_find_window_top_level()` pick.
//!
//! The property list and settings object the C unit takes are built by the
//! oracle's own harness, so neither type reaches this file.
//!
//! Intentional exclusions:
//! - A window whose class name is empty *and* whose title read fails is still
//!   compared, but a title longer than 1024 units is not: the C heap path
//!   copies into `malloc()`'d memory while the core copies through
//!   `window_text()`, and both return the same bytes; the fake's fixed title
//!   buffer is what the case would have to exceed, and Tier 1 pins the long
//!   title.
//! - The FFI shims of the four exports call real Win32, so the comparison is
//!   oracle-to-core, not shim-to-oracle.

use std::collections::BTreeMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr;

use obs_c_oracle::obs_properties::{
    oracle_obs_property_list_item_count, oracle_obs_property_list_item_disabled,
    oracle_obs_property_list_item_name, oracle_obs_property_list_item_string,
};
use obs_c_oracle::window_helpers_list as oracle;
use obs_util::window_helpers::{
    EXCLUDE_MINIMIZED, Entry, Host as WindowHost, INCLUDE_MINIMIZED, Setting,
    check_window_property_setting, fill_window_list, find_window, find_window_top_level,
};
use obs_util::window_helpers_metadata::Host as MetadataHost;

use obs_util::window_match::{PRIORITY_CLASS, PRIORITY_EXE, PRIORITY_TITLE};
use proptest::prelude::*;

/// The class names the fake windows and the lookups' queries use.
const CLASSES: [&[u8]; 4] = [
    b"MyClass",
    b"ApplicationFrameWindow",
    b"Windows.UI.Core.CoreWindow",
    b"Chrome_WidgetWin_1",
];
/// The titles the fake windows and the lookups' queries use.
const TITLES: [&[u8]; 3] = [b"MyTitle", b"obs", b"Explorer"];
/// The full query grid: no class (NULL), each fake class, and one that no
/// window has.
const CLASS_QUERIES: [Option<&[u8]>; 6] = [
    None,
    Some(b"MyClass"),
    Some(b"ApplicationFrameWindow"),
    Some(b"Windows.UI.Core.CoreWindow"),
    Some(b"Chrome_WidgetWin_1"),
    Some(b"Unknown"),
];
/// The titles the lookups query, `None` for a NULL one.
const TITLE_QUERIES: [Option<&[u8]>; 4] = [None, Some(b"MyTitle"), Some(b"obs"), Some(b"Explorer")];
/// The executables the lookups query: the fake processes' images' basenames,
/// NULL, and one that no window has.
const EXE_QUERIES: [Option<&[u8]>; 4] = [
    None,
    Some(b"app.exe"),
    Some(b"obs64.exe"),
    Some(b"other.exe"),
];

/// This process, as the fake `GetCurrentProcessId()` reports it.
const CURRENT_PROCESS: u32 = 100;
/// A window of another process, whose image name is `C:\app.exe`.
const FOREIGN_PROCESS: u32 = 200;
/// A second foreign process, whose image name is `C:\other.exe`.
const THIRD_PROCESS: u32 = 300;

/// The handle of the desktop window, which is the parent of the top-level
/// list; every other handle is `0x100 + index`.
const DESKTOP: usize = 0x10;

const WS_CHILD: u32 = 0x4000_0000;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;

/// One window as the Win32 reads answer for it.
#[derive(Debug, Clone)]
struct FakeWindow {
    /// `None` is `GetClassNameW()` returning 0.
    class: Option<Vec<u8>>,
    /// `None` is a zero title length; `text_fails` is a read that returns 0
    /// while the length stays.
    title: Option<Vec<u8>>,
    text_fails: bool,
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
            text_fails: false,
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
#[derive(Debug, Clone, Default)]
struct FakeHost {
    windows: BTreeMap<usize, FakeWindow>,
    /// The top-level list, in `EnumWindows()` and Z order.
    top_level: Vec<usize>,
    /// `children[parent]` is `parent`'s child list, as `FindWindowExW()` finds
    /// it; the desktop's is `top_level`.
    children: BTreeMap<usize, Vec<usize>>,
    /// Process id to image name, as `GetProcessImageFileNameW()` reads it.
    images: BTreeMap<u32, Vec<u8>>,
}

impl FakeHost {
    /// An empty desktop with the two foreign processes' image names.
    fn new() -> Self {
        let mut images = BTreeMap::new();
        images.insert(FOREIGN_PROCESS, b"C:\\app.exe".to_vec());
        images.insert(THIRD_PROCESS, b"C:\\other.exe".to_vec());

        Self {
            images,
            ..Self::default()
        }
    }

    /// Adds `window` as the next top-level window, in Z order.
    fn top_level(&mut self, window: FakeWindow) -> usize {
        let handle = 0x100 + self.windows.len();
        self.windows.insert(handle, window);
        self.top_level.push(handle);
        handle
    }

    /// Adds `window` to `parent`'s child list.
    fn child(&mut self, parent: usize, window: FakeWindow) -> usize {
        let handle = 0x100 + self.windows.len();
        self.windows.insert(handle, window);
        self.children.entry(parent).or_default().push(handle);
        handle
    }

    /// Replaces a window's reads, keeping its place in the walk.
    fn set(&mut self, handle: usize, window: FakeWindow) {
        self.windows.insert(handle, window);
    }

    /// Fills the oracle's thread-local table with this host's data, after
    /// clearing it: every check starts from the same table on both sides.
    fn apply(&self) {
        // SAFETY: the fake table belongs to this thread, and every setter
        // copies its strings into fixed arrays.
        unsafe {
            oracle::oracle_list_fake_reset();
            oracle::oracle_list_fake_set_current_process_id(CURRENT_PROCESS);
            assert!(oracle::oracle_list_fake_set_desktop(handle(DESKTOP)));
        }

        for (&hwnd, window) in &self.windows {
            let class = window.class.as_deref().map(wide);
            let title = window.title.as_deref().map(wide);
            // SAFETY: `hwnd` is a fake handle; `class` and `title` are
            // NUL-terminated and outlive the call.
            let added = unsafe {
                oracle::oracle_list_fake_add_window(
                    handle(hwnd),
                    window.process_id,
                    class.as_ref().map_or(ptr::null(), Vec::as_ptr),
                    title.as_ref().map_or(ptr::null(), Vec::as_ptr),
                )
            };
            assert!(added, "window {hwnd:#x} fits the fake table");

            if window.text_fails {
                // SAFETY: `hwnd` is a fake handle.
                let failed =
                    unsafe { oracle::oracle_list_fake_set_window_text_fails(handle(hwnd), true) };
                assert!(failed, "window {hwnd:#x} is in the fake table");
            }

            let (right, bottom) = window.client;
            // SAFETY: `hwnd` is a fake handle.
            let set = unsafe {
                oracle::oracle_list_fake_set_window_state(
                    handle(hwnd),
                    window.visible,
                    window.iconic,
                    window.cloaked,
                    right,
                    bottom,
                    isize::try_from(u64::from(window.style)).unwrap_or_default(),
                    isize::try_from(u64::from(window.ex_style)).unwrap_or_default(),
                )
            };
            assert!(set, "window {hwnd:#x} is in the fake table");

            let children: Vec<*mut c_void> = self
                .children
                .get(&hwnd)
                .map(|children| children.iter().copied().map(handle).collect())
                .unwrap_or_default();
            // SAFETY: `hwnd` and `children` hold fake handles.
            let set = unsafe {
                oracle::oracle_list_fake_set_children(
                    handle(hwnd),
                    children.as_ptr(),
                    children.len(),
                )
            };
            assert!(set, "the children of {hwnd:#x} fit the fake table");
        }

        let top_level: Vec<*mut c_void> = self.top_level.iter().copied().map(handle).collect();
        // SAFETY: `top_level` holds fake handles.
        let set =
            unsafe { oracle::oracle_list_fake_set_top_level(top_level.as_ptr(), top_level.len()) };
        assert!(set, "the top-level list fits the fake table");

        for (&process_id, image) in &self.images {
            let image = wide(image);
            // SAFETY: `image` is NUL-terminated and outlives the call.
            let set =
                unsafe { oracle::oracle_list_fake_set_process_image(process_id, image.as_ptr()) };
            assert!(set, "the image of process {process_id} fits the fake table");
        }
    }
}

impl MetadataHost for FakeHost {
    type Handle = usize;

    fn class_name(&self, window: Self::Handle) -> Option<Vec<u8>> {
        let class = self.windows.get(&window)?.class.clone()?;
        // An empty class name is GetClassNameW() returning 0.
        (!class.is_empty()).then_some(class)
    }

    fn text_length(&self, window: Self::Handle) -> usize {
        self.windows
            .get(&window)
            .and_then(|window| window.title.as_ref())
            .map_or(0, Vec::len)
    }

    fn window_text(&self, window: Self::Handle, len: usize) -> Option<Vec<u8>> {
        let window = self.windows.get(&window)?;
        if window.text_fails {
            return None;
        }

        let title = window.title.as_ref()?;
        let copied = title.len().min(len);
        (copied > 0).then(|| title[..copied].to_vec())
    }

    fn thread_process_id(&self, window: Self::Handle) -> u32 {
        self.windows
            .get(&window)
            .map_or(0, |window| window.process_id)
    }

    fn current_process_id(&self) -> u32 {
        CURRENT_PROCESS
    }

    fn process_image_name(&self, process_id: u32) -> Option<Vec<u8>> {
        self.images.get(&process_id).cloned()
    }

    fn find_window_ex(
        &self,
        parent: Self::Handle,
        after: Option<Self::Handle>,
    ) -> Option<Self::Handle> {
        let children = self.children(parent)?;
        let index = match after {
            None => 0,
            Some(after) => children
                .iter()
                .position(|&child| child == after)?
                .checked_add(1)?,
        };
        children.get(index).copied()
    }
}

impl FakeHost {
    /// The child list of `parent`: the top-level list for the desktop.
    fn children(&self, parent: usize) -> Option<&Vec<usize>> {
        if parent == DESKTOP {
            return Some(&self.top_level);
        }

        self.children.get(&parent)
    }
}

impl WindowHost for FakeHost {
    fn is_window_visible(&self, window: Self::Handle) -> bool {
        self.windows
            .get(&window)
            .is_some_and(|window| window.visible)
    }

    fn is_iconic(&self, window: Self::Handle) -> bool {
        self.windows
            .get(&window)
            .is_some_and(|window| window.iconic)
    }

    fn is_window_cloaked(&self, window: Self::Handle) -> bool {
        self.windows
            .get(&window)
            .is_some_and(|window| window.cloaked)
    }

    fn client_rect(&self, window: Self::Handle) -> (i32, i32) {
        self.windows
            .get(&window)
            .map_or((0, 0), |window| window.client)
    }

    fn window_style(&self, window: Self::Handle) -> u32 {
        self.windows.get(&window).map_or(0, |window| window.style)
    }

    fn window_ex_style(&self, window: Self::Handle) -> u32 {
        self.windows
            .get(&window)
            .map_or(0, |window| window.ex_style)
    }

    fn desktop_window(&self) -> Self::Handle {
        DESKTOP
    }

    fn first_child(&self, parent: Self::Handle) -> Option<Self::Handle> {
        self.children(parent)?.first().copied()
    }

    fn next_sibling(&self, window: Self::Handle) -> Option<Self::Handle> {
        let siblings = &self.top_level;
        let index = siblings.iter().position(|&sibling| sibling == window)?;
        siblings.get(index.checked_add(1)?).copied()
    }

    fn top_level_windows(&self) -> Vec<Self::Handle> {
        self.top_level.clone()
    }
}

/// `hwnd` as the C `HWND` the fake table keys on. Never dereferenced.
fn handle(hwnd: usize) -> *mut c_void {
    ptr::without_provenance_mut(hwnd)
}

/// `s` as NUL-terminated UTF-16, the form the fake table stores and
/// `dstr_from_wcs()` converts back.
fn wide(s: &[u8]) -> Vec<u16> {
    let text = std::str::from_utf8(s).expect("the fake's strings are UTF-8");
    text.encode_utf16().chain([0]).collect()
}

/// A C string for the exports that take one, or NULL for `None`.
fn c_string(s: Option<&[u8]>) -> Option<CString> {
    s.map(|s| CString::new(s).expect("the fake's strings have no NUL"))
}

/// The bytes of an oracle string, or `None` for NULL.
fn bytes(p: *const c_char) -> Option<Vec<u8>> {
    (!p.is_null()).then(|| {
        // SAFETY: the oracle's strings are NUL-terminated and outlive the call.
        unsafe { CStr::from_ptr(p) }.to_bytes().to_vec()
    })
}

/// The entries of the oracle's property list, as the list shows them.
fn oracle_entries(p: *mut c_void) -> Vec<Entry> {
    // SAFETY: `p` is the property list the harness returned.
    let count = unsafe { oracle_obs_property_list_item_count(p) };
    (0..count)
        .map(|index| {
            // SAFETY: `index` is below the count.
            let desc = unsafe { oracle_obs_property_list_item_name(p, index) };
            // SAFETY: `index` is below the count.
            let value = unsafe { oracle_obs_property_list_item_string(p, index) };
            Entry {
                desc: bytes(desc).unwrap_or_default(),
                value: bytes(value).unwrap_or_default(),
            }
        })
        .collect()
}

/// One `ms_fill_window_list()` run on the oracle's table: the entries it adds
/// for `mode` and `callback` (0 for NULL, 1 to reject every window, 2 to
/// accept them all).
fn oracle_fill(mode: i32, callback: i32) -> Vec<Entry> {
    let mut properties: *mut c_void = ptr::null_mut();
    // SAFETY: the harness builds the property list and the fake table answers
    // every Win32 call.
    let p = unsafe { oracle::oracle_list_harness_fill(mode, callback, &mut properties) };
    let entries = oracle_entries(p);
    // SAFETY: `properties` came from the harness and is freed once.
    unsafe { oracle::oracle_list_harness_destroy(properties) };
    entries
}

/// The core's entries for the same run.
fn core_fill(host: &FakeHost, mode: i32, accept: bool) -> Vec<Entry> {
    let mut callback = |_: Option<&[u8]>, _: Option<&[u8]>, _: Option<&[u8]>| accept;
    fill_window_list(host, mode, &mut callback)
}

/// Compares the four exports over one fake desktop.
fn compare(host: &FakeHost, context: &str) {
    host.apply();

    for mode in [INCLUDE_MINIMIZED, EXCLUDE_MINIMIZED] {
        for (callback, accept) in [(0, true), (1, false), (2, true)] {
            let core = core_fill(host, mode, accept);
            let oracle = oracle_fill(mode, callback);
            assert_eq!(
                core, oracle,
                "{context}: fill, mode {mode}, callback {callback}"
            );
        }
    }

    for mode in [INCLUDE_MINIMIZED, EXCLUDE_MINIMIZED] {
        for priority in [PRIORITY_CLASS, PRIORITY_TITLE, PRIORITY_EXE] {
            for class in CLASS_QUERIES {
                for title in TITLE_QUERIES {
                    for exe in EXE_QUERIES {
                        let class_c = c_string(class);
                        let title_c = c_string(title);
                        let exe_c = c_string(exe);
                        let class_p = class_c.as_ref().map_or(ptr::null(), |s| s.as_ptr());
                        let title_p = title_c.as_ref().map_or(ptr::null(), |s| s.as_ptr());
                        let exe_p = exe_c.as_ref().map_or(ptr::null(), |s| s.as_ptr());

                        // SAFETY: each pointer is NULL or NUL-terminated, and
                        // the fake table answers every Win32 call.
                        let found = unsafe {
                            oracle::oracle_list_find_window(mode, priority, class_p, title_p, exe_p)
                        };
                        // SAFETY: as above.
                        let found_top = unsafe {
                            oracle::oracle_list_find_window_top_level(
                                mode, priority, class_p, title_p, exe_p,
                            )
                        };

                        let what = format!(
                            "{context}: mode {mode}, priority {priority}, \
                             class {class:?}, title {title:?}, exe {exe:?}"
                        );
                        assert_eq!(
                            find_window(host, mode, priority, class, title, exe),
                            option_handle(found),
                            "{what}: ms_find_window"
                        );
                        assert_eq!(
                            find_window_top_level(host, mode, priority, class, title, exe),
                            option_handle(found_top),
                            "{what}: ms_find_window_top_level"
                        );
                    }
                }
            }
        }
    }
}

/// The handle an oracle result names, `None` for NULL.
fn option_handle(found: *mut c_void) -> Option<usize> {
    (!found.is_null()).then(|| found.addr())
}

/// One `ms_check_window_property_setting()` run on both sides: whether the
/// value is inserted at `index` into a list holding `items`, and what the
/// inserted item is.
fn compare_check(items: &[&[u8]], value: &[u8], index: usize, context: &str) {
    let core_items: Vec<Option<&[u8]>> = items.iter().copied().map(Some).collect();
    let expected = check_window_property_setting(Some(value), &core_items);

    let c_items: Vec<CString> = items
        .iter()
        .map(|item| CString::new(*item).expect("the list values have no NUL"))
        .collect();
    let pointers: Vec<*const c_char> = c_items.iter().map(|item| item.as_ptr()).collect();
    let value_c = CString::new(value).expect("the setting's value has no NUL");

    let mut properties: *mut c_void = ptr::null_mut();
    let mut inserted = false;
    // SAFETY: the harness builds both objects and the fake table answers the
    // unit's Win32 calls.
    let p = unsafe {
        oracle::oracle_list_harness_check(
            value_c.as_ptr(),
            pointers.as_ptr(),
            pointers.len(),
            index,
            &mut properties,
            &mut inserted,
        )
    };

    // SAFETY: `p` is the list property the harness returned.
    let count = unsafe { oracle_obs_property_list_item_count(p) };
    assert_eq!(
        count,
        items.len() + usize::from(inserted),
        "{context}: the item count"
    );

    match expected {
        Setting::Kept => assert!(!inserted, "{context}: C inserts nothing"),
        Setting::Preserved { desc, value } => {
            assert!(inserted, "{context}: C inserts the value");
            // SAFETY: the insertion made `index` a valid item.
            let name = unsafe { oracle_obs_property_list_item_name(p, index) };
            // SAFETY: as above.
            let string = unsafe { oracle_obs_property_list_item_string(p, index) };
            // SAFETY: as above.
            let disabled = unsafe { oracle_obs_property_list_item_disabled(p, index) };
            assert_eq!(bytes(name), Some(desc), "{context}: the item name");
            assert_eq!(bytes(string), Some(value), "{context}: the item value");
            assert!(disabled, "{context}: the item is disabled");
        }
    }

    // SAFETY: `properties` came from the harness and is freed once.
    unsafe { oracle::oracle_list_harness_destroy(properties) };
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(48)))]

    /// A random desktop: the walk, the list's entries and both lookups agree
    /// on every window, class, title, executable and mode.
    #[test]
    fn parity_random_desktop(windows in prop::collection::vec(window_strategy(), 1..5)) {
        let mut host = FakeHost::new();
        let mut handles = Vec::new();
        for window in windows {
            handles.push(host.top_level(window));
        }

        // Half the windows get a child list, so the UWP substitution and the
        // parent hand-back run whenever the parent's class is a UWP one.
        for (index, &parent) in handles.iter().enumerate() {
            if index % 2 == 0 {
                let child = host.child(parent, FakeWindow {
                    class: Some(b"Windows.UI.Core.CoreWindow".to_vec()),
                    title: Some(b"Content".to_vec()),
                    ..FakeWindow::default()
                });
                prop_assert!(host.windows.contains_key(&child));
            }
        }

        compare(&host, "random desktop");
    }
}

/// A window with any class, title, style and rect the walk can meet.
fn window_strategy() -> impl Strategy<Value = FakeWindow> {
    (
        prop::option::of(prop::sample::select(CLASSES.to_vec())),
        prop::option::of(prop::sample::select(TITLES.to_vec())),
        any::<bool>(),
        prop::sample::select(vec![CURRENT_PROCESS, FOREIGN_PROCESS, THIRD_PROCESS]),
        (any::<bool>(), any::<bool>(), any::<bool>()),
        (0i32..3, 0i32..3),
        prop::sample::select(vec![0u32, WS_CHILD]),
        prop::sample::select(vec![0u32, WS_EX_TOOLWINDOW]),
    )
        .prop_map(
            |(
                class,
                title,
                text_fails,
                process_id,
                (visible, iconic, cloaked),
                client,
                style,
                ex_style,
            )| FakeWindow {
                class: class.map(<[u8]>::to_vec),
                title: title.map(<[u8]>::to_vec),
                text_fails,
                process_id,
                visible,
                iconic,
                cloaked,
                client,
                style,
                ex_style,
            },
        )
}

/// The desktop the named cases start from: one window of another process,
/// whose executable the fake image name resolves to.
fn one_window() -> FakeHost {
    let mut host = FakeHost::new();
    host.top_level(FakeWindow::default());
    host
}

#[test]
fn parity_own_process_window_is_hidden() {
    let mut host = one_window();
    host.set(
        0x100,
        FakeWindow {
            process_id: CURRENT_PROCESS,
            ..FakeWindow::default()
        },
    );
    host.top_level(FakeWindow {
        class: Some(b"Second".to_vec()),
        ..FakeWindow::default()
    });

    compare(&host, "own process window");
}

#[test]
fn parity_uwp_content_child() {
    let mut host = FakeHost::new();
    let frame = host.top_level(FakeWindow {
        class: Some(b"ApplicationFrameWindow".to_vec()),
        title: Some(b"Frame".to_vec()),
        ..FakeWindow::default()
    });
    // The frame belongs to ApplicationFrameHost and the content to the app, so
    // the two process ids differ, as `ms_get_uwp_actual_window()` requires.
    host.child(
        frame,
        FakeWindow {
            class: Some(b"Windows.UI.Core.CoreWindow".to_vec()),
            title: Some(b"Content".to_vec()),
            process_id: THIRD_PROCESS,
            ..FakeWindow::default()
        },
    );
    host.top_level(FakeWindow {
        class: Some(b"After".to_vec()),
        title: Some(b"AfterTitle".to_vec()),
        ..FakeWindow::default()
    });

    compare(&host, "uwp content child");
}

#[test]
fn parity_exe_ending_in_separator() {
    let mut host = FakeHost::new();
    // The last separator is the final byte, so the name C copies out is empty
    // and stays NULL: printed as `(null)`, encoded as nothing.
    host.images.insert(FOREIGN_PROCESS, b"C:\\app\\".to_vec());
    host.top_level(FakeWindow::default());

    compare(&host, "exe ending in a separator");
}

#[test]
fn parity_uwp_frame_without_child() {
    let mut host = FakeHost::new();
    host.top_level(FakeWindow {
        class: Some(b"ApplicationFrameWindow".to_vec()),
        ..FakeWindow::default()
    });

    compare(&host, "uwp frame without child");
}

#[test]
fn parity_window_without_class_or_title() {
    let mut host = FakeHost::new();
    host.top_level(FakeWindow {
        class: None,
        title: None,
        ..FakeWindow::default()
    });
    host.top_level(FakeWindow {
        title: Some(b"Unreadable".to_vec()),
        text_fails: true,
        ..FakeWindow::default()
    });

    compare(&host, "missing class and title");
}

#[test]
fn parity_tool_and_child_windows_are_invalid() {
    let mut host = FakeHost::new();
    host.top_level(FakeWindow {
        ex_style: WS_EX_TOOLWINDOW,
        ..FakeWindow::default()
    });
    host.top_level(FakeWindow {
        style: WS_CHILD,
        ..FakeWindow::default()
    });
    host.top_level(FakeWindow {
        client: (0, 0),
        ..FakeWindow::default()
    });

    compare(&host, "invalid windows");
}

#[test]
fn parity_saved_window_is_inserted() {
    for (items, value, index) in [
        (vec![], &b"Title:Class:exe.exe"[..], 0),
        (vec![&b"Saved"[..]], b"Other:Class:exe.exe", 0),
        (
            vec![&b"Saved"[..], &b"Second"[..]],
            b"Other:Class:exe.exe",
            1,
        ),
        (vec![&b"Title:Class:exe.exe"[..]], b"Title:Class:exe.exe", 0),
        (vec![&b"Saved"[..]], b"", 0),
    ] {
        compare_check(&items, value, index, "saved window");
    }
}
