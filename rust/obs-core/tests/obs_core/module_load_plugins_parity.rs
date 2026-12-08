//! Tier 3 differential parity tests for `obs_load_plugins` (#5712).
//!
//! Compares the verbatim extracted C `obs_load_plugins` (`oracle_obs_load_plugins`)
//! against the Rust C ABI shim (`obs_core::ffi::module_load_plugins::obs_load_plugins`)
//! over one real-header recording fixture (`oracle/module_load_plugins.c`).
//! Verifies:
//! - exact forwarding of `binary`, `data`, `type`, `get_module_extension()`,
//!   `obs_host_add_module_extension`, `load_all_callback`, and zeroed `fail_info`
//! - `error->count` and `error->failed_modules` (`strlist_split(..., ';', false)`)
//! - `dstr_free(&failure.fail_modules)` strictly after `strlist_split`
//! - `info` untouched across calls
//! - mutants breaking each step are caught by the probe.

use core::ffi::{CStr, c_char, c_int, c_void};
use obs_core::ffi::module_load_plugins::obs_load_plugins;
use proptest::prelude::*;

const BIN_MAX: usize = 64;
const DATA_MAX: usize = 64;
const EXT_MAX: usize = 16;
const RAW_MAX: usize = 128;

type Candidate = unsafe extern "C" fn(info: *mut c_void, error: *mut c_void);

#[repr(C)]
#[derive(Clone, Copy)]
struct Case {
    binary_null: u8,
    data_null: u8,
    raw_present: u8,
    pre_failed_nonnull: u8,
    runs: u8,
    _pad: [u8; 3],
    module_type: c_int,
    fail_count: usize,
    pre_count: usize,
    binary: [c_char; BIN_MAX],
    data: [c_char; DATA_MAX],
    ext: [c_char; EXT_MAX],
    raw_modules: [c_char; RAW_MAX],
}

unsafe extern "C" {
    fn oracle_module_load_plugins_probe(candidate: Candidate, case: *const Case) -> u32;
    fn oracle_module_load_plugins_trace(
        candidate: Option<Candidate>,
        case: *const Case,
        trace: *mut c_char,
        trace_size: usize,
        out_count: *mut usize,
        out_null: *mut u8,
        items: *mut c_char,
        items_size: usize,
    ) -> bool;
    fn oracle_module_load_plugins_adapters() -> bool;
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

#[allow(clippy::too_many_arguments)]
fn make_case(
    binary: Option<&[u8]>,
    data: Option<&[u8]>,
    module_type: c_int,
    ext: &[u8],
    fail_count: usize,
    raw_modules: Option<&[u8]>,
    pre_count: usize,
    pre_failed_nonnull: bool,
    runs: u8,
) -> Case {
    Case {
        binary_null: u8::from(binary.is_none()),
        data_null: u8::from(data.is_none()),
        raw_present: u8::from(raw_modules.is_some()),
        pre_failed_nonnull: u8::from(pre_failed_nonnull),
        runs,
        _pad: [0; 3],
        module_type,
        fail_count,
        pre_count,
        binary: fill_buf(binary.unwrap_or(b"")),
        data: fill_buf(data.unwrap_or(b"")),
        ext: fill_buf(ext),
        raw_modules: fill_buf(raw_modules.unwrap_or(b"")),
    }
}

fn probe_with(candidate: Candidate, case: &Case) -> u32 {
    // SAFETY: the oracle owns the fixture every adapter reaches.
    unsafe { oracle_module_load_plugins_probe(candidate, case) }
}

fn probe(case: &Case) -> u32 {
    probe_with(obs_load_plugins, case)
}

fn original_trace(case: &Case) -> (String, usize, bool, Vec<u8>) {
    let mut trace = [0 as c_char; 512];
    let mut items = [0 as c_char; 512];
    let mut count = 0usize;
    let mut is_null = 0u8;
    // SAFETY: all out buffers are valid for their lengths; oracle NUL-terminates.
    let ok = unsafe {
        oracle_module_load_plugins_trace(
            None,
            case,
            trace.as_mut_ptr(),
            trace.len(),
            &raw mut count,
            &raw mut is_null,
            items.as_mut_ptr(),
            items.len(),
        )
    };
    assert!(ok, "case does not fit oracle fixture");
    // SAFETY: NUL-terminated by the oracle.
    let trace_str = unsafe { CStr::from_ptr(trace.as_ptr()) }
        .to_str()
        .unwrap()
        .to_owned();
    // SAFETY: NUL-terminated by the oracle.
    let item_bytes = unsafe { CStr::from_ptr(items.as_ptr()) }
        .to_bytes()
        .to_vec();
    (trace_str, count, is_null != 0, item_bytes)
}

#[test]
fn real_adapters_reach_real_fields_and_calls() {
    // SAFETY: oracle arms and tears down its thread-local fixture.
    assert!(unsafe { oracle_module_load_plugins_adapters() });
}

#[test]
fn original_c_characterizes_order_splitting_and_cleanup() {
    // Zero failures: strlist_split(NULL, ';', false) -> NULL, error.count = 0.
    let zero = make_case(
        Some(b"/plugs/%module%/bin/64bit"),
        Some(b"/plugs/%module%/data"),
        2,
        b".so",
        0,
        None,
        42,
        true,
        1,
    );
    let (trace, count, is_null, items) = original_trace(&zero);
    assert_eq!(trace, "EPCS;0F");
    assert_eq!(count, 0);
    assert!(is_null);
    assert!(items.is_empty());

    // Multiple failures with empty segments: empty segments omitted by false.
    let multi = make_case(
        Some(b"/plugins"),
        Some(b"/data/%module%"),
        2,
        b".so",
        3,
        Some(b";;alpha;;;beta;gamma;;"),
        0,
        false,
        1,
    );
    let (trace, count, is_null, items) = original_trace(&multi);
    assert_eq!(trace, "EPCS;0F");
    assert_eq!(count, 3);
    assert!(!is_null);
    assert_eq!(items, b"alpha\x1fbeta\x1fgamma\x1f");
}

#[test]
fn characterized_types_and_paths_match_original_c() {
    for kind in [0, 1, 2, 3, 99] {
        let c = make_case(
            Some(b"/plugs/%module%/bin/64bit"),
            Some(b"/plugs/%module%/data"),
            kind,
            b".so",
            0,
            None,
            77,
            true,
            2,
        );
        assert_eq!(probe(&c), 0, "module_type {kind} differed");
    }
    for (bin, data, ext, raw) in [
        (None, Some(b"/d".as_slice()), b".so".as_slice(), None),
        (
            Some(b"/p".as_slice()),
            None,
            b".dll",
            Some(b"mod-\xc3\xa9;".as_slice()),
        ),
        (None, None, b".probe", Some(b"x;;y")),
    ] {
        let c = make_case(bin, data, 2, ext, 1, raw, 3, true, 2);
        assert_eq!(probe(&c), 0);
    }
}

#[test]
fn characterized_failure_strings_match_original_c() {
    for (count, raw, ext) in [
        (0, None, b".so".as_slice()),
        (0, Some(b"".as_slice()), b".so"),
        (0, Some(b";;;"), b".so"),
        (1, Some(b"broken;"), b".dll"),
        (3, Some(b"a;b;c;"), b""),
        (5, Some(b";;first;;;second;;"), b".so"),
    ] {
        let c = make_case(Some(b"/p"), Some(b"/d"), 2, ext, count, raw, 9, true, 2);
        assert_eq!(probe(&c), 0, "raw={raw:?} differed");
    }
}

// Mutants: breaking any step of obs_load_plugins must be caught by the probe.

unsafe extern "C" {
    fn obs_module_load_plugins_info_binary(info: *const c_void) -> *const c_char;
    fn obs_module_load_plugins_info_data(info: *const c_void) -> *const c_char;
    fn obs_module_load_plugins_info_type(info: *const c_void) -> c_int;
    fn obs_module_load_plugins_extension() -> *const c_char;
    fn obs_module_load_plugins_with_failure(
        body: unsafe extern "C" fn(*mut c_void, *mut c_void),
        ctx: *mut c_void,
    );
    fn obs_module_load_plugins_find(
        binary: *const c_char,
        data: *const c_char,
        module_type: c_int,
        ext: *const c_char,
        failure: *mut c_void,
    );
    fn obs_module_load_plugins_failure_count(failure: *const c_void) -> usize;
    fn obs_module_load_plugins_failure_modules(failure: *const c_void) -> *const c_char;
    fn obs_module_load_plugins_split_failed(
        modules: *const c_char,
        delimiter: c_char,
        include_empty: bool,
    ) -> *mut *mut c_char;
    fn obs_module_load_plugins_set_error_count(error: *mut c_void, count: usize);
    fn obs_module_load_plugins_set_error_failed_modules(
        error: *mut c_void,
        failed_modules: *mut *mut c_char,
    );
    fn obs_module_load_plugins_failure_free(failure: *mut c_void);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mutant {
    FreeBeforeSplit,
    WrongDelimiter,
    IncludeEmptyTrue,
    SkipFree,
    WrongCount,
    SwapBinaryAndData,
    WrongModuleType,
    SkipSetFailedModules,
}

unsafe fn run_mutant(mutant: Mutant, info: *mut c_void, error: *mut c_void) {
    struct Ctx {
        mutant: Mutant,
        info: *const c_void,
        error: *mut c_void,
    }
    unsafe extern "C" fn body(failure: *mut c_void, ctx: *mut c_void) {
        // SAFETY: test-only mutant exercising the same real adapters on the fixture.
        unsafe {
            let ctx = &*ctx.cast::<Ctx>();
            let mut binary = obs_module_load_plugins_info_binary(ctx.info);
            let mut data = obs_module_load_plugins_info_data(ctx.info);
            let mut module_type = obs_module_load_plugins_info_type(ctx.info);
            if ctx.mutant == Mutant::SwapBinaryAndData {
                core::mem::swap(&mut binary, &mut data);
            }
            if ctx.mutant == Mutant::WrongModuleType {
                module_type = module_type.wrapping_add(1);
            }
            let ext = obs_module_load_plugins_extension();
            obs_module_load_plugins_find(binary, data, module_type, ext, failure);

            let mut count = obs_module_load_plugins_failure_count(failure);
            if ctx.mutant == Mutant::WrongCount {
                count = count.wrapping_add(1);
            }
            obs_module_load_plugins_set_error_count(ctx.error, count);

            if ctx.mutant == Mutant::FreeBeforeSplit {
                obs_module_load_plugins_failure_free(failure);
            }
            let text = obs_module_load_plugins_failure_modules(failure);
            #[allow(clippy::unnecessary_cast)]
            let delim = if ctx.mutant == Mutant::WrongDelimiter {
                b',' as c_char
            } else {
                b';' as c_char
            };
            let include_empty = ctx.mutant == Mutant::IncludeEmptyTrue;
            let split = obs_module_load_plugins_split_failed(text, delim, include_empty);
            if ctx.mutant != Mutant::SkipSetFailedModules {
                obs_module_load_plugins_set_error_failed_modules(ctx.error, split);
            } else {
                obs_util::ffi::darray::bfree(split.cast());
            }
            if ctx.mutant != Mutant::FreeBeforeSplit && ctx.mutant != Mutant::SkipFree {
                obs_module_load_plugins_failure_free(failure);
            } else if ctx.mutant == Mutant::SkipFree {
                // Keep dstr_free uncalled (so the probe records 'L') while
                // avoiding a synthetic heap leak under leak sanitizers.
                obs_util::ffi::darray::bfree(text.cast_mut().cast());
            }
        }
    }
    let mut ctx = Ctx {
        mutant,
        info: info.cast_const(),
        error,
    };
    // SAFETY: fixture owns the thread-local state.
    unsafe { obs_module_load_plugins_with_failure(body, (&raw mut ctx).cast()) };
}

macro_rules! mutant_fns {
    ($($name:ident => $mutant:expr),* $(,)?) => {
        $(
            unsafe extern "C" fn $name(info: *mut c_void, error: *mut c_void) {
                // SAFETY: called only by oracle_module_load_plugins_probe.
                unsafe { run_mutant($mutant, info, error) }
            }
        )*
    };
}

mutant_fns! {
    mutant_free_before_split => Mutant::FreeBeforeSplit,
    mutant_wrong_delimiter => Mutant::WrongDelimiter,
    mutant_include_empty_true => Mutant::IncludeEmptyTrue,
    mutant_skip_free => Mutant::SkipFree,
    mutant_wrong_count => Mutant::WrongCount,
    mutant_swap_binary_and_data => Mutant::SwapBinaryAndData,
    mutant_wrong_module_type => Mutant::WrongModuleType,
    mutant_skip_set_failed_modules => Mutant::SkipSetFailedModules,
}

#[test]
fn mutants_are_caught() {
    let c = make_case(
        Some(b"/plugins"),
        Some(b"/data/%module%"),
        2,
        b".so",
        2,
        Some(b";;alpha;;beta;"),
        11,
        true,
        1,
    );
    for mutant in [
        mutant_free_before_split,
        mutant_wrong_delimiter,
        mutant_include_empty_true,
        mutant_skip_free,
        mutant_wrong_count,
        mutant_swap_binary_and_data,
        mutant_wrong_module_type,
        mutant_skip_set_failed_modules,
    ] {
        assert_ne!(probe_with(mutant, &c), 0);
    }
    assert_eq!(probe(&c), 0);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(256)))]
    #[test]
    fn arbitrary_inputs_match_original_c(
        binary in prop::option::of(prop::collection::vec(1u8..=255, 0..32)),
        data in prop::option::of(prop::collection::vec(1u8..=255, 0..32)),
        module_type in prop_oneof![0..4i32, any::<i32>()],
        ext in prop::collection::vec(1u8..=127, 0..8),
        fail_count in 0usize..16,
        raw_modules in prop::option::of(prop::collection::vec(
            prop_oneof![Just(b';'), 1u8..=255],
            0..64,
        )),
        pre_count in 0usize..32,
        pre_failed_nonnull in any::<bool>(),
        runs in 1u8..=2,
    ) {
        let c = make_case(
            binary.as_deref(),
            data.as_deref(),
            module_type,
            &ext,
            fail_count,
            raw_modules.as_deref(),
            pre_count,
            pre_failed_nonnull,
            runs,
        );
        prop_assert_eq!(probe(&c), 0);
    }
}
