//! Tier 3 (#6248): the verbatim C `obs_output_end_data_capture()` and
//! `obs_output_end_data_capture_internal()` against the Rust exports, on the
//! same real-layout output with a real stopping event, through the
//! production adapter. The log lines (level and text), the stop parameters'
//! copy and signal (with the token that ties them), the frame log, every
//! thread start (which body, its argument, and the state it sees), every
//! join, an inline thread body and the state after the call are compared.
//!
//! Intentional difference (#7086): the Rust resets the stop code right after
//! the stop parameters copy it, before a thread starts or "stop" is sent; the
//! C resets it last. It is seen exactly on [`intentional`] inputs: a live
//! output, asked to signal, not held by a delay restart, with a code that is
//! not success. Those inputs are excluded from the verbatim original and
//! compared with the oracle's fixed copy (the original with only that reset
//! moved), which must match the Rust on every input; the two C copies must
//! differ on exactly the excluded inputs.
//!
//! Intentional difference (#7903): of the callers that end one capture at the
//! same time, one starts the end thread. One caller, as here, never sees it;
//! the C fails with two (`two_ends_*` in Tier 1, `two_ends_start_one_thread`
//! in `test_output_thread_owner`).
//!
//! The threads are `output_threads.rs`'s (#7705), so here the Rust takes each
//! step of the C's thread through the oracle ([`Recorded`]).
//!
//! Intentional difference (#7927): an output with a state sends no "stop" for
//! a stop that libobs already answered. The outputs here have none, and end as
//! in the C.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::output_end_data_capture::{
    Calldata, EndCaptureThreads, end_data_capture_with,
};
use obs_output::output_end_data_capture::EndThreadStart;
use obs_output::output_stop::{OBS_OUTPUT_ENCODED, OBS_OUTPUT_VIDEO};
use proptest::prelude::*;

type PublicFn = unsafe extern "C" fn(*mut c_void);
type InternalFn = unsafe extern "C" fn(*mut c_void, bool);

/// `struct ed_script` of `oracle/output_end_data_capture.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    null: u8,
    /// 0: the public entry; 1: the internal one without the signal; 2: with.
    mode: u8,
    starting: u8,
    active: u8,
    data_active: u8,
    delay_active: u8,
    delay_capturing: u8,
    end_thread_active: u8,
    end_thread_joinable: u8,
    in_progress: u8,
    spare: [u8; 2],
    flags: u32,
    restart_refs: i32,
    create_ret: i32,
    stop_code: i32,
}

unsafe extern "C" {
    fn oracle_output_end_data_capture_probe(
        public_entry: PublicFn,
        rust_internal: InternalFn,
        script: *const Script,
    ) -> u32;
    fn oracle_output_end_data_capture_fixed_probe(
        public_entry: PublicFn,
        rust_internal: InternalFn,
        script: *const Script,
    ) -> u32;
    fn oracle_output_end_data_capture_fixed_differs(script: *const Script) -> u32;
    fn oracle_output_end_data_capture_mutants() -> u32;
    fn oracle_output_end_data_capture_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_output_end_data_capture_script_size() -> usize;
    fn oracle_output_end_data_capture_calldata_size() -> usize;
    fn oracle_ed_ending(output: *const c_void) -> bool;
    fn oracle_ed_join(output: *mut c_void);
    fn oracle_ed_start(output: *mut c_void, shutdown: bool) -> i32;
    fn oracle_ed_run_end(output: *mut c_void);
}

/// The steps of the C on the output's one thread.
struct Recorded;

// SAFETY (every method): the oracle's output, live during the probe.
impl EndCaptureThreads for Recorded {
    unsafe fn may_start(&mut self, _: *mut c_void) {}
    fn starts_none(&mut self) {}
    unsafe fn claim_shutdown(&mut self, output: *mut c_void) -> bool {
        // SAFETY: see the impl.
        !unsafe { oracle_ed_ending(output) }
    }
    unsafe fn join(&mut self, output: *mut c_void) {
        // SAFETY: see the impl.
        unsafe { oracle_ed_join(output) };
    }
    unsafe fn start_shutdown(&mut self, output: *mut c_void) {
        // SAFETY: see the impl.
        unsafe { oracle_ed_start(output, true) };
    }
    unsafe fn start_end(&mut self, output: *mut c_void) -> EndThreadStart {
        // SAFETY: see the impl.
        match unsafe { oracle_ed_start(output, false) } {
            0 => EndThreadStart::Started,
            _ => EndThreadStart::Failed,
        }
    }
    unsafe fn run_end(&mut self, output: *mut c_void) {
        // SAFETY: see the impl.
        unsafe { oracle_ed_run_end(output) };
    }
}

unsafe extern "C" fn public_entry(output: *mut c_void) {
    // SAFETY: the oracle's output, or NULL.
    unsafe { end_data_capture_with(output, true, Recorded) };
}

unsafe extern "C" fn internal(output: *mut c_void, signal: bool) {
    // SAFETY: as in `public_entry`.
    unsafe { end_data_capture_with(output, signal, Recorded) };
}

// The probes swap the process-wide log handler, which a probe in any other
// module of this binary can swap back mid-call, so every test here runs
// alone in its own process (`super::isolated`).
fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout output it passes.
    unsafe { oracle_output_end_data_capture_probe(public_entry, internal, script) }
}

fn fixed_probe(script: &Script) -> u32 {
    // SAFETY: as in `probe`.
    unsafe { oracle_output_end_data_capture_fixed_probe(public_entry, internal, script) }
}

fn fixed_differs(script: &Script) -> u32 {
    // SAFETY: as in `probe`.
    unsafe { oracle_output_end_data_capture_fixed_differs(script) }
}

/// The inputs where the moved reset is seen (#7086): a live output asked to
/// signal (the public entry, or the internal one with the signal), whose
/// capture a delay restart does not hold, with a code that is not success.
fn intentional(s: &Script) -> bool {
    let held = s.active != 0 && s.data_active != 0 && s.delay_active != 0 && s.restart_refs != 0;
    s.null == 0 && s.mode != 1 && !held && s.stop_code != 0
}

/// One input: the Rust matches the fixed copy; outside [`intentional`] it
/// matches the verbatim original too, and the two copies agree exactly
/// there.
fn check(script: &Script) -> Result<(), String> {
    if fixed_probe(script) != 0 {
        return Err(format!("fixed copy: {script:?}"));
    }
    let differs = fixed_differs(script);
    if (differs & 1 != 0) != intentional(script) || differs & 2 != 0 {
        return Err(format!("intentional inputs: {differs} {script:?}"));
    }
    if !intentional(script) && probe(script) != 0 {
        return Err(format!("original: {script:?}"));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn script(
    null: u8,
    mode: u8,
    bits: u8,
    flags: u32,
    restart_refs: i32,
    create_ret: i32,
    stop_code: i32,
) -> Script {
    Script {
        null,
        mode,
        starting: bits & 1,
        active: (bits >> 1) & 1,
        data_active: (bits >> 2) & 1,
        delay_active: (bits >> 3) & 1,
        delay_capturing: (bits >> 4) & 1,
        end_thread_active: (bits >> 5) & 1,
        end_thread_joinable: (bits >> 6) & 1,
        in_progress: (bits >> 7) & 1,
        flags,
        restart_refs,
        create_ret,
        stop_code,
        ..Script::default()
    }
}

/// A NULL output and a live one; each entry; every state; raw, encoded,
/// video and all flags; no, one and negative restart references; a thread
/// start that works and one that fails; success and a failure code.
fn grid() -> impl Iterator<Item = Script> {
    (0..2u8).flat_map(|null| {
        (0..3u8).flat_map(move |mode| {
            (0..=255u8).flat_map(move |bits| {
                [
                    0,
                    OBS_OUTPUT_ENCODED,
                    OBS_OUTPUT_VIDEO,
                    OBS_OUTPUT_ENCODED | OBS_OUTPUT_VIDEO,
                    u32::MAX,
                ]
                .into_iter()
                .flat_map(move |flags| {
                    [0, 1, -1].into_iter().flat_map(move |refs| {
                        [0, 11].into_iter().flat_map(move |ret| {
                            [0, -4]
                                .into_iter()
                                .map(move |code| script(null, mode, bits, flags, refs, ret, code))
                        })
                    })
                })
            })
        })
    })
}

#[test]
fn layouts_match_c() {
    // SAFETY: reads constants.
    let (script, calldata) = unsafe {
        (
            oracle_output_end_data_capture_script_size(),
            oracle_output_end_data_capture_calldata_size(),
        )
    };
    assert_eq!(script, size_of::<Script>());
    assert_eq!(calldata, size_of::<Calldata>());
}

#[test]
fn every_call_matches_c() {
    if !super::isolated(concat!(module_path!(), "::every_call_matches_c")) {
        return;
    }
    let mut excluded = 0usize;
    for script in grid() {
        if let Err(e) = check(&script) {
            panic!("{e}");
        }
        excluded += usize::from(intentional(&script));
    }
    // Both entries that signal, every live state but a held capture, and
    // the failure code: some, not all.
    assert!(excluded > 0 && excluded < grid().count() / 4, "{excluded}");
}

/// Each planted mutant of the original differs from it on some call of the
/// grid.
#[test]
fn planted_mutants_are_caught() {
    if !super::isolated(concat!(module_path!(), "::planted_mutants_are_caught")) {
        return;
    }
    // SAFETY: reads a constant.
    let count = unsafe { oracle_output_end_data_capture_mutants() };
    assert_eq!(count, 20);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_output_end_data_capture_mutant_probe(index, &script) };
                result & 1 != 0
            }),
            "mutant {index} survived"
        );
    }
}

#[test]
fn random_calls_match_c() {
    if !super::isolated(concat!(module_path!(), "::random_calls_match_c")) {
        return;
    }
    proptest!(ProptestConfig {
        cases: cases(256), failure_persistence: None,
        ..ProptestConfig::default()
    }, |(
        null in 0u8..2,
        mode in 0u8..3,
        bits in any::<u8>(),
        flags in any::<u32>(),
        refs in any::<i32>(),
        ret in prop_oneof![Just(0i32), any::<i32>()],
        code in any::<i32>(),
    )| {
        let script = script(null, mode, bits, flags, refs, ret, code);
        prop_assert_eq!(check(&script), Ok(()));
    });
}
