//! Tier 3 (#6797): the verbatim C `signal_reconnect()` against the Rust
//! export `obs_output_signal_reconnect()`, over the same real-layout output
//! with a scripted reconnect delay passed in; the output's own delay holds
//! another, which neither may read (#7014). The export runs the production adapter;
//! a recording stand-in for `signal_handler_signal()` logs each signal as a
//! handler receives it: its name, whether it came on the output's own
//! handler, `timeout_sec`, whether `output` is the output itself, whether the
//! calldata is a fixed one of 128 bytes, and whether it holds exactly
//! `timeout_sec` then `output`. The logs must match. Planted mutants of the
//! original run through the same fixture and must be caught. No intentional
//! differences.
use core::ffi::c_void;
use obs_output::ffi::output_signal_reconnect::obs_output_signal_reconnect;
use proptest::prelude::*;

type SignalFn = unsafe extern "C" fn(*mut c_void, u32);

const LOG_MAX: usize = 4;

/// `struct osr_entry` of `oracle/output_signal_reconnect.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Entry {
    timeout_sec: i64,
    name_ok: u32,
    handler_ok: u32,
    output_ok: u32,
    has_timeout: u32,
    fixed_ok: u32,
    layout_ok: u32,
}

/// `struct osr_run`, compared field by field.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Run {
    log_count: u32,
    pad: u32,
    log: [Entry; LOG_MAX],
}

unsafe extern "C" {
    fn oracle_output_signal_reconnect_layout(out: *mut usize);
    fn oracle_output_signal_reconnect_run(fun: Option<SignalFn>, msec: u32, run: *mut Run);
    fn oracle_output_signal_reconnect_mutants() -> u32;
    fn oracle_output_signal_reconnect_mutant_run(index: u32, msec: u32, run: *mut Run);
}

fn run(fun: Option<SignalFn>, msec: u32) -> Run {
    let mut out = Run::default();
    // SAFETY: the oracle builds the output itself; the signal runs on this
    // thread into its stand-in handler.
    unsafe { oracle_output_signal_reconnect_run(fun, msec, &raw mut out) };
    out
}

fn original(msec: u32) -> Run {
    run(None, msec)
}

fn rust(msec: u32) -> Run {
    run(Some(obs_output_signal_reconnect), msec)
}

fn mutant(index: u32, msec: u32) -> Run {
    let mut out = Run::default();
    // SAFETY: as for `run`; the index is below the oracle's count.
    unsafe { oracle_output_signal_reconnect_mutant_run(index, msec, &raw mut out) };
    out
}

/// The delays at each rounding and sign boundary, plus the reconnect
/// defaults (2 s, and its doubled steps up to the 15 min cap).
const DELAYS: [u32; 14] = [
    0,
    1,
    999,
    1000,
    1001,
    1499,
    1500,
    1999,
    2000,
    4000,
    900_000,
    0x7fff_ffff,
    0x8000_0000,
    u32::MAX,
];

#[test]
fn layout_matches_c() {
    let mut out = [0usize; 2];
    // SAFETY: two slots.
    unsafe { oracle_output_signal_reconnect_layout(out.as_mut_ptr()) };
    assert_eq!(out[0], size_of::<Entry>());
    assert_eq!(out[1], size_of::<Run>());
}

#[test]
fn rust_matches_the_original_over_the_delays() {
    for msec in DELAYS {
        let c = original(msec);
        assert_eq!(c.log_count, 1, "{msec}");
        let e = c.log[0];
        assert_eq!(
            (
                e.name_ok,
                e.handler_ok,
                e.output_ok,
                e.has_timeout,
                e.fixed_ok,
                e.layout_ok
            ),
            (1, 1, 1, 1, 1, 1),
            "{msec}"
        );
        assert_eq!(e.timeout_sec, i64::from(msec / 1000), "{msec}");
        assert_eq!(rust(msec), c, "{msec}");
    }
}

#[test]
fn every_planted_mutant_is_caught() {
    // SAFETY: no arguments.
    let count = unsafe { oracle_output_signal_reconnect_mutants() };
    assert_eq!(count, 11);
    for index in 0..count {
        assert!(
            DELAYS
                .iter()
                .any(|&msec| mutant(index, msec) != original(msec)),
            "mutant {index} not caught"
        );
    }
}

proptest! {
    #[test]
    fn rust_matches_the_original_on_any_delay(msec in any::<u32>()) {
        prop_assert_eq!(rust(msec), original(msec));
    }
}
