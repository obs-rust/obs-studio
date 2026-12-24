//! Tier 1 (#6944): `reconnect_thread()` on a recording model of its steps.
//! The thread waits the retry delay on the stop event; only a timeout goes
//! on, to wait 10 ms at a time for a capture still ending (#6685) and then
//! start the output. A stop clears `reconnecting`; the thread flag is
//! cleared only while this thread is the current one (#6503); the thread
//! detaches itself last, also after a stop: the stop waits for it and joins
//! nothing (#7653). A proptest runs any script over a model of the C.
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
    IsCurrent,
    ClearThreadActive,
    Detach,
}

#[derive(Clone, Debug, Default)]
struct Model {
    cur_msec: u32,
    /// Each wait's answer (true: timed out); then the event is set.
    waits: Vec<bool>,
    /// `data_capture_ending()` answers true this many times.
    ending: u32,
    stop: bool,
    current: bool,
    ops: Vec<Op>,
}

impl Model {
    fn new(waits: &[bool], ending: u32, stop: bool, current: bool) -> Self {
        Self {
            cur_msec: 2_000,
            waits: waits.to_vec(),
            ending,
            stop,
            current,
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
    fn is_current_thread(&mut self) -> bool {
        self.ops.push(Op::IsCurrent);
        self.current
    }
    fn clear_thread_active(&mut self) {
        self.ops.push(Op::ClearThreadActive);
    }
    fn detach_self(&mut self) {
        self.ops.push(Op::Detach);
    }
}

use Op::*;

fn run(m: &mut Model) -> Vec<Op> {
    reconnect_thread(m);
    m.ops.clone()
}

#[test]
fn the_delay_runs_out_and_the_output_starts() {
    let mut m = Model::new(&[true], 0, false, true);
    assert_eq!(
        run(&mut m),
        [
            ReadCurMsec,
            Wait(2_000),
            CaptureEnding,
            Start,
            StopRequested,
            IsCurrent,
            ClearThreadActive,
            Detach,
        ]
    );
}

#[test]
fn the_wait_is_the_delay_the_output_holds() {
    let mut m = Model::new(&[true], 0, false, true);
    m.cur_msec = 900_000;
    assert_eq!(run(&mut m)[1], Wait(900_000));
}

#[test]
fn a_stop_during_the_delay_skips_the_start_but_not_the_detach() {
    let mut m = Model::new(&[false], 0, true, true);
    assert_eq!(
        run(&mut m),
        [
            ReadCurMsec,
            Wait(2_000),
            StopRequested,
            ClearReconnecting,
            IsCurrent,
            ClearThreadActive,
            Detach,
        ]
    );
}

#[test]
fn a_failed_wait_skips_the_start_but_with_no_stop_still_detaches() {
    // The event wait failing is not a timeout; the event is not set.
    let mut m = Model::new(&[false], 0, false, true);
    assert_eq!(
        run(&mut m),
        [
            ReadCurMsec,
            Wait(2_000),
            StopRequested,
            IsCurrent,
            ClearThreadActive,
            Detach,
        ]
    );
}

#[test]
fn a_capture_still_ending_is_waited_for_in_steps() {
    let mut m = Model::new(&[true, true, true], 2, false, true);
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
    let mut m = Model::new(&[true, true, false], 5, true, true);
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
            IsCurrent,
            ClearThreadActive,
            Detach,
        ]
    );
}

#[test]
fn wait_capture_end_answers() {
    assert!(wait_capture_end(&mut Model::new(&[], 0, false, true)));
    assert!(wait_capture_end(&mut Model::new(&[true], 1, false, true)));
    assert!(!wait_capture_end(&mut Model::new(&[false], 1, false, true)));
    assert!(!wait_capture_end(&mut Model::new(
        &[true, false],
        3,
        false,
        true
    )));
}

#[test]
fn another_current_thread_keeps_its_flag() {
    let mut m = Model::new(&[true], 0, false, false);
    let ops = run(&mut m);
    assert!(!ops.contains(&ClearThreadActive));
    assert_eq!(ops.last(), Some(&Detach));

    let mut m = Model::new(&[false], 0, true, false);
    assert_eq!(
        run(&mut m)[2..],
        [StopRequested, ClearReconnecting, IsCurrent, Detach]
    );
}

#[test]
fn a_stop_that_comes_after_the_start_is_still_seen() {
    // The delay ran out and the output started, then a stop set the event:
    // reconnecting cleared.
    let mut m = Model::new(&[true], 0, true, true);
    assert_eq!(
        run(&mut m)[3..],
        [
            Start,
            StopRequested,
            ClearReconnecting,
            IsCurrent,
            ClearThreadActive,
            Detach,
        ]
    );
}

/// The C, step for step.
fn model_of_c(waits: &[bool], ending: u32, stop: bool, current: bool) -> Vec<Op> {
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
    ops.push(IsCurrent);
    if current {
        ops.push(ClearThreadActive);
    }
    ops.push(Detach);
    ops
}

proptest! {
    #[test]
    fn any_script_runs_as_the_c(
        waits in prop::collection::vec(any::<bool>(), 0..8),
        ending in 0u32..8,
        stop in any::<bool>(),
        current in any::<bool>(),
    ) {
        let mut m = Model::new(&waits, ending, stop, current);
        prop_assert_eq!(run(&mut m), model_of_c(&waits, ending, stop, current));
    }
}
