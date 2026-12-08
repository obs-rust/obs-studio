//! Tier 3 differential parity tests for `obs_create_disabled_module` (#5642).
//!
//! Compares the verbatim extracted C `obs_create_disabled_module`
//! (`oracle_obs_create_disabled_module`) against the Rust C ABI shim
//! (`obs_core::ffi::module_create_disabled::obs_create_disabled_module`) over
//! one real-header recording fixture (`oracle/module_create_disabled.c`).
//! Verifies:
//! - exact call order (`bstrdup(path)`, `obs_module_names_file_name(bin_path)`,
//!   `get_module_name(file)`, `bstrdup(data_path)`, `obs_module_load_metadata`,
//!   `bmemdup`)
//! - every populated and zero-initialized `struct obs_module` field
//! - `file` pointing inside duplicated `bin_path` (surviving caller mutation)
//! - metadata loaded at creation and copied into the heap module
//! - multi-call duplicate-name prepend linkage on `obs->first_disabled_module`
//! - real-header C adapter smoke check (`oracle_module_create_disabled_adapters`)
//! - mutants breaking each step are caught by the probe.

use core::ffi::{CStr, c_char, c_int, c_void};

use obs_core::ffi::module_create_disabled::obs_create_disabled_module;
use proptest::prelude::*;

const MAX_STEPS: usize = 4;
const STR_MAX: usize = 64;
const EXT_MAX: usize = 16;

const OBS_MODULE_INVALID: c_int = 0;
const OBS_MODULE_MISSING: c_int = 2;
const OBS_MODULE_DISABLED: c_int = 3;
const OBS_MODULE_DISABLED_SAFE: c_int = 4;
const OBS_MODULE_FAILED_TO_OPEN: c_int = 5;
const OBS_MODULE_FAILED_TO_INITIALIZE: c_int = 6;

type Candidate = unsafe extern "C" fn(
    module: *mut *mut c_void,
    path: *const c_char,
    data_path: *const c_char,
    state: c_int,
) -> bool;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Step {
    path_null: u8,
    data_null: u8,
    has_metadata: u8,
    _pad: u8,
    load_state: c_int,
    path: [c_char; STR_MAX],
    data: [c_char; STR_MAX],
    ext: [c_char; EXT_MAX],
    meta_display: [c_char; STR_MAX],
    meta_id: [c_char; STR_MAX],
    meta_ver: [c_char; STR_MAX],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Case {
    runs: u8,
    _pad: [u8; 3],
    steps: [Step; MAX_STEPS],
}

unsafe extern "C" {
    fn oracle_module_create_disabled_probe(candidate: Candidate, case: *const Case) -> u32;
    fn oracle_module_create_disabled_trace(
        candidate: Option<Candidate>,
        case: *const Case,
        trace: *mut c_char,
        trace_size: usize,
    ) -> bool;
    fn oracle_module_create_disabled_adapters() -> bool;

    fn obs_module_create_disabled_with_draft(
        body: unsafe extern "C" fn(draft: *mut c_void, ctx: *mut c_void),
        ctx: *mut c_void,
    );
    fn obs_module_create_disabled_strdup(str: *const c_char) -> *mut c_char;
    fn obs_module_create_disabled_set_bin_path(draft: *mut c_void, bin_path: *mut c_char);
    fn obs_module_create_disabled_file_name(bin_path: *const c_char) -> *const c_char;
    fn obs_module_create_disabled_set_file(draft: *mut c_void, file: *const c_char);
    fn obs_module_create_disabled_module_name(file: *const c_char) -> *mut c_char;
    fn obs_module_create_disabled_set_mod_name(draft: *mut c_void, mod_name: *mut c_char);
    fn obs_module_create_disabled_set_data_path(draft: *mut c_void, data_path: *mut c_char);
    fn obs_module_create_disabled_first() -> *mut c_void;
    fn obs_module_create_disabled_set_next(draft: *mut c_void, next: *mut c_void);
    fn obs_module_create_disabled_set_load_state(draft: *mut c_void, state: c_int);
    fn obs_module_create_disabled_init_sources(draft: *mut c_void);
    fn obs_module_create_disabled_init_outputs(draft: *mut c_void);
    fn obs_module_create_disabled_init_encoders(draft: *mut c_void);
    fn obs_module_create_disabled_init_services(draft: *mut c_void);
    fn obs_module_create_disabled_load_metadata(draft: *mut c_void);
    fn obs_module_create_disabled_clone(draft: *const c_void) -> *mut c_void;
    fn obs_module_create_disabled_set_first(module: *mut c_void);
}

fn fill_buf<const N: usize>(bytes: &[u8]) -> [c_char; N] {
    let mut out = [0 as c_char; N];
    let n = bytes.len().min(N - 1);
    for (slot, &b) in out.iter_mut().zip(bytes[..n].iter()) {
        assert_ne!(b, 0, "fixture C strings must not contain interior NUL");
        #[allow(clippy::unnecessary_cast)]
        {
            *slot = b as c_char;
        }
    }
    out
}

fn empty_step() -> Step {
    Step {
        path_null: 0,
        data_null: 0,
        has_metadata: 0,
        _pad: 0,
        load_state: 0,
        path: [0; STR_MAX],
        data: [0; STR_MAX],
        ext: [0; EXT_MAX],
        meta_display: [0; STR_MAX],
        meta_id: [0; STR_MAX],
        meta_ver: [0; STR_MAX],
    }
}

fn make_step(
    path: Option<&[u8]>,
    data: Option<&[u8]>,
    ext: &[u8],
    load_state: c_int,
    metadata: Option<(&[u8], &[u8], &[u8])>,
) -> Step {
    let (has_metadata, disp, id, ver) = match metadata {
        Some((d, i, v)) => (1, d, i, v),
        None => (0, b"" as &[u8], b"" as &[u8], b"" as &[u8]),
    };
    Step {
        path_null: u8::from(path.is_none()),
        data_null: u8::from(data.is_none()),
        has_metadata,
        _pad: 0,
        load_state,
        path: fill_buf(path.unwrap_or(b"")),
        data: fill_buf(data.unwrap_or(b"")),
        ext: fill_buf(ext),
        meta_display: fill_buf(disp),
        meta_id: fill_buf(id),
        meta_ver: fill_buf(ver),
    }
}

fn make_case(steps: &[Step]) -> Case {
    assert!(!steps.is_empty() && steps.len() <= MAX_STEPS);
    let mut arr = [empty_step(); MAX_STEPS];
    arr[..steps.len()].copy_from_slice(steps);
    Case {
        runs: u8::try_from(steps.len()).unwrap(),
        _pad: [0; 3],
        steps: arr,
    }
}

fn probe_with(candidate: Candidate, case: &Case) -> u32 {
    // SAFETY: oracle owns the recording fixture every adapter reaches.
    unsafe { oracle_module_create_disabled_probe(candidate, case) }
}

fn probe(case: &Case) -> u32 {
    probe_with(obs_create_disabled_module, case)
}

fn original_trace(case: &Case) -> String {
    let mut buf = [0 as c_char; 512];
    // SAFETY: valid writable buffer; oracle NUL-terminates.
    let ok =
        unsafe { oracle_module_create_disabled_trace(None, case, buf.as_mut_ptr(), buf.len()) };
    assert!(ok, "case does not fit oracle fixture");
    // SAFETY: NUL-terminated by oracle.
    unsafe { CStr::from_ptr(buf.as_ptr()) }
        .to_str()
        .unwrap()
        .to_owned()
}

#[test]
fn real_adapters_exercise_real_struct_layout() {
    // SAFETY: oracle owns the fixture.
    assert!(unsafe { oracle_module_create_disabled_adapters() });
}

#[test]
fn single_disabled_module_parity_and_trace() {
    let case = make_case(&[make_step(
        Some(b"absent/owned.so"),
        Some(b"/data/owned"),
        b".so",
        OBS_MODULE_DISABLED_SAFE,
        None,
    )]);
    assert_eq!(original_trace(&case), "D1NEMD1LB");
    assert_eq!(probe(&case), 0);
}

#[test]
fn metadata_loaded_at_creation_and_absent_on_second_call_parity() {
    let case = make_case(&[
        make_step(
            Some(b"manifest.so"),
            Some(b"/tmp/disabled-dir"),
            b".so",
            OBS_MODULE_DISABLED,
            Some((b"Shown", b"disabled.id", b"1.2")),
        ),
        make_step(
            Some(b"manifest.so"),
            Some(b"/tmp/disabled-dir"),
            b".so",
            OBS_MODULE_FAILED_TO_OPEN,
            None,
        ),
    ]);
    assert_eq!(original_trace(&case), "D1NEMD1LB/D1NEMD1LB");
    assert_eq!(probe(&case), 0);
}

#[test]
fn duplicate_names_and_all_load_states_and_extensions_parity() {
    for ext in [b".so" as &[u8], b".dll", b""] {
        let case = make_case(&[
            make_step(Some(b"dup.so"), Some(b"d"), ext, OBS_MODULE_INVALID, None),
            make_step(Some(b"dup.so"), Some(b"d"), ext, OBS_MODULE_MISSING, None),
            make_step(
                Some(b"dup.so"),
                Some(b"d"),
                ext,
                OBS_MODULE_DISABLED_SAFE,
                Some((b"A", b"id.a", b"1")),
            ),
            make_step(
                Some(b"dup.so"),
                Some(b"d"),
                ext,
                OBS_MODULE_FAILED_TO_INITIALIZE,
                None,
            ),
        ]);
        assert_eq!(probe(&case), 0);
    }
}

#[test]
fn null_and_empty_paths_parity() {
    let cases = [
        make_case(&[make_step(None, None, b".so", OBS_MODULE_DISABLED, None)]),
        make_case(&[make_step(
            Some(b""),
            Some(b""),
            b".so",
            OBS_MODULE_MISSING,
            None,
        )]),
        make_case(&[make_step(
            Some(b"a/b/.so"),
            None,
            b".so",
            OBS_MODULE_FAILED_TO_OPEN,
            None,
        )]),
        make_case(&[make_step(
            Some(b"short"),
            Some(b"/data"),
            b".dylib",
            OBS_MODULE_DISABLED_SAFE,
            None,
        )]),
    ];
    for case in &cases {
        assert_eq!(probe(case), 0);
    }
}

// --- Mutants verifying the probe catches breaking every single step ---

unsafe extern "C" fn mutant_returns_false(
    module: *mut *mut c_void,
    path: *const c_char,
    data_path: *const c_char,
    state: c_int,
) -> bool {
    let _ = unsafe { obs_create_disabled_module(module, path, data_path, state) };
    false
}

unsafe extern "C" fn mutant_file_from_caller_path(
    module: *mut *mut c_void,
    path: *const c_char,
    data_path: *const c_char,
    state: c_int,
) -> bool {
    struct Args {
        module: *mut *mut c_void,
        path: *const c_char,
        data_path: *const c_char,
        state: c_int,
    }
    unsafe extern "C" fn body(draft: *mut c_void, ctx: *mut c_void) {
        let a = unsafe { &*(ctx.cast::<Args>()) };
        unsafe {
            let bin = obs_module_create_disabled_strdup(a.path);
            obs_module_create_disabled_set_bin_path(draft, bin);
            // Bug: derive file from caller's `path` instead of duplicated `bin`.
            let file = obs_module_create_disabled_file_name(a.path);
            obs_module_create_disabled_set_file(draft, file);
            let name = obs_module_create_disabled_module_name(file);
            obs_module_create_disabled_set_mod_name(draft, name);
            let data = obs_module_create_disabled_strdup(a.data_path);
            obs_module_create_disabled_set_data_path(draft, data);
            let prev = obs_module_create_disabled_first();
            obs_module_create_disabled_set_next(draft, prev);
            obs_module_create_disabled_set_load_state(draft, a.state);
            obs_module_create_disabled_init_sources(draft);
            obs_module_create_disabled_init_outputs(draft);
            obs_module_create_disabled_init_encoders(draft);
            obs_module_create_disabled_init_services(draft);
            obs_module_create_disabled_load_metadata(draft);
            let owned = obs_module_create_disabled_clone(draft.cast_const());
            *a.module = owned;
            obs_module_create_disabled_set_first(owned);
        }
    }
    let mut args = Args {
        module,
        path,
        data_path,
        state,
    };
    unsafe {
        obs_module_create_disabled_with_draft(body, (&raw mut args).cast());
    }
    true
}

unsafe extern "C" fn mutant_skips_metadata(
    module: *mut *mut c_void,
    path: *const c_char,
    data_path: *const c_char,
    state: c_int,
) -> bool {
    struct Args {
        module: *mut *mut c_void,
        path: *const c_char,
        data_path: *const c_char,
        state: c_int,
    }
    unsafe extern "C" fn body(draft: *mut c_void, ctx: *mut c_void) {
        let a = unsafe { &*(ctx.cast::<Args>()) };
        unsafe {
            let bin = obs_module_create_disabled_strdup(a.path);
            obs_module_create_disabled_set_bin_path(draft, bin);
            let file = obs_module_create_disabled_file_name(bin.cast_const());
            obs_module_create_disabled_set_file(draft, file);
            let name = obs_module_create_disabled_module_name(file);
            obs_module_create_disabled_set_mod_name(draft, name);
            let data = obs_module_create_disabled_strdup(a.data_path);
            obs_module_create_disabled_set_data_path(draft, data);
            let prev = obs_module_create_disabled_first();
            obs_module_create_disabled_set_next(draft, prev);
            obs_module_create_disabled_set_load_state(draft, a.state);
            obs_module_create_disabled_init_sources(draft);
            obs_module_create_disabled_init_outputs(draft);
            obs_module_create_disabled_init_encoders(draft);
            obs_module_create_disabled_init_services(draft);
            // Bug: omit obs_module_load_metadata.
            let owned = obs_module_create_disabled_clone(draft.cast_const());
            *a.module = owned;
            obs_module_create_disabled_set_first(owned);
        }
    }
    let mut args = Args {
        module,
        path,
        data_path,
        state,
    };
    unsafe {
        obs_module_create_disabled_with_draft(body, (&raw mut args).cast());
    }
    true
}

unsafe extern "C" fn mutant_skips_prepend(
    module: *mut *mut c_void,
    path: *const c_char,
    data_path: *const c_char,
    state: c_int,
) -> bool {
    struct Args {
        module: *mut *mut c_void,
        path: *const c_char,
        data_path: *const c_char,
        state: c_int,
    }
    unsafe extern "C" fn body(draft: *mut c_void, ctx: *mut c_void) {
        let a = unsafe { &*(ctx.cast::<Args>()) };
        unsafe {
            let bin = obs_module_create_disabled_strdup(a.path);
            obs_module_create_disabled_set_bin_path(draft, bin);
            let file = obs_module_create_disabled_file_name(bin.cast_const());
            obs_module_create_disabled_set_file(draft, file);
            let name = obs_module_create_disabled_module_name(file);
            obs_module_create_disabled_set_mod_name(draft, name);
            let data = obs_module_create_disabled_strdup(a.data_path);
            obs_module_create_disabled_set_data_path(draft, data);
            let prev = obs_module_create_disabled_first();
            obs_module_create_disabled_set_next(draft, prev);
            obs_module_create_disabled_set_load_state(draft, a.state);
            obs_module_create_disabled_init_sources(draft);
            obs_module_create_disabled_init_outputs(draft);
            obs_module_create_disabled_init_encoders(draft);
            obs_module_create_disabled_init_services(draft);
            obs_module_create_disabled_load_metadata(draft);
            let owned = obs_module_create_disabled_clone(draft.cast_const());
            *a.module = owned;
            // Bug: omit obs->first_disabled_module = owned.
        }
    }
    let mut args = Args {
        module,
        path,
        data_path,
        state,
    };
    unsafe {
        obs_module_create_disabled_with_draft(body, (&raw mut args).cast());
    }
    true
}

unsafe extern "C" fn mutant_wrong_load_state(
    module: *mut *mut c_void,
    path: *const c_char,
    data_path: *const c_char,
    state: c_int,
) -> bool {
    unsafe { obs_create_disabled_module(module, path, data_path, state ^ 1) }
}

unsafe extern "C" fn mutant_skips_out_store(
    module: *mut *mut c_void,
    path: *const c_char,
    data_path: *const c_char,
    state: c_int,
) -> bool {
    let mut scratch: *mut c_void = core::ptr::null_mut();
    let _ = module;
    unsafe { obs_create_disabled_module(&raw mut scratch, path, data_path, state) }
}

unsafe extern "C" fn mutant_loads_metadata_before_data_path(
    module: *mut *mut c_void,
    path: *const c_char,
    data_path: *const c_char,
    state: c_int,
) -> bool {
    struct Args {
        module: *mut *mut c_void,
        path: *const c_char,
        data_path: *const c_char,
        state: c_int,
    }
    unsafe extern "C" fn body(draft: *mut c_void, ctx: *mut c_void) {
        let a = unsafe { &*(ctx.cast::<Args>()) };
        unsafe {
            let bin = obs_module_create_disabled_strdup(a.path);
            obs_module_create_disabled_set_bin_path(draft, bin);
            let file = obs_module_create_disabled_file_name(bin.cast_const());
            obs_module_create_disabled_set_file(draft, file);
            let name = obs_module_create_disabled_module_name(file);
            obs_module_create_disabled_set_mod_name(draft, name);
            // Bug: load_metadata before data_path / next / load_state.
            obs_module_create_disabled_load_metadata(draft);
            let data = obs_module_create_disabled_strdup(a.data_path);
            obs_module_create_disabled_set_data_path(draft, data);
            let prev = obs_module_create_disabled_first();
            obs_module_create_disabled_set_next(draft, prev);
            obs_module_create_disabled_set_load_state(draft, a.state);
            obs_module_create_disabled_init_sources(draft);
            obs_module_create_disabled_init_outputs(draft);
            obs_module_create_disabled_init_encoders(draft);
            obs_module_create_disabled_init_services(draft);
            let owned = obs_module_create_disabled_clone(draft.cast_const());
            *a.module = owned;
            obs_module_create_disabled_set_first(owned);
        }
    }
    let mut args = Args {
        module,
        path,
        data_path,
        state,
    };
    unsafe {
        obs_module_create_disabled_with_draft(body, (&raw mut args).cast());
    }
    true
}

#[test]
fn probe_catches_every_step_mutant() {
    let case = make_case(&[
        make_step(
            Some(b"absent/owned.so"),
            Some(b"/data/owned"),
            b".so",
            OBS_MODULE_DISABLED_SAFE,
            Some((b"Shown", b"disabled.id", b"1.2")),
        ),
        make_step(
            Some(b"absent/second.so"),
            Some(b"/data/second"),
            b".so",
            OBS_MODULE_FAILED_TO_OPEN,
            None,
        ),
    ]);
    assert_eq!(probe(&case), 0);
    for mutant in [
        mutant_returns_false as Candidate,
        mutant_file_from_caller_path as Candidate,
        mutant_skips_metadata as Candidate,
        mutant_skips_prepend as Candidate,
        mutant_wrong_load_state as Candidate,
        mutant_skips_out_store as Candidate,
        mutant_loads_metadata_before_data_path as Candidate,
    ] {
        assert_ne!(probe_with(mutant, &case), 0);
    }
}

fn c_bytes(max_len: usize) -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(
        prop_oneof![Just(b'/'), Just(b'.'), b'a'..=b'z', b'0'..=b'9'],
        0..max_len,
    )
}

fn step_strategy() -> impl Strategy<Value = Step> {
    (
        prop::option::of(c_bytes(40)),
        prop::option::of(c_bytes(40)),
        prop_oneof![
            Just(b".so".to_vec()),
            Just(b".dll".to_vec()),
            Just(b"".to_vec()),
            Just(b".dylib".to_vec())
        ],
        prop_oneof![
            Just(OBS_MODULE_INVALID),
            Just(OBS_MODULE_MISSING),
            Just(OBS_MODULE_DISABLED),
            Just(OBS_MODULE_DISABLED_SAFE),
            Just(OBS_MODULE_FAILED_TO_OPEN),
            Just(OBS_MODULE_FAILED_TO_INITIALIZE),
            any::<i8>().prop_map(c_int::from),
        ],
        prop::option::of((c_bytes(24), c_bytes(24), c_bytes(12))),
    )
        .prop_map(|(path, data, ext, load_state, meta)| {
            let meta_refs = meta
                .as_ref()
                .map(|(d, i, v)| (d.as_slice(), i.as_slice(), v.as_slice()));
            make_step(
                path.as_deref(),
                data.as_deref(),
                &ext,
                load_state,
                meta_refs,
            )
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn random_disabled_module_sequences_match_c_oracle(
        steps in prop::collection::vec(step_strategy(), 1..=MAX_STEPS),
    ) {
        let case = make_case(&steps);
        prop_assert_eq!(probe(&case), 0);
    }
}
