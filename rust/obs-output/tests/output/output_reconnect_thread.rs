//! Tier 1 (#6944): `reconnect_thread()` on a recording model of its steps.
//! The thread waits the retry delay on the stop event; only a timeout goes
//! on, to wait 10 ms at a time for a capture still ending (#6685) and then
//! start the output. A stop clears `reconnecting`. The flag and the end of
//! the thread are its owner's (`output_threads.rs`, #7705). A proptest runs
//! any script over a model of the C.
use obs_output::output_reconnect_thread::{
    CAPTURE_END_STEP_MSEC, ReconnectThreadFields, reconnect_thread, wait_capture_end,
};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    ReadCurMsec,
    Wait(u32),
    CaptureEnding,
    Start,
    StopRequested,
    ClearReconnecting,
}

#[derive(Clone, Debug, Default)]
struct Model {
    cur_msec: u32,
    /// Each wait's answer (true: timed out); then the event is set.
    waits: Vec<bool>,
    /// `data_capture_ending()` answers true this many times.
    ending: u32,
    stop: bool,
    ops: Vec<Op>,
}

impl Model {
    fn new(waits: &[bool], ending: u32, stop: bool) -> Self {
        Self {
            cur_msec: 2_000,
            waits: waits.to_vec(),
            ending,
            stop,
            ops: Vec::new(),
        }
    }
}

impl ReconnectThreadFields for Model {
    fn retry_cur_msec(&mut self) -> u32 {
        self.ops.push(Op::ReadCurMsec);
        self.cur_msec
    }
    fn wait_timed_out(&mut self, msec: u32) -> bool {
        self.ops.push(Op::Wait(msec));
        if self.waits.is_empty() {
            false
        } else {
            self.waits.remove(0)
        }
    }
    fn capture_ending(&mut self) -> bool {
        self.ops.push(Op::CaptureEnding);
        if self.ending > 0 {
            self.ending -= 1;
            true
        } else {
            false
        }
    }
    fn actual_start(&mut self) {
        self.ops.push(Op::Start);
    }
    fn stop_requested(&mut self) -> bool {
        self.ops.push(Op::StopRequested);
        self.stop
    }
    fn clear_reconnecting(&mut self) {
        self.ops.push(Op::ClearReconnecting);
    }
}

use Op::*;

fn run(m: &mut Model) -> Vec<Op> {
    reconnect_thread(m);
    m.ops.clone()
}

#[test]
fn the_delay_runs_out_and_the_output_starts() {
    let mut m = Model::new(&[true], 0, false);
    assert_eq!(
        run(&mut m),
        [
            ReadCurMsec,
            Wait(2_000),
            CaptureEnding,
            Start,
            StopRequested,
        ]
    );
}

#[test]
fn the_wait_is_the_delay_the_output_holds() {
    let mut m = Model::new(&[true], 0, false);
    m.cur_msec = 900_000;
    assert_eq!(run(&mut m)[1], Wait(900_000));
}

#[test]
fn a_stop_during_the_delay_skips_the_start() {
    let mut m = Model::new(&[false], 0, true);
    assert_eq!(
        run(&mut m),
        [ReadCurMsec, Wait(2_000), StopRequested, ClearReconnecting,]
    );
}

#[test]
fn a_failed_wait_skips_the_start_and_keeps_reconnecting() {
    // The event wait failing is not a timeout; the event is not set.
    let mut m = Model::new(&[false], 0, false);
    assert_eq!(run(&mut m), [ReadCurMsec, Wait(2_000), StopRequested,]);
}

#[test]
fn a_capture_still_ending_is_waited_for_in_steps() {
    let mut m = Model::new(&[true, true, true], 2, false);
    let ops = run(&mut m);
    assert_eq!(
        ops[..8],
        [
            ReadCurMsec,
            Wait(2_000),
            CaptureEnding,
            Wait(CAPTURE_END_STEP_MSEC),
            CaptureEnding,
            Wait(CAPTURE_END_STEP_MSEC),
            CaptureEnding,
            Start,
        ]
    );
    assert_eq!(CAPTURE_END_STEP_MSEC, 10);
}

#[test]
fn a_stop_while_the_capture_ends_skips_the_start() {
    let mut m = Model::new(&[true, true, false], 5, true);
    assert_eq!(
        run(&mut m),
        [
            ReadCurMsec,
            Wait(2_000),
            CaptureEnding,
            Wait(10),
            CaptureEnding,
            Wait(10),
            StopRequested,
            ClearReconnecting,
        ]
    );
}

#[test]
fn wait_capture_end_answers() {
    assert!(wait_capture_end(&mut Model::new(&[], 0, false)));
    assert!(wait_capture_end(&mut Model::new(&[true], 1, false)));
    assert!(!wait_capture_end(&mut Model::new(&[false], 1, false)));
    assert!(!wait_capture_end(&mut Model::new(&[true, false], 3, false)));
}

#[test]
fn a_stop_that_comes_after_the_start_is_still_seen() {
    // The delay ran out and the output started, then a stop set the event:
    // reconnecting cleared.
    let mut m = Model::new(&[true], 0, true);
    assert_eq!(run(&mut m)[3..], [Start, StopRequested, ClearReconnecting,]);
}

/// The C, step for step, up to the end of the thread.
fn model_of_c(waits: &[bool], ending: u32, stop: bool) -> Vec<Op> {
    let mut waits = waits.iter().copied();
    let mut next_wait = || waits.next().unwrap_or(false);
    let mut ending = ending;
    let mut ops = vec![ReadCurMsec, Wait(2_000)];
    if next_wait() {
        let mut ended = true;
        loop {
            ops.push(CaptureEnding);
            if ending == 0 {
                break;
            }
            ending -= 1;
            ops.push(Wait(10));
            if !next_wait() {
                ended = false;
                break;
            }
        }
        if ended {
            ops.push(Start);
        }
    }
    ops.push(StopRequested);
    if stop {
        ops.push(ClearReconnecting);
    }
    ops
}

proptest! {
    #[test]
    fn any_script_runs_as_the_c(
        waits in prop::collection::vec(any::<bool>(), 0..8),
        ending in 0u32..8,
        stop in any::<bool>(),
    ) {
        let mut m = Model::new(&waits, ending, stop);
        prop_assert_eq!(run(&mut m), model_of_c(&waits, ending, stop));
    }
}
