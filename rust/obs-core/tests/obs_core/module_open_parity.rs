//! Tier 3: `obs_open_module` against the original C (#6365), on the recording
//! fixture of `oracle/module_open.c`.
//!
//! NULL output, path, data path and core; skipped paths; libraries that do
//! not open; every one of the 2048 export masks; versions around the case's
//! API version (major, minor and patch above and below); an existing list
//! head or none; paths with and without directories and extensions; plus 256
//! random cases. The code, the trace (every host call, callback and log line
//! in order), the draft as `obs_module_load_metadata` sees it, the stored
//! module and the list head must match.

use core::ffi::{CStr, c_char, c_int, c_void};
use std::sync::{Mutex, MutexGuard};

use obs_core::ffi::module_open::{Blog, Calls, open_module_with};
use proptest::prelude::*;

const STR_MAX: usize = 64;
const ALL_EXPORTS: u16 = 0x7ff;
const API: u32 = (32 << 24) | (1 << 16) | 2;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Case {
    null_out: u8,
    null_path: u8,
    null_data: u8,
    null_core: u8,
    skip: u8,
    opens: u8,
    has_head: u8,
    _pad: u8,
    exports: u16,
    _pad2: u16,
    ver: u32,
    api: u32,
    path: [c_char; STR_MAX],
    data: [c_char; STR_MAX],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct View {
    present: u8,
    library_is_handle: u8,
    next_is_head: u8,
    lists_empty: u8,
    bin_null: u8,
    data_null: u8,
    file_in_bin: u8,
    bin_distinct: u8,
    data_distinct: u8,
    metadata_null: u8,
    callbacks: u16,
    load_state: c_int,
    file_offset: u32,
    bin_path: [c_char; STR_MAX],
    mod_name: [c_char; STR_MAX],
    data_path: [c_char; STR_MAX],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Outcome {
    code: c_int,
    out_written: u8,
    head_is_out: u8,
    head_unchanged: u8,
    _pad: u8,
    draft: View,
    stored: View,
    trace: [c_char; 1024],
}

#[derive(Debug, PartialEq, Eq)]
struct Report {
    code: c_int,
    out_written: u8,
    head_is_out: u8,
    head_unchanged: u8,
    draft: View,
    stored: View,
    trace: String,
}

type OpenFn = unsafe extern "C" fn(*mut *mut c_void, *const c_char, *const c_char) -> c_int;

unsafe extern "C" {
    fn oracle_module_open_run(
        candidate: Option<OpenFn>,
        case: *const Case,
        out: *mut Outcome,
    ) -> bool;
    fn oracle_module_open_blog(level: c_int, format: *const c_char, ...);
}

enum Recorder {}

impl Calls for Recorder {
    fn blog() -> Blog {
        oracle_module_open_blog
    }
}

unsafe extern "C" fn rust_open(
    module: *mut *mut c_void,
    path: *const c_char,
    data_path: *const c_char,
) -> c_int {
    // SAFETY: the fixture's slot and strings, as it hands them to the C.
    unsafe { open_module_with::<Recorder>(module, path, data_path) }
}

fn lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn text(value: &str) -> [c_char; STR_MAX] {
    let mut out = [0; STR_MAX];
    for (slot, byte) in out.iter_mut().zip(value.bytes().take(STR_MAX - 1)) {
        *slot = byte as c_char;
    }
    out
}

fn case(path: &str, data: &str) -> Case {
    Case {
        null_out: 0,
        null_path: 0,
        null_data: 0,
        null_core: 0,
        skip: 0,
        opens: 1,
        has_head: 1,
        _pad: 0,
        exports: ALL_EXPORTS,
        _pad2: 0,
        ver: API,
        api: API,
        path: text(path),
        data: text(data),
    }
}

fn run(candidate: Option<OpenFn>, case: &Case) -> Report {
    // SAFETY: plain data; the fixture zeroes it before reporting.
    let mut out: Outcome = unsafe { core::mem::zeroed() };
    // SAFETY: a valid case and output; the fixture validates the rest.
    let ok = unsafe { oracle_module_open_run(candidate, case, &raw mut out) };
    assert!(ok, "fixture refused {case:?}");
    Report {
        code: out.code,
        out_written: out.out_written,
        head_is_out: out.head_is_out,
        head_unchanged: out.head_unchanged,
        draft: out.draft,
        stored: out.stored,
        // SAFETY: the fixture NUL-terminates the trace.
        trace: unsafe { CStr::from_ptr(out.trace.as_ptr()) }
            .to_string_lossy()
            .into_owned(),
    }
}

fn both(case: &Case) -> Report {
    let _guard = lock();
    let original = run(None, case);
    let rust = run(Some(rust_open), case);
    assert_eq!(rust, original, "{case:?}");
    original
}

#[test]
fn original_characterization() {
    let ok = both(&case("/plugins/obs-foo.so", "/data/obs-foo"));
    assert_eq!(ok.code, 0);
    assert_eq!(
        ok.trace,
        "S[4---------------------------------]Oabcdefghijk\
         VE[4Loading module: obs-foo.so]MPhL"
    );
    assert_eq!(ok.out_written, 1);
    assert_eq!(ok.head_is_out, 1);
    assert_eq!(ok.stored.callbacks, ALL_EXPORTS);
    assert_eq!(ok.stored.load_state, 1);
    assert_eq!(ok.stored.next_is_head, 1);
    assert_eq!(ok.stored.file_offset, 9);
    assert_eq!(ok.draft.present, 1);

    let mut no_locale = case("/plugins/obs-foo.so", "/data");
    no_locale.exports = 0x7;
    assert!(both(&no_locale).trace.ends_with("]MPh"));

    let mut missing = case("/p/x.so", "/d");
    missing.exports = 0x5;
    let report = both(&missing);
    assert_eq!(report.code, -3);
    assert_eq!(
        report.trace,
        "S[4---------------------------------]Oab\
         [4Required module function 'obs_module_set_pointer' in module '/p/x.so' not found, loading of module failed]"
    );
    assert_eq!(report.head_unchanged, 1);

    let mut newer = case("/p/x.so", "/d");
    newer.ver = API + (1 << 16);
    let report = both(&newer);
    assert_eq!(report.code, -4);
    assert!(
        report
            .trace
            .ends_with("V[2Module '/p/x.so' compiled with newer libobs 32.2]")
    );

    let mut closed = case("/p/x.so", "/d");
    closed.opens = 0;
    let report = both(&closed);
    assert_eq!(report.code, -2);
    assert_eq!(
        report.trace,
        "S[4---------------------------------]O[2Module '/p/x.so' not loaded]"
    );

    let mut skipped = case("/p/x.so", "/d");
    skipped.skip = 1;
    assert_eq!(both(&skipped).trace, "S");
}

#[test]
fn arguments_core_skip_and_open_match_original_c() {
    for bits in 0..64u8 {
        let mut c = case("/plugins/a.so", "/data/a");
        c.null_out = bits & 1;
        c.null_path = (bits >> 1) & 1;
        c.null_data = (bits >> 2) & 1;
        c.null_core = (bits >> 3) & 1;
        c.skip = (bits >> 4) & 1;
        c.opens = (bits >> 5) & 1;
        for head in 0..2 {
            c.has_head = head;
            both(&c);
        }
    }
}

#[test]
fn every_export_mask_matches_original_c() {
    for exports in 0..=ALL_EXPORTS {
        let mut c = case("/plugins/obs-mask.so", "/data/obs-mask");
        c.exports = exports;
        let report = both(&c);
        let required = exports & 0x7 == 0x7;
        assert_eq!(report.code == 0, required, "{exports:#x}");
    }
}

#[test]
fn versions_match_original_c() {
    let api = API;
    for ver in [
        0,
        1,
        api,
        api - 1,
        api + 1,
        api | 0xffff,
        api & !0xffff,
        api + (1 << 16),
        api - (1 << 16),
        api + (1 << 24),
        api - (1 << 24),
        0xffff,
        0x00ff_0000,
        u32::MAX,
    ] {
        for api in [api, 0, u32::MAX] {
            let mut c = case("/plugins/v.so", "/data/v");
            c.ver = ver;
            c.api = api;
            both(&c);
        }
    }
}

#[test]
fn paths_match_original_c() {
    for path in [
        "obs-foo.so",
        "/plugins/obs-foo.so",
        "/plugins/obs-foo",
        "C:\\plugins\\obs-foo.dll",
        "/a/b/c/obs.foo.so",
        "/plugins/.so",
    ] {
        for data in ["", "/data/obs-foo"] {
            for null_data in 0..2 {
                let mut c = case(path, data);
                c.null_data = null_data;
                both(&c);
            }
        }
    }
}

fn arb_text() -> impl Strategy<Value = String> {
    "[a-z./\\\\-]{0,40}"
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    #[test]
    fn arbitrary_opens_match_original_c(
        flags in 0u8..128,
        exports in 0u16..=ALL_EXPORTS,
        ver in any::<u32>(),
        api in any::<u32>(),
        path in arb_text(),
        data in arb_text(),
    ) {
        // A file name shorter than the extension underflows the original
        // obs_module_names_module_name (inherited; its port cuts to nothing).
        let mut c = case(&format!("{path}obs.so"), &data);
        c.null_out = u8::from(flags & 1 != 0 && flags & 6 == 6);
        c.null_path = u8::from(flags & 2 != 0 && flags & 12 == 12);
        c.null_data = (flags >> 2) & 1;
        c.null_core = u8::from(flags & 8 != 0 && flags & 48 == 48);
        c.skip = u8::from(flags & 16 != 0 && flags & 96 == 96);
        c.opens = u8::from(flags & 32 == 0 || flags & 1 == 0);
        c.has_head = (flags >> 6) & 1;
        c.exports = exports;
        c.ver = ver;
        c.api = api;
        both(&c);
    }
}
