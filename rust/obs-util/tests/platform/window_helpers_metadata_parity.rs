//! Tier 3 parity: `obs_util::window_helpers_metadata` against the original
//! `window-helpers-metadata.c.h` (oracle/window_helpers_metadata_windows.c),
//! both over the same fake Win32 table.
//!
//! Tier 2 (`test/cmocka/test_window_helpers_metadata.c`) creates real windows,
//! so every window it makes belongs to the test binary: `ms_get_window_exe()`
//! returns false for all of them, and the executable basename, the `unknown`
//! and `OpenProcess` failure paths and a UWP content child owned by another
//! process stay untaken. This file drives the unchanged C unit through the
//! oracle's thread-local fake table -- each window's class, title, process id
//! and child list, and each process's image name, all answered by the fakes,
//! the obfuscated `OpenProcess` lookup included -- and a [`FakeHost`] with the
//! same data through the safe core, and compares the two results exactly. That
//! covers the foreign-process paths Tier 2 cannot reach, and re-runs every
//! other branch (missing window, missing process, `OpenProcess` marked failed,
//! an image name without a backslash, `GetWindowTextW()` and `GetClassNameW()`
//! returning 0) deterministically and without a desktop, so the C and the core
//! must agree on each one.
//!
//! Intentional exclusions:
//! - An image name that ends in a backslash, i.e. an empty basename: C returns
//!   `true` with an empty `dstr` (a NULL array), which its caller cannot tell
//!   from a name C left alone, while the core returns `Some(&[])`. The ABI has
//!   no "empty name" value, so the case is excluded; Tier 1 pins the core.
//! - A process that `OpenProcess()` opens but whose `GetProcessImageFileNameW()`
//!   returns 0: the fake only opens a process that has an image, and both
//!   failures write `unknown` anyway (Tier 1 pins the core's `None`).
//! - The FFI shims of the five Win32-backed exports: they call real Win32, so
//!   only `ms_build_window_strings()` (pure) is compared shim-to-oracle here.
//!   The other five are compared oracle-to-core.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr;

use obs_c_oracle::window_helpers_metadata as oracle;
use obs_util::ffi::bmem::bfree;
use obs_util::ffi::dstr::dstr;
use obs_util::ffi::window_helpers_metadata as shim;
use obs_util::ffi::window_match::ms_window_match_encode;
use obs_util::window_helpers_metadata::{self as core, Host, SavedFields};
use proptest::prelude::*;

/// This process, as the fake `GetCurrentProcessId()` reports it.
const CURRENT_PROCESS: u32 = 100;
/// A window, one of its children, and a second window.
const PARENT: usize = 0x100;
const CHILD: usize = 0x101;
const SECOND: usize = 0x102;
/// A window whose class name is empty, which `GetClassNameW()` reports as 0.
const NO_CLASS: usize = 0x1fe;
/// A handle that no check adds to the table.
const MISSING: usize = 0x1ff;

/// One fake window: what the class, title, process id and child-list calls
/// answer for it.
#[derive(Debug, Default, Clone)]
struct FakeWindow {
    process_id: u32,
    class: Vec<u8>,
    title: Vec<u8>,
    /// `GetWindowTextW()` returns 0 while the length stays non-zero.
    text_fails: bool,
    children: Vec<usize>,
}

/// The same table on the Rust side: the [`Host`] the core reads, and the source
/// [`FakeHost::apply`] fills the oracle's table from.
#[derive(Debug, Default, Clone)]
struct FakeHost {
    current_process: u32,
    windows: BTreeMap<usize, FakeWindow>,
    images: BTreeMap<u32, Vec<u8>>,
    open_fails: BTreeSet<u32>,
}

impl FakeHost {
    /// An empty table, with this process as [`CURRENT_PROCESS`].
    fn new() -> Self {
        Self {
            current_process: CURRENT_PROCESS,
            ..Self::default()
        }
    }

    fn add_window(&mut self, hwnd: usize, process_id: u32, class: &[u8], title: &[u8]) {
        self.windows.insert(
            hwnd,
            FakeWindow {
                process_id,
                class: class.to_vec(),
                title: title.to_vec(),
                ..FakeWindow::default()
            },
        );
    }

    fn fail_text(&mut self, hwnd: usize) {
        if let Some(window) = self.windows.get_mut(&hwnd) {
            window.text_fails = true;
        }
    }

    fn set_children(&mut self, hwnd: usize, children: &[usize]) {
        if let Some(window) = self.windows.get_mut(&hwnd) {
            window.children = children.to_vec();
        }
    }

    fn set_image(&mut self, process_id: u32, image: &[u8]) {
        self.images.insert(process_id, image.to_vec());
    }

    fn fail_open(&mut self, process_id: u32) {
        self.open_fails.insert(process_id);
    }

    /// Fills the oracle's thread-local table with this host's data, after
    /// clearing it: every check starts from the same table on both sides.
    fn apply(&self) {
        // SAFETY: the fake table belongs to this thread, and every setter
        // copies its strings into fixed arrays.
        unsafe {
            oracle::oracle_fake_reset();
            oracle::oracle_fake_set_current_process_id(self.current_process);
        }

        for (&hwnd, window) in &self.windows {
            let class = wide(&window.class);
            let title = wide(&window.title);
            // SAFETY: `hwnd` is a fake handle; `class` and `title` are
            // NUL-terminated and outlive the call.
            let added = unsafe {
                oracle::oracle_fake_add_window(
                    handle(hwnd),
                    window.process_id,
                    class.as_ptr(),
                    title.as_ptr(),
                )
            };
            assert!(added, "window {hwnd:#x} fits the fake table");

            if window.text_fails {
                // SAFETY: `hwnd` is a fake handle.
                let failed =
                    unsafe { oracle::oracle_fake_set_window_text_fails(handle(hwnd), true) };
                assert!(failed, "window {hwnd:#x} is in the fake table");
            }

            let children: Vec<*mut c_void> = window.children.iter().copied().map(handle).collect();
            // SAFETY: `hwnd` is a fake handle and `children` holds fake handles.
            let set = unsafe {
                oracle::oracle_fake_set_children(handle(hwnd), children.as_ptr(), children.len())
            };
            assert!(set, "the children of {hwnd:#x} fit the fake table");
        }

        for (&process_id, image) in &self.images {
            let image = wide(image);
            // SAFETY: `image` is NUL-terminated and outlives the call.
            let set = unsafe { oracle::oracle_fake_set_process_image(process_id, image.as_ptr()) };
            assert!(set, "the image of process {process_id} fits the fake table");
        }

        for &process_id in &self.open_fails {
            // SAFETY: a plain write to this thread's table.
            let failed = unsafe { oracle::oracle_fake_fail_open_process(process_id, true) };
            assert!(failed, "process {process_id} fits the fake table");
        }
    }
}

impl Host for FakeHost {
    type Handle = usize;

    fn class_name(&self, window: Self::Handle) -> Option<Vec<u8>> {
        let class = self.windows.get(&window)?.class.clone();
        // An empty class name is GetClassNameW() returning 0.
        (!class.is_empty()).then_some(class)
    }

    fn text_length(&self, window: Self::Handle) -> usize {
        self.windows
            .get(&window)
            .map_or(0, |window| window.title.len())
    }

    fn window_text(&self, window: Self::Handle, len: usize) -> Option<Vec<u8>> {
        let window = self.windows.get(&window)?;
        if window.text_fails {
            return None;
        }
        let copied = window.title.len().min(len);
        (copied > 0).then(|| window.title[..copied].to_vec())
    }

    fn thread_process_id(&self, window: Self::Handle) -> u32 {
        self.windows
            .get(&window)
            .map_or(0, |window| window.process_id)
    }

    fn current_process_id(&self) -> u32 {
        self.current_process
    }

    fn process_image_name(&self, process_id: u32) -> Option<Vec<u8>> {
        if self.open_fails.contains(&process_id) {
            return None;
        }
        self.images.get(&process_id).cloned()
    }

    fn find_window_ex(
        &self,
        parent: Self::Handle,
        after: Option<Self::Handle>,
    ) -> Option<Self::Handle> {
        let window = self.windows.get(&parent)?;
        let index = match after {
            None => 0,
            Some(after) => window
                .children
                .iter()
                .position(|&child| child == after)?
                .checked_add(1)?,
        };
        window.children.get(index).copied()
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

/// The `len` an oracle dstr keeps when the call left it alone: a written dstr
/// always ends with a different length.
const UNTOUCHED_LEN: usize = 0x5EED;

/// An oracle dstr with no array and the untouched sentinel. C may leave it
/// exactly so, and a write reallocates from a NULL array.
fn untouched_dstr() -> dstr {
    dstr {
        array: ptr::null_mut(),
        len: UNTOUCHED_LEN,
        capacity: 0,
    }
}

/// The bytes of the oracle's dstr (`None` for a NULL array) and whether the
/// call left the sentinel alone; frees the array, as C's caller does.
fn take_dstr(d: &mut dstr) -> (Option<Vec<u8>>, bool) {
    let untouched = d.array.is_null() && d.len == UNTOUCHED_LEN && d.capacity == 0;
    let bytes = if d.array.is_null() {
        None
    } else {
        // SAFETY: a non-NULL array is the oracle's block of `len` bytes plus
        // the NUL `dstr_from_wcs()` or `dstr_copy()` wrote.
        Some(unsafe { std::slice::from_raw_parts(d.array.cast::<u8>(), d.len) }.to_vec())
    };
    if !d.array.is_null() {
        // SAFETY: the block came from the Rust `bmalloc`/`brealloc` shims the
        // oracle's dstr calls resolve to, and nothing else owns it.
        unsafe { bfree(d.array.cast()) };
    }
    *d = dstr {
        array: ptr::null_mut(),
        len: 0,
        capacity: 0,
    };
    (bytes, untouched)
}

/// `ms_get_window_title()` on both sides: the oracle's dstr against the core's
/// `Option`, and that a `None` left the dstr untouched.
fn check_title(fake: &FakeHost, window: usize) -> Option<Vec<u8>> {
    fake.apply();
    let want = core::window_title(fake, window);

    let mut name = untouched_dstr();
    // SAFETY: `name` is a valid dstr and `window` is a fake handle.
    unsafe { oracle::oracle_ms_get_window_title(ptr::from_mut(&mut name).cast(), handle(window)) };

    let (bytes, untouched) = take_dstr(&mut name);
    assert_eq!(bytes, want, "title of {window:#x}");
    assert_eq!(untouched, want.is_none(), "title of {window:#x} writes");
    want
}

/// `ms_get_window_class()` on both sides.
fn check_class(fake: &FakeHost, window: usize) -> Option<Vec<u8>> {
    fake.apply();
    let want = core::window_class(fake, window);

    let mut name = untouched_dstr();
    // SAFETY: `name` is a valid dstr and `window` is a fake handle.
    unsafe { oracle::oracle_ms_get_window_class(ptr::from_mut(&mut name).cast(), handle(window)) };

    let (bytes, untouched) = take_dstr(&mut name);
    assert_eq!(bytes, want, "class of {window:#x}");
    assert_eq!(untouched, want.is_none(), "class of {window:#x} writes");
    want
}

/// `ms_get_window_exe()` on both sides: the return, the dstr, and that the
/// own-process case leaves the dstr untouched.
fn check_exe(fake: &FakeHost, window: usize) -> Option<Vec<u8>> {
    fake.apply();
    let want = core::window_exe(fake, window);

    let mut name = untouched_dstr();
    // SAFETY: `name` is a valid dstr and `window` is a fake handle.
    let got = unsafe {
        oracle::oracle_ms_get_window_exe(ptr::from_mut(&mut name).cast(), handle(window))
    };

    let (bytes, untouched) = take_dstr(&mut name);
    assert_eq!(got, want.is_some(), "exe of {window:#x} returns");
    assert_eq!(bytes, want, "exe of {window:#x}");
    assert_eq!(untouched, want.is_none(), "exe of {window:#x} writes");
    want
}

/// `ms_is_uwp_window()` on both sides.
fn check_is_uwp(fake: &FakeHost, window: usize) -> bool {
    fake.apply();
    let want = core::is_uwp_window(fake, window);
    // SAFETY: `window` is a fake handle.
    let got = unsafe { oracle::oracle_ms_is_uwp_window(handle(window)) };
    assert_eq!(got, want, "is_uwp_window({window:#x})");
    want
}

/// `ms_get_uwp_actual_window()` on both sides.
fn check_actual(fake: &FakeHost, parent: usize) -> Option<usize> {
    fake.apply();
    let want = core::uwp_actual_window(fake, parent);
    // SAFETY: `parent` is a fake handle.
    let got = unsafe { oracle::oracle_ms_get_uwp_actual_window(handle(parent)) };
    let got = (!got.is_null()).then(|| got.addr());
    assert_eq!(got, want, "uwp_actual_window({parent:#x})");
    want
}

/// One `ms_build_window_strings()` output: `None` for NULL, else its bytes,
/// freed with `bfree` as C's caller does.
fn take_c_string(out: &mut *mut c_char) -> Option<Vec<u8>> {
    let string = std::mem::replace(out, ptr::null_mut());
    if string.is_null() {
        return None;
    }
    // SAFETY: the function stores a NUL-terminated `bmalloc` block.
    let bytes = unsafe { CStr::from_ptr(string) }.to_bytes().to_vec();
    // SAFETY: the block came from the Rust `bmalloc` shim.
    unsafe { bfree(string.cast()) };
    Some(bytes)
}

/// Oracle, shim and core agree on the three fields of `saved` (NULL for
/// `None`); returns the core's fields.
fn check_build_strings(saved: Option<&[u8]>) -> SavedFields {
    let input = saved.map(|s| CString::new(s).expect("no NUL in a saved string"));
    let input = input.as_ref().map_or(ptr::null(), |s| s.as_ptr());

    let mut class = ptr::null_mut();
    let mut title = ptr::null_mut();
    let mut exe = ptr::null_mut();
    // SAFETY: `input` is NULL or a C string, and each out-pointer is a
    // writable `char *`.
    unsafe { oracle::oracle_ms_build_window_strings(input, &mut class, &mut title, &mut exe) };
    let from_c = SavedFields {
        class: take_c_string(&mut class),
        title: take_c_string(&mut title),
        exe: take_c_string(&mut exe),
    };

    let mut class = ptr::null_mut();
    let mut title = ptr::null_mut();
    let mut exe = ptr::null_mut();
    // SAFETY: as above, for the Rust shim's own copy of the function.
    unsafe { shim::ms_build_window_strings(input, &mut class, &mut title, &mut exe) };
    let from_shim = SavedFields {
        class: take_c_string(&mut class),
        title: take_c_string(&mut title),
        exe: take_c_string(&mut exe),
    };

    let want = core::build_window_strings(saved);
    assert_eq!(from_c, want, "oracle build_window_strings({saved:?})");
    assert_eq!(from_shim, want, "shim build_window_strings({saved:?})");
    want
}

/// The three fields in [`SavedFields`] order, class first.
fn saved(class: Option<&[u8]>, title: Option<&[u8]>, exe: Option<&[u8]>) -> SavedFields {
    SavedFields {
        class: class.map(<[u8]>::to_vec),
        title: title.map(<[u8]>::to_vec),
        exe: exe.map(<[u8]>::to_vec),
    }
}

/// `title:class:exe` from three optional fields, as the window list saves it.
fn join_fields(fields: [Option<&[u8]>; 3]) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, field) in fields.iter().enumerate() {
        if i > 0 {
            out.push(b':');
        }
        out.extend_from_slice(field.unwrap_or_default());
    }
    out
}

// ---- ms_build_window_strings ----

#[test]
fn parity_build_strings_null_and_empty() {
    assert_eq!(check_build_strings(None), SavedFields::default());
    assert_eq!(check_build_strings(Some(b"")), SavedFields::default());
    assert_eq!(check_build_strings(Some(b"::")), SavedFields::default());
}

#[test]
fn parity_build_strings_fields() {
    assert_eq!(
        check_build_strings(Some(b"title:class:exe")),
        saved(Some(b"class"), Some(b"title"), Some(b"exe"))
    );
    // Fewer than three fields leaves every output NULL.
    assert_eq!(
        check_build_strings(Some(b"title:class")),
        SavedFields::default()
    );
    assert_eq!(check_build_strings(Some(b"title")), SavedFields::default());
    // The third field ends at the next colon; later fields are ignored.
    assert_eq!(
        check_build_strings(Some(b"title:class:exe:extra")),
        saved(Some(b"class"), Some(b"title"), Some(b"exe"))
    );
}

#[test]
fn parity_build_strings_empty_fields() {
    for mask in 0..8u8 {
        let fields = [
            (mask & 1 != 0).then_some(&b"T"[..]),
            (mask & 2 != 0).then_some(&b"C"[..]),
            (mask & 4 != 0).then_some(&b"E"[..]),
        ];
        let joined = join_fields(fields);
        assert_eq!(
            check_build_strings(Some(joined.as_slice())),
            saved(fields[1], fields[0], fields[2]),
            "{joined:?}"
        );
    }
}

#[test]
fn parity_build_strings_escapes() {
    for s in [
        &b"#22#3A#23#41"[..],
        b"#22:#3A:#23",
        b"a#22b:c#3Ad:e",
        b"#2:#3:#A",
        b"#",
        b"#22#22:#3A#3A:#23#23",
        b"title#3A:x:y",
        b"##:#::#",
    ] {
        check_build_strings(Some(s));
    }
}

/// Every string up to three bytes over the bytes the codec looks at.
#[test]
fn parity_build_strings_escape_grid() {
    fn walk(alphabet: &[u8], depth: usize, prefix: &mut Vec<u8>) {
        check_build_strings(Some(prefix.as_slice()));
        if depth == 0 {
            return;
        }
        for &byte in alphabet {
            prefix.push(byte);
            walk(alphabet, depth - 1, prefix);
            prefix.pop();
        }
    }

    walk(b"#:23A", 3, &mut Vec::new());
}

#[test]
fn parity_build_strings_failure_clears_outputs() {
    let short = CString::new("title:class").expect("no NUL");
    let sentinel = handle(1).cast::<c_char>();

    // Every output starts at a sentinel: C writes NULL before it splits.
    for input in [ptr::null(), short.as_ptr()] {
        let mut class = sentinel;
        let mut title = sentinel;
        let mut exe = sentinel;
        // SAFETY: NULL or a C string, and the out-pointers are writable.
        unsafe { oracle::oracle_ms_build_window_strings(input, &mut class, &mut title, &mut exe) };
        assert_eq!(
            [class, title, exe],
            [ptr::null_mut(); 3],
            "oracle {input:?}"
        );

        let mut class = sentinel;
        let mut title = sentinel;
        let mut exe = sentinel;
        // SAFETY: as above, for the Rust shim.
        unsafe { shim::ms_build_window_strings(input, &mut class, &mut title, &mut exe) };
        assert_eq!([class, title, exe], [ptr::null_mut(); 3], "shim {input:?}");
    }
}

// ---- ms_get_window_title ----

#[test]
fn parity_title_absent() {
    let mut fake = FakeHost::new();
    fake.add_window(PARENT, 200, b"Notepad", b"");
    assert_eq!(check_title(&fake, PARENT), None);
    assert_eq!(check_title(&fake, MISSING), None);
}

#[test]
fn parity_title_short() {
    let mut fake = FakeHost::new();
    fake.add_window(PARENT, 200, b"Notepad", b"Untitled - Notepad");
    assert_eq!(
        check_title(&fake, PARENT).as_deref(),
        Some(&b"Untitled - Notepad"[..])
    );
}

#[test]
fn parity_title_1024_stack_buffer() {
    let mut fake = FakeHost::new();
    let title = vec![b'a'; 1024];
    fake.add_window(PARENT, 200, b"Notepad", &title);
    assert_eq!(check_title(&fake, PARENT), Some(title));
}

#[test]
fn parity_title_1025_heap_buffer() {
    let mut fake = FakeHost::new();
    let title = vec![b'b'; 1025];
    fake.add_window(PARENT, 200, b"Notepad", &title);
    assert_eq!(check_title(&fake, PARENT), Some(title));
}

#[test]
fn parity_title_get_window_text_fails() {
    let mut fake = FakeHost::new();
    fake.add_window(PARENT, 200, b"Notepad", b"Untitled - Notepad");
    fake.fail_text(PARENT);
    assert_eq!(check_title(&fake, PARENT), None);
}

#[test]
fn parity_title_wide() {
    let mut fake = FakeHost::new();
    // A Latin-1 letter and a surrogate pair: dstr_from_wcs() and the host's
    // wchar_to_utf8() must agree byte for byte.
    fake.add_window(PARENT, 200, b"Notepad", "título 🎬".as_bytes());
    assert_eq!(
        check_title(&fake, PARENT).as_deref(),
        Some("título 🎬".as_bytes())
    );
}

// ---- ms_get_window_class ----

#[test]
fn parity_class_present_absent_and_missing() {
    let mut fake = FakeHost::new();
    fake.add_window(PARENT, 200, b"Notepad", b"");
    fake.add_window(NO_CLASS, 200, b"", b"");
    assert_eq!(check_class(&fake, PARENT).as_deref(), Some(&b"Notepad"[..]));
    // An empty class name is GetClassNameW() returning 0.
    assert_eq!(check_class(&fake, NO_CLASS), None);
    assert_eq!(check_class(&fake, MISSING), None);
}

#[test]
fn parity_class_wide() {
    let mut fake = FakeHost::new();
    fake.add_window(PARENT, 200, "Fenêtre".as_bytes(), b"");
    assert_eq!(
        check_class(&fake, PARENT).as_deref(),
        Some("Fenêtre".as_bytes())
    );
}

// ---- ms_get_window_exe ----

#[test]
fn parity_exe_own_process() {
    let mut fake = FakeHost::new();
    fake.add_window(PARENT, CURRENT_PROCESS, b"Notepad", b"");
    assert_eq!(check_exe(&fake, PARENT), None);
}

#[test]
fn parity_exe_missing_process_and_window() {
    let mut fake = FakeHost::new();
    fake.add_window(PARENT, 200, b"Notepad", b"");
    // 200 has no image name, so OpenProcess() returns NULL.
    assert_eq!(check_exe(&fake, PARENT).as_deref(), Some(&b"unknown"[..]));
    // A window that was never added reports process id 0.
    assert_eq!(check_exe(&fake, MISSING).as_deref(), Some(&b"unknown"[..]));
}

#[test]
fn parity_exe_image_without_backslash() {
    let mut fake = FakeHost::new();
    fake.add_window(PARENT, 200, b"Notepad", b"");
    fake.set_image(200, b"notepad.exe");
    assert_eq!(check_exe(&fake, PARENT).as_deref(), Some(&b"unknown"[..]));
}

#[test]
fn parity_exe_basename() {
    let mut fake = FakeHost::new();
    fake.add_window(PARENT, 200, b"Notepad", b"");
    fake.set_image(200, b"\\Device\\HarddiskVolume1\\Windows\\explorer.exe");
    assert_eq!(
        check_exe(&fake, PARENT).as_deref(),
        Some(&b"explorer.exe"[..])
    );
    // The unit reached OpenProcess() through the obfuscated lookup: the fake
    // counted exactly the one call.
    // SAFETY: a plain read of this thread's table.
    assert_eq!(unsafe { oracle::oracle_fake_open_process_calls() }, 1);
}

#[test]
fn parity_exe_open_process_failure() {
    let mut fake = FakeHost::new();
    fake.add_window(PARENT, 200, b"Notepad", b"");
    fake.set_image(200, b"\\Device\\HarddiskVolume1\\Windows\\explorer.exe");
    fake.fail_open(200);
    assert_eq!(check_exe(&fake, PARENT).as_deref(), Some(&b"unknown"[..]));
    // SAFETY: a plain read of this thread's table.
    assert_eq!(unsafe { oracle::oracle_fake_open_process_calls() }, 1);
}

// ---- ms_is_uwp_window ----

#[test]
fn parity_is_uwp_window_classes() {
    let mut fake = FakeHost::new();
    fake.add_window(PARENT, 200, b"ApplicationFrameWindow", b"");
    fake.add_window(CHILD, 200, b"WinUIDesktopWin32WindowClass", b"");
    fake.add_window(SECOND, 200, b"Notepad", b"");
    fake.add_window(NO_CLASS, 200, b"", b"");

    assert!(check_is_uwp(&fake, PARENT));
    assert!(check_is_uwp(&fake, CHILD));
    assert!(!check_is_uwp(&fake, SECOND));
    // GetClassNameW() returning 0 is not a UWP window.
    assert!(!check_is_uwp(&fake, NO_CLASS));
    assert!(!check_is_uwp(&fake, MISSING));
}

// ---- ms_get_uwp_actual_window ----

#[test]
fn parity_uwp_actual_no_child() {
    let mut fake = FakeHost::new();
    fake.add_window(PARENT, 200, b"ApplicationFrameWindow", b"");
    assert_eq!(check_actual(&fake, PARENT), None);
    assert_eq!(check_actual(&fake, MISSING), None);
}

#[test]
fn parity_uwp_actual_children_same_process() {
    let mut fake = FakeHost::new();
    fake.add_window(PARENT, 200, b"ApplicationFrameWindow", b"");
    fake.add_window(CHILD, 200, b"Windows.UI.Core.CoreWindow", b"");
    fake.add_window(SECOND, 200, b"Windows.UI.Core.CoreWindow", b"");
    fake.set_children(PARENT, &[CHILD, SECOND]);
    assert_eq!(check_actual(&fake, PARENT), None);
}

#[test]
fn parity_uwp_actual_second_child_foreign() {
    let mut fake = FakeHost::new();
    fake.add_window(PARENT, 200, b"ApplicationFrameWindow", b"");
    fake.add_window(CHILD, 200, b"Windows.UI.Core.CoreWindow", b"");
    fake.add_window(SECOND, 300, b"Windows.UI.Core.CoreWindow", b"");
    fake.set_children(PARENT, &[CHILD, SECOND]);
    assert_eq!(check_actual(&fake, PARENT), Some(SECOND));
}

#[test]
fn parity_uwp_actual_first_child_foreign() {
    let mut fake = FakeHost::new();
    fake.add_window(PARENT, 200, b"ApplicationFrameWindow", b"");
    fake.add_window(CHILD, 300, b"Windows.UI.Core.CoreWindow", b"");
    fake.add_window(SECOND, 200, b"Windows.UI.Core.CoreWindow", b"");
    fake.set_children(PARENT, &[CHILD, SECOND]);
    assert_eq!(check_actual(&fake, PARENT), Some(CHILD));
}

// ---- proptests ----

/// A string rich in the bytes the codec looks at, with any other byte but NUL.
fn saved_string() -> impl Strategy<Value = Vec<u8>> {
    proptest::collection::vec(
        prop_oneof![
            4 => proptest::sample::select(b"#:23A".to_vec()),
            1 => 1u8..=u8::MAX,
        ],
        0..30,
    )
}

/// Three arbitrary non-NUL byte strings, escaped and joined as the window list
/// saves them: `build_window_strings()` gives each one back.
fn saved_round_trip(parts: [&[u8]; 3]) {
    let mut joined = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            joined.push(b':');
        }
        let part = CString::new(*part).expect("no NUL in a generated part");
        // SAFETY: a C string, measured with a NULL buffer.
        let need = unsafe { ms_window_match_encode(part.as_ptr(), ptr::null_mut(), 0) };
        let mut buf = vec![0u8; need + 1];
        // SAFETY: `buf` holds `need + 1` writable bytes.
        let got =
            unsafe { ms_window_match_encode(part.as_ptr(), buf.as_mut_ptr().cast(), need + 1) };
        assert_eq!(got, need);
        joined.extend_from_slice(&buf[..need]);
    }

    let fields = check_build_strings(Some(joined.as_slice()));
    let want = saved(
        (!parts[1].is_empty()).then_some(parts[1]),
        (!parts[0].is_empty()).then_some(parts[0]),
        (!parts[2].is_empty()).then_some(parts[2]),
    );
    assert_eq!(fields, want, "{joined:?}");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(256)))]

    /// Arbitrary saved strings: the oracle, the shim and the core decode them
    /// alike.
    #[test]
    fn parity_prop_build_strings(saved in saved_string()) {
        check_build_strings(Some(saved.as_slice()));
    }

    /// The window list's encode-then-build round trip for arbitrary bytes.
    #[test]
    fn parity_prop_build_strings_round_trip(
        title in proptest::collection::vec(1u8..=u8::MAX, 0..30),
        class in proptest::collection::vec(1u8..=u8::MAX, 0..30),
        exe in proptest::collection::vec(1u8..=u8::MAX, 0..30),
    ) {
        saved_round_trip([title.as_slice(), class.as_slice(), exe.as_slice()]);
    }
}
