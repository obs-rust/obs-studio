//! Tier 3 (#6928): the verbatim C `output_reconnect()` against the Rust
//! export `obs_output_reconnect_attempt()`, over the same real-layout output
//! with scripted reconnect settings, retries, delay, stop event,
//! `delay_active` and `pthread_create()` result. The export runs the
//! production adapter; recording stand-ins for the stop event, the two
//! atomics, the capture end, the thread create, the log lines and the
//! "reconnect" signal log each step with its arguments and the output's
//! reconnect state when it ran (`reconnecting`, `delay_active`,
//! `reconnect_thread_active`, the retries, the delay and the stop code). A
//! started thread grows the delay at once, as its next attempt can (#7014);
//! the line and the signal carry the delay read before. The logs and that
//! state afterwards must match. Planted mutants of the
//! original run through the same fixture and must be caught.
//!
//! The thread is `output_threads.rs`'s (#7705), so here the Rust starts it
//! through the oracle's `pthread_create()` stand-in, with the flag set around
//! that call as the owner sets it. Intentional difference: after a failed
//! create the owner clears `reconnect_thread_active` at once, the original
//! after the warning ([`clear_at_once`]).
//!
//! Intentional difference (#7880): an output with a state that was told to stop
//! is not reconnected. The outputs here have none, and go as in the C.
use core::ffi::c_void;
use obs_output::ffi::output_reconnect_attempt::attempt_with;
use proptest::prelude::*;

type ReconnectFn = unsafe extern "C" fn(*mut c_void, bool);

const LOG_MAX: usize = 16;
const EVENT_TRY: u32 = 1;
const EVENT_RESET: u32 = 2;
const SET_RECONNECTING: u32 = 3;
const SET_DELAY_ACTIVE: u32 = 4;
const END_DATA_CAPTURE: u32 = 5;
const CREATE_THREAD: u32 = 6;
const LOG_FAILED: u32 = 7;
const LOG_RECONNECTING: u32 = 8;
const SIGNAL: u32 = 9;

const OBS_OUTPUT_DISCONNECTED: i32 = -5;
const MAX_MSEC: u32 = 15 * 60 * 1000;

/// `struct ora_input` of `oracle/output_reconnect_attempt.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Input {
    was_reconnecting: u32,
    stop_requested: u32,
    retry_sec: i32,
    retry_max: i32,
    retry_exp: f32,
    retries: i32,
    cur_msec: u32,
    delay_active: u32,
    create_ret: i32,
    stop_code: i32,
}

/// `struct ora_entry`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Entry {
    op: u32,
    ok: u32,
    arg: u32,
    reconnecting: u32,
    delay_active: u32,
    thread_active: u32,
    retries: i32,
    cur_msec: u32,
    stop_code: i32,
    pad: u32,
}

/// `struct ora_run`, compared field by field.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Run {
    log_count: u32,
    reconnecting: u32,
    delay_active: u32,
    thread_active: u32,
    retries: i32,
    cur_msec: u32,
    stop_code: i32,
    pad: u32,
    log: [Entry; LOG_MAX],
}

impl Run {
    fn entries(&self) -> &[Entry] {
        let n = usize::try_from(self.log_count).unwrap().min(LOG_MAX);
        &self.log[..n]
    }
    fn steps(&self) -> Vec<(u32, u32)> {
        self.entries().iter().map(|e| (e.op, e.arg)).collect()
    }
}

unsafe extern "C" {
    fn oracle_output_reconnect_attempt_layout(out: *mut usize);
    fn oracle_output_reconnect_attempt_run(
        fun: Option<ReconnectFn>,
        input: *const Input,
        run: *mut Run,
    );
    fn oracle_output_reconnect_attempt_start_thread(output: *mut c_void) -> bool;
    fn oracle_output_reconnect_attempt_mutants() -> u32;
    fn oracle_output_reconnect_attempt_mutant_run(index: u32, input: *const Input, run: *mut Run);
}

#[allow(clippy::too_many_arguments)]
fn input(
    was_reconnecting: bool,
    stop_requested: bool,
    retry_sec: i32,
    retry_max: i32,
    retry_exp: f32,
    retries: i32,
    cur_msec: u32,
    delay_active: bool,
    create_ret: i32,
) -> Input {
    Input {
        was_reconnecting: u32::from(was_reconnecting),
        stop_requested: u32::from(stop_requested),
        retry_sec,
        retry_max,
        retry_exp,
        retries,
        cur_msec,
        delay_active: u32::from(delay_active),
        create_ret,
        stop_code: 0,
    }
}

fn run(fun: Option<ReconnectFn>, case: &Input) -> Run {
    let mut out = Run::default();
    // SAFETY: the oracle builds the output itself; the function runs on this
    // thread over its stand-ins.
    unsafe { oracle_output_reconnect_attempt_run(fun, case, &raw mut out) };
    out
}

fn original(case: &Input) -> Run {
    run(None, case)
}

fn rust(case: &Input) -> Run {
    unsafe extern "C" fn attempt(output: *mut c_void, was_reconnecting: bool) {
        // SAFETY: the oracle passes its live real-layout output, which its
        // stand-in takes back.
        unsafe {
            attempt_with(output, was_reconnecting, || {
                oracle_output_reconnect_attempt_start_thread(output)
            });
        }
    }
    run(Some(attempt), case)
}

/// The original's run with the thread flag clear already at the warning.
fn clear_at_once(mut run: Run) -> Run {
    for entry in run.log.iter_mut().filter(|e| e.op == LOG_FAILED) {
        assert_eq!(entry.thread_active, 1);
        entry.thread_active = 0;
    }
    run
}

fn mutant(index: u32, case: &Input) -> Run {
    let mut out = Run::default();
    // SAFETY: as for `run`; the index is below the oracle's count.
    unsafe { oracle_output_reconnect_attempt_mutant_run(index, case, &raw mut out) };
    out
}

const RETRY_SECS: [i32; 3] = [0, 2, 900];
const RETRY_MAXES: [i32; 4] = [-1, 0, 1, 20];
const EXPS: [f32; 3] = [0.0, 1.5, 4.0];
const RETRIES: [i32; 4] = [0, 1, 19, 20];
const CUR_MSECS: [u32; 3] = [0, 2_000, MAX_MSEC];

/// Both reconnecting states, both stop answers, three delay settings, four
/// limits, three exponents, four retry counts, three delays, both
/// `delay_active` values and a created or failed thread.
fn grid() -> Vec<Input> {
    let mut out = Vec::new();
    for was in [false, true] {
        for stop in [false, true] {
            for retry_sec in RETRY_SECS {
                for retry_max in RETRY_MAXES {
                    for exp in EXPS {
                        for retries in RETRIES {
                            for cur in CUR_MSECS {
                                for delay in [false, true] {
                                    for create_ret in [0, 11] {
                                        out.push(input(
                                            was, stop, retry_sec, retry_max, exp, retries, cur,
                                            delay, create_ret,
                                        ));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

#[test]
fn layout_matches_c() {
    let mut out = [0usize; 3];
    // SAFETY: three slots.
    unsafe { oracle_output_reconnect_attempt_layout(out.as_mut_ptr()) };
    assert_eq!(out[0], size_of::<Input>());
    assert_eq!(out[1], size_of::<Entry>());
    assert_eq!(out[2], size_of::<Run>());
}

#[test]
fn rust_matches_the_original_over_the_grid() {
    for case in grid() {
        let c = original(&case);
        assert!(c.entries().iter().all(|e| e.ok == 1), "{case:?}: {c:?}");
        assert_eq!(rust(&case), clear_at_once(c), "{case:?}");
    }
}

#[test]
fn the_original_steps_are_what_tier_1_expects() {
    // A stop asked for while reconnecting: only reconnecting cleared.
    let c = original(&input(true, true, 2, 20, 1.5, 3, 4_500, false, 0));
    assert_eq!(c.steps(), [(EVENT_TRY, 0), (SET_RECONNECTING, 0)]);
    assert_eq!((c.retries, c.cur_msec, c.stop_code), (3, 4_500, 0));

    // A first attempt: reconnecting, the event reset, the flag before the
    // create, then the line with the first delay and the signal.
    let c = original(&input(false, true, 2, 20, 1.5, 7, 99, false, 0));
    assert_eq!(
        c.steps(),
        [
            (SET_RECONNECTING, 1),
            (EVENT_RESET, 0),
            (CREATE_THREAD, 0),
            (LOG_RECONNECTING, 2_000),
            (SIGNAL, 2_000),
        ]
    );
    let create = c.log[2];
    assert_eq!(
        (
            create.thread_active,
            create.retries,
            create.cur_msec,
            create.stop_code
        ),
        (1, 1, 2_000, OBS_OUTPUT_DISCONNECTED)
    );
    assert_eq!((c.reconnecting, c.thread_active, c.retries), (1, 1, 1));

    // A later attempt grows the delay.
    let c = original(&input(true, false, 2, 20, 1.5, 1, 2_000, false, 0));
    assert_eq!(
        c.steps(),
        [
            (EVENT_TRY, 0),
            (CREATE_THREAD, 0),
            (LOG_RECONNECTING, 3_000),
            (SIGNAL, 3_000)
        ]
    );
    assert_eq!(c.retries, 2);

    // Past the limit: the code, reconnecting and delay_active cleared, the
    // capture ended, no thread.
    let c = original(&input(true, false, 2, 20, 1.5, 20, 5_000, true, 0));
    assert_eq!(
        c.steps(),
        [
            (EVENT_TRY, 0),
            (SET_RECONNECTING, 0),
            (SET_DELAY_ACTIVE, 0),
            (END_DATA_CAPTURE, 0)
        ]
    );
    assert_eq!(c.log[1].stop_code, OBS_OUTPUT_DISCONNECTED);
    assert_eq!((c.delay_active, c.thread_active), (0, 0));

    // A failed create: the warning, the flag and reconnecting cleared, no
    // signal.
    let c = original(&input(false, false, 2, 20, 1.5, 0, 0, false, 11));
    assert_eq!(
        c.steps()[2..],
        [(CREATE_THREAD, 0), (LOG_FAILED, 0), (SET_RECONNECTING, 0)]
    );
    assert_eq!(c.log[4].thread_active, 0);
    assert_eq!((c.reconnecting, c.thread_active), (0, 0));
}

#[test]
fn every_planted_mutant_is_caught() {
    // SAFETY: no arguments.
    let count = unsafe { oracle_output_reconnect_attempt_mutants() };
    assert_eq!(count, 15);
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
        was in any::<bool>(),
        stop in any::<bool>(),
        // The C first delay is (uint32_t)(retry_sec * 1000), defined and
        // unclamped only up to the 15-minute cap the Rust clamps to.
        retry_sec in 0i32..=900,
        retry_max in any::<i32>(),
        // A negative or non-finite product has no defined C conversion.
        exp in 0.0f32..=16.0,
        retries in 0i32..i32::MAX,
        cur in 0u32..=MAX_MSEC,
        delay in any::<bool>(),
        create_ret in prop_oneof![Just(0i32), 1i32..=200],
    ) {
        let case = input(was, stop, retry_sec, retry_max, exp, retries, cur, delay, create_ret);
        prop_assert_eq!(rust(&case), clear_at_once(original(&case)));
    }
}
