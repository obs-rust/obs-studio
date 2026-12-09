//! Tier 3: `obs_load_core_modules` and `find_core_module` against the
//! original C (#6356), on the recording fixture of
//! `oracle/module_load_core.c`.
//!
//! Loading: every cached flag before the call × up to three calls × each
//! call's failure count (none, one, several) × with and without failed names;
//! the trace (platform walk with `load_all_callback` and a zeroed
//! accumulator, the host extension never asked, the accumulator released
//! once), each return and the cached flag after must match.
//!
//! Finding: core and other module types (every enum value and outside it),
//! a binary that exists and one that does not, with the extension and
//! without, data paths with and without `%module%`, NULL data, a NULL
//! callback for a type that is not core (the original calls a NULL callback
//! for a found core module, which no platform loader passes); the return, the name written back (as an offset into the
//! caller's binary), the info left otherwise untouched, the callback's
//! strings and type, and the warning must match.

use core::ffi::{CStr, c_char, c_int, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard};

use obs_core::ffi::module_load_core::{
    Blog, Calls, find_core_module_with, obs_load_core_modules, obs_runtime_module_info,
};
use obs_core::ffi::module_paths::obs_find_module_callback2_t;
use proptest::prelude::*;

const RUNS: usize = 3;
const TEXT: usize = 256;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LoadResult {
    ret: [u8; RUNS],
    loaded_after: u8,
    trace: [c_char; 64],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FindResult {
    ret: u8,
    name_null: u8,
    paths_intact: u8,
    type_intact: u8,
    name_offset: usize,
    callbacks: u32,
    logs: u32,
    log_level: c_int,
    cb_type: c_int,
    cb_bin: [c_char; TEXT],
    cb_data: [c_char; TEXT],
    cb_name: [c_char; TEXT],
    log: [c_char; TEXT],
}

type LoadFn = unsafe extern "C" fn() -> bool;
type FindFn = unsafe extern "C" fn(
    *mut obs_runtime_module_info,
    obs_find_module_callback2_t,
    *mut c_void,
) -> bool;

unsafe extern "C" {
    fn oracle_module_load_core_load_run(
        candidate: Option<LoadFn>,
        loaded_before: u8,
        runs: usize,
        fail_counts: *const usize,
        fail_text: *const c_char,
        out: *mut LoadResult,
    ) -> bool;
    fn oracle_module_load_core_find_run(
        candidate: Option<FindFn>,
        binary: *const c_char,
        data: *const c_char,
        module_type: c_int,
        null_callback: u8,
        out: *mut FindResult,
    ) -> bool;
    fn oracle_module_load_core_info_layout(index: usize) -> usize;
    fn oracle_module_load_core_blog(level: c_int, format: *const c_char, ...);
}

enum Recorder {}

impl Calls for Recorder {
    fn blog() -> Blog {
        oracle_module_load_core_blog
    }
}

unsafe extern "C" fn rust_find(
    info: *mut obs_runtime_module_info,
    callback: obs_find_module_callback2_t,
    data: *mut c_void,
) -> bool {
    // SAFETY: the fixture passes a live info and its own callback.
    unsafe { find_core_module_with::<Recorder>(info, callback, data) }
}

fn lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn load(
    candidate: Option<LoadFn>,
    loaded_before: bool,
    fail_counts: &[usize],
    fail_text: Option<&CStr>,
) -> LoadResult {
    // SAFETY: plain data; the fixture overwrites every byte it reports.
    let mut out: LoadResult = unsafe { core::mem::zeroed() };
    // SAFETY: valid counts for `runs` calls, NULL or NUL-terminated text.
    let ok = unsafe {
        oracle_module_load_core_load_run(
            candidate,
            u8::from(loaded_before),
            fail_counts.len(),
            fail_counts.as_ptr(),
            fail_text.map_or(core::ptr::null(), CStr::as_ptr),
            &raw mut out,
        )
    };
    assert!(ok, "load fixture refused {fail_counts:?}");
    out
}

fn trace(result: &LoadResult) -> String {
    // SAFETY: the fixture NUL-terminates the trace.
    unsafe { CStr::from_ptr(result.trace.as_ptr()) }
        .to_string_lossy()
        .into_owned()
}

fn load_both(loaded_before: bool, fail_counts: &[usize], fail_text: Option<&CStr>) -> LoadResult {
    let _guard = lock();
    let original = load(None, loaded_before, fail_counts, fail_text);
    let rust = load(
        Some(obs_load_core_modules),
        loaded_before,
        fail_counts,
        fail_text,
    );
    assert_eq!(
        (trace(&original), original.ret, original.loaded_after),
        (trace(&rust), rust.ret, rust.loaded_after),
        "loaded before {loaded_before}, fail counts {fail_counts:?}, text {fail_text:?}"
    );
    original
}

#[test]
fn original_load_characterization() {
    let first = load_both(false, &[0, 0], None);
    assert_eq!(trace(&first), "LCF/");
    assert_eq!(
        (first.ret[..2].to_vec(), first.loaded_after),
        (vec![1, 1], 1)
    );
    let retry = load_both(false, &[2, 0, 0], Some(c"a;b;"));
    assert_eq!(trace(&retry), "LCF/LCF/");
    assert_eq!((retry.ret, retry.loaded_after), ([0, 1, 1], 1));
    let cached = load_both(true, &[5], None);
    assert_eq!(
        (trace(&cached), cached.ret[0], cached.loaded_after),
        (String::new(), 1, 1)
    );
}

#[test]
fn load_matches_original_c() {
    let texts = [None, Some(c"obs-ffmpeg;"), Some(c"a;b;c;")];
    let counts = [0, 1, 2, 7, usize::MAX];
    for loaded_before in [false, true] {
        for text in texts {
            for &a in &counts {
                load_both(loaded_before, &[a], text);
                for &b in &counts {
                    load_both(loaded_before, &[a, b], text);
                    for &c in &counts {
                        load_both(loaded_before, &[a, b, c], text);
                    }
                }
            }
        }
    }
}

fn find(
    candidate: Option<FindFn>,
    binary: Option<&CStr>,
    data: Option<&CStr>,
    module_type: c_int,
    null_callback: bool,
) -> FindResult {
    // SAFETY: plain data; the fixture overwrites every byte it reports.
    let mut out: FindResult = unsafe { core::mem::zeroed() };
    // SAFETY: NULL or NUL-terminated strings live for the call.
    let ok = unsafe {
        oracle_module_load_core_find_run(
            candidate,
            binary.map_or(core::ptr::null(), CStr::as_ptr),
            data.map_or(core::ptr::null(), CStr::as_ptr),
            module_type,
            u8::from(null_callback),
            &raw mut out,
        )
    };
    assert!(ok);
    out
}

fn find_both(
    binary: &CStr,
    data: Option<&CStr>,
    module_type: c_int,
    null_callback: bool,
) -> FindResult {
    let _guard = lock();
    let original = find(None, Some(binary), data, module_type, null_callback);
    let rust = find(
        Some(rust_find),
        Some(binary),
        data,
        module_type,
        null_callback,
    );
    assert_eq!(
        original, rust,
        "binary {binary:?}, data {data:?}, type {module_type}, null callback {null_callback}"
    );
    original
}

fn text(bytes: &[c_char]) -> String {
    // SAFETY: the fixture NUL-terminates every text field.
    unsafe { CStr::from_ptr(bytes.as_ptr()) }
        .to_string_lossy()
        .into_owned()
}

struct Tree {
    dir: tempfile::TempDir,
}

impl Tree {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("bin")).unwrap();
        std::fs::create_dir_all(dir.path().join("data/obs-ffmpeg")).unwrap();
        std::fs::write(dir.path().join("bin/obs-ffmpeg.so"), b"").unwrap();
        std::fs::write(dir.path().join("bin/no-ext"), b"").unwrap();
        Self { dir }
    }
    fn path(&self, rest: &str) -> CString {
        let base = self.dir.path().to_str().unwrap().replace('\\', "/");
        CString::new(format!("{base}/{rest}")).unwrap()
    }
}

#[test]
fn original_find_characterization() {
    let tree = Tree::new();
    let binary = tree.path("bin/obs-ffmpeg");
    let data = tree.path("data/obs-ffmpeg");
    let found = find_both(&binary, Some(&data), 1, false);
    assert_eq!((found.ret, found.callbacks, found.logs), (1, 1, 0));
    assert_eq!(text(&found.cb_name), "obs-ffmpeg");
    assert_eq!(
        text(&found.cb_bin),
        format!("{}.so", binary.to_str().unwrap())
    );
    assert_eq!(found.cb_type, 1);
    assert_eq!(
        found.name_offset,
        binary.to_bytes().len() - "obs-ffmpeg".len()
    );

    for module_type in [0, 2, 3] {
        let refused = find_both(&binary, Some(&data), module_type, false);
        assert_eq!((refused.ret, refused.callbacks, refused.logs), (0, 0, 1));
        assert_eq!(refused.log_level, 200);
        assert_eq!(
            text(&refused.log),
            "Module obs-ffmpeg is not a core module, and must be loaded with the plugin loader."
        );
        assert_eq!(
            refused.name_offset, found.name_offset,
            "named before refusing"
        );
        assert_eq!((refused.paths_intact, refused.type_intact), (1, 1));
    }

    let missing = find_both(&tree.path("bin/obs-missing"), Some(&data), 1, false);
    assert_eq!((missing.ret, missing.callbacks, missing.logs), (0, 0, 0));
}

#[test]
fn find_matches_original_c() {
    let tree = Tree::new();
    let binaries = [
        tree.path("bin/obs-ffmpeg"),
        tree.path("bin/no-ext"),
        tree.path("bin/obs-missing"),
        tree.path("bin/"),
        CString::new("obs-ffmpeg").unwrap(),
        CString::new("").unwrap(),
    ];
    let datas = [
        Some(tree.path("data/obs-ffmpeg")),
        Some(tree.path("data/%module%")),
        Some(tree.path("data/%module%/")),
        Some(tree.path("missing")),
        None,
    ];
    for binary in &binaries {
        for data in &datas {
            for module_type in [0, 1, 2, 3, 4, -1, c_int::MAX] {
                for null_callback in [false, true] {
                    if null_callback && module_type == 1 {
                        // The original calls a NULL callback for a found
                        // core module (module_names' intentional difference).
                        continue;
                    }
                    find_both(binary, data.as_deref(), module_type, null_callback);
                }
            }
        }
    }
}

#[test]
fn info_mirror_matches_the_c_layout() {
    // SAFETY: takes an index, returns a size.
    let c = |i| unsafe { oracle_module_load_core_info_layout(i) };
    assert_eq!(c(0), size_of::<obs_runtime_module_info>());
    assert_eq!(c(1), align_of::<obs_runtime_module_info>());
    assert_eq!(
        c(2),
        core::mem::offset_of!(obs_runtime_module_info, path_info.binary)
    );
    assert_eq!(
        c(3),
        core::mem::offset_of!(obs_runtime_module_info, path_info.data)
    );
    assert_eq!(
        c(4),
        core::mem::offset_of!(obs_runtime_module_info, module_type)
    );
    assert_eq!(c(5), core::mem::offset_of!(obs_runtime_module_info, name));
    assert_eq!(c(6), size_of::<c_int>());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn arbitrary_loads_match_original_c(
        loaded_before: bool,
        counts in prop::collection::vec(0usize..4, 1..=RUNS),
        named: bool,
    ) {
        load_both(loaded_before, &counts, named.then_some(c"x;y;"));
    }

    #[test]
    fn arbitrary_finds_match_original_c(
        name in "[a-z%/.-]{0,12}",
        data in prop::option::of("[a-z%/.-]{0,12}"),
        module_type: c_int,
        null_callback: bool,
    ) {
        let tree = Tree::new();
        let binary = tree.path(&format!("bin/{name}"));
        let data = data.map(|d| tree.path(&d));
        find_both(&binary, data.as_deref(), module_type, null_callback && module_type != 1);
    }
}
