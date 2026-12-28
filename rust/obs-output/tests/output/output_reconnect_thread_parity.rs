//! Tier 3 (#6944): the verbatim C `reconnect_thread()` and
//! `reconnect_wait_capture_end()` against the Rust `run_attempt()`, on the
//! calling thread over the same
//! real-layout output with a scripted retry delay, stop event (each wait's
//! answer and the final try), capture end and thread identity. The export
//! runs the production adapter; recording stand-ins for the two event calls,
//! `data_capture_ending()`, `obs_output_actual_start()`, the atomic store and
//! the three pthread calls log each step with its arguments and the output's
//! `reconnecting` and `reconnect_thread_active` when it ran. The logs and
//! that state afterwards must match. Planted mutants of the original run
//! through the same fixture and must be caught.
//!
//! Intentional difference (#7705): the original ends with its own thread
//! (`pthread_equal()`, the plain clear of `reconnect_thread_active`,
//! `pthread_detach()`). In Rust the thread's owner does that, and joins it,
//! so those steps and that flag are left out of the comparison
//! ([`without_the_thread`]); `output_threads.rs` has their tests.
use core::ffi::c_void;
use obs_output::ffi::output_reconnect_thread::run_attempt;
use proptest::prelude::*;

type ThreadFn = unsafe extern "C" fn(*mut c_void);

const LOG_MAX: usize = 24;
const WAITS: usize = 6;

const WAIT: u32 = 1;
const CAPTURE_ENDING: u32 = 2;
const START: u32 = 3;
const EVENT_TRY: u32 = 4;
const SET_RECONNECTING: u32 = 5;
const EQUAL: u32 = 6;
const DETACH: u32 = 7;

const SIGNALLED: u32 = 0;
const TIMED_OUT: u32 = 1;
const FAILED: u32 = 2;

/// `struct ora_input` of `oracle/output_reconnect_thread.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Input {
    cur_msec: u32,
    waits: [u32; WAITS],
    ending: u32,
    stop_requested: u32,
    is_current: u32,
    reconnecting: u32,
    thread_active: u32,
}

/// `struct ora_entry`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Entry {
    op: u32,
    ok: u32,
    arg: u32,
    reconnecting: u32,
    thread_active: u32,
}

/// `struct ora_run`, compared field by field.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Run {
    log_count: u32,
    reconnecting: u32,
    thread_active: u32,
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
    fn oracle_output_reconnect_thread_layout(out: *mut usize);
    fn oracle_output_reconnect_thread_run(
        fun: Option<ThreadFn>,
        input: *const Input,
        run: *mut Run,
    );
    fn oracle_output_reconnect_thread_mutants() -> u32;
    fn oracle_output_reconnect_thread_mutant_run(index: u32, input: *const Input, run: *mut Run);
}

#[allow(clippy::too_many_arguments)]
fn input(
    cur_msec: u32,
    waits: [u32; WAITS],
    ending: u32,
    stop: bool,
    is_current: bool,
    reconnecting: bool,
    thread_active: bool,
) -> Input {
    Input {
        cur_msec,
        waits,
        ending,
        stop_requested: u32::from(stop),
        is_current: u32::from(is_current),
        reconnecting: u32::from(reconnecting),
        thread_active: u32::from(thread_active),
    }
}

fn run(fun: Option<ThreadFn>, case: &Input) -> Run {
    let mut out = Run::default();
    // SAFETY: the oracle builds the output itself; the function runs on this
    // thread over its stand-ins.
    unsafe { oracle_output_reconnect_thread_run(fun, case, &raw mut out) };
    out
}

fn original(case: &Input) -> Run {
    run(None, case)
}

fn rust(case: &Input) -> Run {
    unsafe extern "C" fn attempt(output: *mut c_void) {
        // SAFETY: the oracle passes its live real-layout output.
        unsafe { run_attempt(output) };
    }
    run(Some(attempt), case)
}

/// A run without the steps and the flag of the thread itself.
fn without_the_thread(run: Run) -> Run {
    let mut out = Run {
        thread_active: 0,
        log: [Entry::default(); LOG_MAX],
        ..run
    };
    let kept = run
        .entries()
        .iter()
        .filter(|e| e.op != EQUAL && e.op != DETACH);
    out.log_count = 0;
    for (slot, entry) in out.log.iter_mut().zip(kept) {
        *slot = Entry {
            thread_active: 0,
            ..*entry
        };
        out.log_count += 1;
    }
    out
}

fn mutant(index: u32, case: &Input) -> Run {
    let mut out = Run::default();
    // SAFETY: as for `run`; the index is below the oracle's count.
    unsafe { oracle_output_reconnect_thread_mutant_run(index, case, &raw mut out) };
    out
}

/// Every answer for the delay wait and the first two capture waits (the
/// rest time out), up to three captures still ending, both stop answers,
/// both thread identities and every starting pair of flags.
fn grid() -> Vec<Input> {
    let answers = [SIGNALLED, TIMED_OUT, FAILED];
    let mut out = Vec::new();
    for cur in [0, 2_000, u32::MAX] {
        for first in answers {
            for second in answers {
                for third in answers {
                    let waits = [first, second, third, TIMED_OUT, TIMED_OUT, TIMED_OUT];
                    for ending in 0..=3 {
                        for stop in [false, true] {
                            for current in [false, true] {
                                for reconnecting in [false, true] {
                                    for active in [false, true] {
                                        out.push(input(
                                            cur,
                                            waits,
                                            ending,
                                            stop,
                                            current,
                                            reconnecting,
                                            active,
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
    unsafe { oracle_output_reconnect_thread_layout(out.as_mut_ptr()) };
    assert_eq!(out[0], size_of::<Input>());
    assert_eq!(out[1], size_of::<Entry>());
    assert_eq!(out[2], size_of::<Run>());
}

#[test]
fn rust_matches_the_original_over_the_grid() {
    for case in grid() {
        let c = original(&case);
        assert!(c.entries().iter().all(|e| e.ok == 1), "{case:?}: {c:?}");
        let rust = rust(&case);
        assert!(
            !rust
                .entries()
                .iter()
                .any(|e| [EQUAL, DETACH].contains(&e.op))
        );
        assert_eq!(without_the_thread(rust), without_the_thread(c), "{case:?}");
    }
}

#[test]
fn the_original_steps_are_what_tier_1_expects() {
    const T: u32 = TIMED_OUT;
    // The delay runs out with no capture ending: the start, then the flag
    // cleared on this thread and the detach.
    let c = original(&input(2_000, [T; WAITS], 0, false, true, true, true));
    assert_eq!(
        c.steps(),
        [
            (WAIT, 2_000),
            (CAPTURE_ENDING, 0),
            (START, 0),
            (EVENT_TRY, 0),
            (EQUAL, 0),
            (DETACH, 0),
        ]
    );
    assert_eq!(c.log[5].thread_active, 0);
    assert_eq!((c.reconnecting, c.thread_active), (1, 0));

    // A stop during the delay: no start, reconnecting cleared, and the
    // detach as ever (#7653).
    let c = original(&input(2_000, [SIGNALLED; WAITS], 0, true, true, true, true));
    assert_eq!(
        c.steps(),
        [
            (WAIT, 2_000),
            (EVENT_TRY, 0),
            (SET_RECONNECTING, 0),
            (EQUAL, 0),
            (DETACH, 0),
        ]
    );
    assert_eq!((c.reconnecting, c.thread_active), (0, 0));

    // A capture still ending twice: two 10 ms waits, then the start.
    let c = original(&input(500, [T; WAITS], 2, false, false, true, true));
    assert_eq!(
        c.steps()[..7],
        [
            (WAIT, 500),
            (CAPTURE_ENDING, 0),
            (WAIT, 10),
            (CAPTURE_ENDING, 0),
            (WAIT, 10),
            (CAPTURE_ENDING, 0),
            (START, 0),
        ]
    );
    // Another thread is current: its flag stays.
    assert_eq!(c.thread_active, 1);

    // A stop during the capture wait: no start.
    let c = original(&input(
        500,
        [T, SIGNALLED, T, T, T, T],
        3,
        true,
        true,
        true,
        true,
    ));
    assert_eq!(
        c.steps(),
        [
            (WAIT, 500),
            (CAPTURE_ENDING, 0),
            (WAIT, 10),
            (EVENT_TRY, 0),
            (SET_RECONNECTING, 0),
            (EQUAL, 0),
            (DETACH, 0),
        ]
    );
}

#[test]
fn every_planted_mutant_is_caught() {
    // SAFETY: no arguments.
    let count = unsafe { oracle_output_reconnect_thread_mutants() };
    assert_eq!(count, 11);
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
        cur in any::<u32>(),
        waits in prop::array::uniform6(0u32..3),
        ending in 0u32..8,
        stop in any::<bool>(),
        current in any::<bool>(),
        reconnecting in any::<bool>(),
        active in any::<bool>(),
    ) {
        let case = input(cur, waits, ending, stop, current, reconnecting, active);
        prop_assert_eq!(
            without_the_thread(rust(&case)),
            without_the_thread(original(&case))
        );
    }
}
