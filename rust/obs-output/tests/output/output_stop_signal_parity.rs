//! Tier 3 (#6825): the verbatim C `stop_params_init()`,
//! `signal_stop_params()` and `signal_stop()` against the Rust exports
//! `obs_output_stop_params_init()`, `obs_output_signal_stop_params()` and
//! `obs_output_stop_signal()`, over the same real-layout output with a
//! scripted last error and stop code. The exports run the production
//! adapter; recording stand-ins for `dup_last_error()`, `bfree()` on the
//! copy, `signal_handler_signal()` and `calldata_free()` log each step, and
//! the calldata as a "stop" handler receives it: `last_error`, `code`,
//! `output`, and whether it holds exactly those three in that order. The
//! logs must match. Planted mutants of the originals run through the same
//! fixture and must be caught. No intentional differences.
use core::ffi::{c_char, c_void};
use obs_output::ffi::output_stop_signal::{
    Calldata, obs_output_signal_stop_params, obs_output_stop_params_init, obs_output_stop_signal,
};
use proptest::prelude::*;
use std::ffi::CString;

type ParamsFn = unsafe extern "C" fn(*mut c_void, *mut Calldata);
type StopFn = unsafe extern "C" fn(*mut c_void);

const LOG_MAX: usize = 8;
const DUP: u32 = 1;
const FREE_ERROR: u32 = 2;
const SIGNAL: u32 = 3;
const FREE_PARAMS: u32 = 4;
const SNAPSHOT: u32 = 5;
const SIGNAL_STOP: u32 = 0;
const INIT_THEN_SIGNAL: u32 = 1;
const INIT_ONLY: u32 = 2;
const MODES: [u32; 3] = [SIGNAL_STOP, INIT_THEN_SIGNAL, INIT_ONLY];

/// `struct oss_input` of `oracle/output_stop_signal.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Input {
    error: *const c_char,
    stop_code: i32,
    mode: u32,
}

/// `struct oss_entry`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Entry {
    op: u32,
    ok: u32,
    code: i64,
    has_code: u32,
    has_error: u32,
    error_match: u32,
    output_ok: u32,
    layout_ok: u32,
    pad: u32,
}

/// `struct oss_run`, compared field by field.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Run {
    log_count: u32,
    pad: u32,
    log: [Entry; LOG_MAX],
}

impl Run {
    fn entries(&self) -> &[Entry] {
        let n = usize::try_from(self.log_count).unwrap().min(LOG_MAX);
        &self.log[..n]
    }
    fn ops(&self) -> Vec<u32> {
        self.entries().iter().map(|e| e.op).collect()
    }
}

/// `struct oss_fns`.
#[repr(C)]
struct Fns {
    init: ParamsFn,
    signal_params: ParamsFn,
    signal_stop: StopFn,
}

unsafe extern "C" {
    fn oracle_output_stop_signal_layout(out: *mut usize);
    fn oracle_output_stop_signal_run(fns: *const Fns, input: *const Input, run: *mut Run);
    fn oracle_output_stop_signal_mutants() -> u32;
    fn oracle_output_stop_signal_mutant_run(index: u32, input: *const Input, run: *mut Run);
}

static RUST: Fns = Fns {
    init: obs_output_stop_params_init,
    signal_params: obs_output_signal_stop_params,
    signal_stop: obs_output_stop_signal,
};

/// One scripted case, owning its error text.
#[derive(Debug)]
struct Case {
    error: Option<CString>,
    stop_code: i32,
    mode: u32,
}

impl Case {
    fn new(error: Option<&[u8]>, stop_code: i32, mode: u32) -> Self {
        Self {
            error: error.map(|e| CString::new(e).unwrap()),
            stop_code,
            mode,
        }
    }
    fn input(&self) -> Input {
        Input {
            error: self
                .error
                .as_deref()
                .map_or(core::ptr::null(), |e| e.as_ptr()),
            stop_code: self.stop_code,
            mode: self.mode,
        }
    }
}

fn run(fns: *const Fns, case: &Case) -> Run {
    let input = case.input();
    let mut out = Run::default();
    // SAFETY: the oracle builds the output itself and copies the error; the
    // functions run on this thread over its stand-ins.
    unsafe { oracle_output_stop_signal_run(fns, &raw const input, &raw mut out) };
    out
}

fn original(case: &Case) -> Run {
    run(core::ptr::null(), case)
}

fn rust(case: &Case) -> Run {
    run(&raw const RUST, case)
}

fn mutant(index: u32, case: &Case) -> Run {
    let input = case.input();
    let mut out = Run::default();
    // SAFETY: as for `run`; the index is below the oracle's count.
    unsafe { oracle_output_stop_signal_mutant_run(index, &raw const input, &raw mut out) };
    out
}

/// A text longer than the calldata's first growth.
fn long_error() -> Vec<u8> {
    b"connection closed by the server: ".repeat(12)
}

fn errors() -> Vec<Option<Vec<u8>>> {
    vec![
        None,
        Some(Vec::new()),
        Some(b"Unable to connect".to_vec()),
        Some(long_error()),
        Some(vec![0xff, 0xfe, b'x', 0x80]),
    ]
}

const CODES: [i32; 9] = [0, -1, -2, -3, -4, 1, 0x1_0000, i32::MIN, i32::MAX];

fn grid() -> Vec<Case> {
    let mut out = Vec::new();
    for error in errors() {
        for code in CODES {
            for mode in MODES {
                out.push(Case::new(error.as_deref(), code, mode));
            }
        }
    }
    out
}

#[test]
fn layout_matches_c() {
    let mut out = [0usize; 5];
    // SAFETY: five slots.
    unsafe { oracle_output_stop_signal_layout(out.as_mut_ptr()) };
    assert_eq!(out[0], size_of::<Input>());
    assert_eq!(out[1], size_of::<Entry>());
    assert_eq!(out[2], size_of::<Run>());
    assert_eq!(out[3], size_of::<Fns>());
    assert_eq!(out[4], size_of::<Calldata>());
}

#[test]
fn rust_matches_the_original_over_the_grid() {
    for case in grid() {
        let c = original(&case);
        assert!(c.entries().iter().all(|e| e.ok == 1), "{case:?}: {c:?}");
        assert_eq!(rust(&case), c, "{case:?}");
    }
}

#[test]
fn the_original_steps_are_what_tier_1_expects() {
    let case = Case::new(Some(b"Unable to connect"), -3, SIGNAL_STOP);
    let c = original(&case);
    assert_eq!(c.ops(), [DUP, FREE_ERROR, SIGNAL, FREE_PARAMS]);
    let signal = c.log[2];
    assert_eq!(
        (
            signal.code,
            signal.has_code,
            signal.has_error,
            signal.error_match,
            signal.output_ok,
            signal.layout_ok
        ),
        (-3, 1, 1, 1, 1, 1)
    );
    let c = original(&Case::new(None, i32::MIN, INIT_ONLY));
    assert_eq!(c.ops(), [DUP, FREE_ERROR, SNAPSHOT]);
    assert_eq!(c.log[2].code, i64::from(i32::MIN));
    assert_eq!((c.log[2].has_error, c.log[2].error_match), (1, 1));
    let c = original(&Case::new(Some(b""), 0, INIT_THEN_SIGNAL));
    assert_eq!(c.ops(), [DUP, FREE_ERROR, SIGNAL, FREE_PARAMS]);
}

#[test]
fn every_planted_mutant_is_caught() {
    // SAFETY: no arguments.
    let count = unsafe { oracle_output_stop_signal_mutants() };
    assert_eq!(count, 10);
    let cases = grid();
    for index in 0..count {
        assert!(
            cases
                .iter()
                .any(|case| mutant(index, case) != original(case)),
            "mutant {index} not caught"
        );
    }
}

proptest! {
    #[test]
    fn rust_matches_the_original_on_any_input(
        error in proptest::option::of(proptest::collection::vec(1u8..=255, 0..96)),
        stop_code in any::<i32>(),
        mode in 0u32..3,
    ) {
        let case = Case::new(error.as_deref(), stop_code, mode);
        prop_assert_eq!(rust(&case), original(&case));
    }
}
