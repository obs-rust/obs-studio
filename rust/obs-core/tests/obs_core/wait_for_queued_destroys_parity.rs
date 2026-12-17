//! Tier 3: the original C `obs_wait_for_queued_destroys()`
//! (`oracle/wait_for_queued_destroys.c`) against the Rust
//! [`wait_for_queued_destroys`], both over the oracle's recording queue.
//!
//! The oracle compiles the unmodified
//! `libobs/obs-wait-for-queued-destroys.c.h` over a fixture holding one real
//! `struct obs_core`, whose `destruction_task_thread` is a sentinel handle,
//! and replaces `os_task_queue_inside()` and `os_task_queue_wait()` with
//! doubles. The script says whether the caller is inside the queue and what
//! each wait answers, and always ends in false. Both sides get the same
//! script and record the same trace: 'o' for the one core read, 'i' for the
//! inside check and 'w' for each wait, in order.
//!
//! Compared: the trace, the number of waits, and that no double was given a
//! queue other than the one the core read returned or asked past the script.
//! Scenarios: inside true; inside false with the first wait false; runs of
//! one, two, three and eight true waits; and an empty script. The property
//! test drives any short script.
//!
//! Excluded: an uninitialized core, a NULL `destruction_task_thread` and a
//! concurrent queue change, outside the original's contract. No intentional
//! differences.
use core::ffi::{CStr, c_char, c_void};
use obs_core::wait_for_queued_destroys::{Host, wait_for_queued_destroys};
use proptest::prelude::*;
use std::panic;

/// The trace buffer size the oracle's fixture uses.
const TRACE: usize = 160;

type Entry = unsafe extern "C" fn();

unsafe extern "C" {
    fn oracle_wait_for_queued_destroys_probe(
        candidate: Entry,
        inside: bool,
        waits: *const bool,
        wait_count: usize,
        trace: *mut c_char,
        trace_size: usize,
    ) -> u32;
    fn oracle_wait_for_queued_destroys_original(
        inside: bool,
        waits: *const bool,
        wait_count: usize,
        trace: *mut c_char,
        trace_size: usize,
    ) -> usize;
    fn oracle_wait_for_queued_destroys_queue() -> *mut c_void;
    fn oracle_wait_for_queued_destroys_inside(queue: *mut c_void) -> bool;
    fn oracle_wait_for_queued_destroys_wait(queue: *mut c_void) -> bool;
}

/// The Rust side's [`Host`]: the oracle's recording queue doubles.
struct OracleHost;

impl Host for OracleHost {
    type Queue = *mut c_void;

    fn destruction_queue(&mut self) -> *mut c_void {
        // SAFETY: the oracle owns this thread's fixture and traces the read.
        unsafe { oracle_wait_for_queued_destroys_queue() }
    }

    fn inside(&mut self, queue: *mut c_void) -> bool {
        // SAFETY: `queue` came from the oracle's queue read.
        unsafe { oracle_wait_for_queued_destroys_inside(queue) }
    }

    fn wait(&mut self, queue: *mut c_void) -> bool {
        // SAFETY: `queue` came from the oracle's queue read.
        unsafe { oracle_wait_for_queued_destroys_wait(queue) }
    }
}

/// The entry point as the probe takes it.
///
/// RED's `todo!()` panics; catching it keeps the panic from unwinding across
/// the `extern "C"` boundary, so the probe records the empty trace and the
/// test fails on its assertion instead.
unsafe extern "C" fn candidate() {
    let _ = panic::catch_unwind(|| wait_for_queued_destroys(&mut OracleHost));
}

/// The probe's difference bits and the candidate's trace for one case.
fn probe(candidate: Entry, inside: bool, waits: &[bool]) -> (u32, String) {
    let mut trace = [0 as c_char; TRACE];
    // SAFETY: `waits` is valid for `waits.len()` entries and outlives the
    // call; the fixture is the oracle's and per thread; `trace` is writable
    // for `TRACE` bytes and the oracle NUL-terminates what it writes.
    let diff = unsafe {
        oracle_wait_for_queued_destroys_probe(
            candidate,
            inside,
            waits.as_ptr(),
            waits.len(),
            trace.as_mut_ptr(),
            trace.len(),
        )
    };
    (diff, trace_text(&trace))
}

/// The original's wait count and trace for one case.
fn original(inside: bool, waits: &[bool]) -> (usize, String) {
    let mut trace = [0 as c_char; TRACE];
    // SAFETY: as in `probe`.
    let wait_calls = unsafe {
        oracle_wait_for_queued_destroys_original(
            inside,
            waits.as_ptr(),
            waits.len(),
            trace.as_mut_ptr(),
            trace.len(),
        )
    };
    (wait_calls, trace_text(&trace))
}

/// The oracle's NUL-terminated trace as text.
fn trace_text(trace: &[c_char; TRACE]) -> String {
    // SAFETY: the oracle NUL-terminates the trace it writes.
    unsafe { CStr::from_ptr(trace.as_ptr()) }
        .to_str()
        .unwrap()
        .to_owned()
}

struct Scenario {
    what: &'static str,
    inside: bool,
    waits: &'static [bool],
    trace: &'static str,
    wait_calls: usize,
}

const SCENARIOS: &[Scenario] = &[
    Scenario {
        what: "inside true returns without waiting",
        inside: true,
        waits: &[true, false],
        trace: "oi",
        wait_calls: 0,
    },
    Scenario {
        what: "inside false, the first wait false",
        inside: false,
        waits: &[false],
        trace: "oiw",
        wait_calls: 1,
    },
    Scenario {
        what: "inside false, one true then false",
        inside: false,
        waits: &[true, false],
        trace: "oiww",
        wait_calls: 2,
    },
    Scenario {
        what: "inside false, two true then false",
        inside: false,
        waits: &[true, true, false],
        trace: "oiwww",
        wait_calls: 3,
    },
    Scenario {
        what: "inside false, three true then false",
        inside: false,
        waits: &[true, true, true, false],
        trace: "oiwwww",
        wait_calls: 4,
    },
    Scenario {
        what: "inside false, an empty script waits once",
        inside: false,
        waits: &[],
        trace: "oiw",
        wait_calls: 1,
    },
    Scenario {
        what: "inside false, eight true waits then false",
        inside: false,
        waits: &[true, true, true, true, true, true, true, true, false],
        trace: "oiwwwwwwwww",
        wait_calls: 9,
    },
];

#[test]
fn original_c_is_the_characterized_wait() {
    for scenario in SCENARIOS {
        assert_eq!(
            original(scenario.inside, scenario.waits),
            (scenario.wait_calls, scenario.trace.to_owned()),
            "{}",
            scenario.what
        );
    }
}

#[test]
fn parity_every_scenario() {
    for scenario in SCENARIOS {
        let (diff, trace) = probe(candidate, scenario.inside, scenario.waits);
        assert_eq!(diff, 0, "{}: candidate trace {trace:?}", scenario.what);
        assert_eq!(trace, scenario.trace, "{}", scenario.what);
    }
}

#[test]
fn a_script_too_long_for_the_fixture_is_refused() {
    let long = [false; 64];
    assert_eq!(probe(candidate, false, &long), (0x100, String::new()));
    assert_eq!(original(false, &long), (0, String::new()));
}

proptest! {
    #![proptest_config(ProptestConfig { cases: obs_c_oracle::parity::cases(256), failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn any_wait_script_matches_original_c(
        inside in any::<bool>(),
        mut script in proptest::collection::vec(any::<bool>(), 0..=16),
    ) {
        script.push(false);
        prop_assert_eq!(probe(candidate, inside, &script).0, 0);
    }
}
