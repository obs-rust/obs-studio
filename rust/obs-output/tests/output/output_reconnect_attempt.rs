//! Tier 1 (#6928): `output_reconnect()` on a recording model of its steps.
//! A stop asked for while reconnecting only clears `reconnecting`; a first
//! attempt sets the first delay and zeroes the retries; past the limit the
//! output stops as disconnected, clears `reconnecting` and an active delay
//! and ends its capture; otherwise a first attempt marks it reconnecting and
//! resets the stop event, the delay grows from the second retry on, the
//! retries go up and the stop code is set before the
//! thread is created. A failed create warns and clears
//! `reconnecting`; a created thread logs the line and signals "reconnect",
//! both with the delay read before the thread started, which its next attempt
//! can grow (#7014). A proptest runs any state over a model of the C.
use obs_output::output_reconnect::{MAX_MSEC, OBS_OUTPUT_DISCONNECTED};
use obs_output::output_reconnect_attempt::{ReconnectAttemptFields, output_reconnect};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    SetReconnecting(bool),
    SetRetries(i32),
    SetCurMsec(u32),
    SetStopCode(i32),
    ClearDelayActive,
    EndDataCapture,
    ResetStopEvent,
    StartThread,
    LogCreateFailed,
    LogReconnecting(u32),
    SignalReconnect(u32),
}

#[derive(Clone, Debug, PartialEq)]
struct Model {
    stop_requested: bool,
    retry_sec: i32,
    retry_max: i32,
    retry_exp: f32,
    retries: i32,
    cur_msec: u32,
    delay_active: bool,
    create_ok: bool,
    reconnecting: bool,
    /// The delay a reconnect attempt racing on the new thread stores as
    /// soon as the thread exists (#7014).
    racing_msec: Option<u32>,
    /// A stop came since the start (#7880).
    told_to_stop: bool,
    ops: Vec<Op>,
    stop_reads: usize,
}

impl Model {
    fn new() -> Self {
        Self {
            stop_requested: false,
            retry_sec: 2,
            retry_max: 20,
            retry_exp: 1.5,
            retries: 0,
            cur_msec: 0,
            delay_active: false,
            create_ok: true,
            reconnecting: false,
            racing_msec: None,
            told_to_stop: false,
            ops: Vec::new(),
            stop_reads: 0,
        }
    }
}

impl ReconnectAttemptFields for Model {
    fn stop_requested(&mut self) -> bool {
        self.stop_reads += 1;
        self.stop_requested
    }
    fn set_reconnecting(&mut self, value: bool) {
        self.reconnecting = value;
        self.ops.push(Op::SetReconnecting(value));
    }
    fn retry_sec(&mut self) -> i32 {
        self.retry_sec
    }
    fn retry_max(&mut self) -> i32 {
        self.retry_max
    }
    fn retry_exp(&mut self) -> f32 {
        self.retry_exp
    }
    fn retries(&mut self) -> i32 {
        self.retries
    }
    fn set_retries(&mut self, retries: i32) {
        self.retries = retries;
        self.ops.push(Op::SetRetries(retries));
    }
    fn retry_cur_msec(&mut self) -> u32 {
        self.cur_msec
    }
    fn set_retry_cur_msec(&mut self, msec: u32) {
        self.cur_msec = msec;
        self.ops.push(Op::SetCurMsec(msec));
    }
    fn set_stop_code(&mut self, code: i32) {
        self.ops.push(Op::SetStopCode(code));
    }
    fn delay_active(&mut self) -> bool {
        self.delay_active
    }
    fn clear_delay_active(&mut self) {
        assert!(self.delay_active, "delay_active cleared while off");
        self.delay_active = false;
        self.ops.push(Op::ClearDelayActive);
    }
    fn end_data_capture(&mut self) {
        self.ops.push(Op::EndDataCapture);
    }
    fn begin(&mut self) -> bool {
        if self.told_to_stop {
            return false;
        }
        self.set_reconnecting(true);
        self.ops.push(Op::ResetStopEvent);
        true
    }
    fn start_thread(&mut self) -> bool {
        self.ops.push(Op::StartThread);
        if self.create_ok
            && let Some(msec) = self.racing_msec
        {
            self.cur_msec = msec;
        }
        self.create_ok
    }
    fn log_create_failed(&mut self) {
        self.ops.push(Op::LogCreateFailed);
    }
    fn log_reconnecting(&mut self, msec: u32) {
        self.ops.push(Op::LogReconnecting(msec));
    }
    fn signal_reconnect(&mut self, msec: u32) {
        self.ops.push(Op::SignalReconnect(msec));
    }
}

fn run(mut m: Model, was_reconnecting: bool) -> Model {
    output_reconnect(&mut m, was_reconnecting);
    m
}

const STARTED: [Op; 3] = [
    Op::StartThread,
    Op::LogReconnecting(0),
    Op::SignalReconnect(0),
];

#[test]
fn stop_asked_while_reconnecting_only_clears_reconnecting() {
    let m = run(
        Model {
            stop_requested: true,
            reconnecting: true,
            retries: 3,
            cur_msec: 4_500,
            ..Model::new()
        },
        true,
    );
    assert_eq!(m.ops, [Op::SetReconnecting(false)]);
    assert_eq!((m.retries, m.cur_msec), (3, 4_500));
}

#[test]
fn a_first_attempt_never_asks_the_stop_event() {
    let m = run(
        Model {
            stop_requested: true,
            ..Model::new()
        },
        false,
    );
    assert_eq!(m.stop_reads, 0);
    assert_eq!(m.ops.last(), Some(&Op::SignalReconnect(2_000)));
}

#[test]
fn first_attempt_sets_the_first_delay_and_marks_reconnecting() {
    let m = run(
        Model {
            retries: 7,
            cur_msec: 99,
            ..Model::new()
        },
        false,
    );
    assert_eq!(
        m.ops,
        [
            Op::SetCurMsec(2_000),
            Op::SetRetries(0),
            Op::SetReconnecting(true),
            Op::ResetStopEvent,
            Op::SetRetries(1),
            Op::SetStopCode(OBS_OUTPUT_DISCONNECTED),
            Op::StartThread,
            Op::LogReconnecting(2_000),
            Op::SignalReconnect(2_000),
        ]
    );
    assert!(m.reconnecting);
}

#[test]
fn a_later_attempt_grows_the_delay_and_keeps_reconnecting() {
    let m = run(
        Model {
            reconnecting: true,
            retries: 1,
            cur_msec: 2_000,
            ..Model::new()
        },
        true,
    );
    assert_eq!(
        m.ops,
        [
            Op::SetCurMsec(3_000),
            Op::SetRetries(2),
            Op::SetStopCode(OBS_OUTPUT_DISCONNECTED),
            Op::StartThread,
            Op::LogReconnecting(3_000),
            Op::SignalReconnect(3_000),
        ]
    );
    assert_eq!(m.stop_reads, 1);
}

#[test]
fn reconnecting_with_no_retries_yet_keeps_its_delay() {
    let m = run(
        Model {
            reconnecting: true,
            retries: 0,
            cur_msec: 1_234,
            ..Model::new()
        },
        true,
    );
    assert_eq!(m.ops.first(), Some(&Op::SetRetries(1)));
    assert!(m.ops.contains(&Op::LogReconnecting(1_234)));
}

#[test]
fn the_delay_stops_growing_at_the_maximum() {
    let m = run(
        Model {
            reconnecting: true,
            retries: 5,
            cur_msec: MAX_MSEC,
            retry_exp: 4.0,
            ..Model::new()
        },
        true,
    );
    assert_eq!(m.ops.first(), Some(&Op::SetCurMsec(MAX_MSEC)));
}

#[test]
fn past_the_limit_the_output_stops_and_ends_its_capture() {
    for delay_active in [false, true] {
        let m = run(
            Model {
                reconnecting: true,
                retries: 20,
                cur_msec: 5_000,
                delay_active,
                ..Model::new()
            },
            true,
        );
        let mut want = vec![
            Op::SetStopCode(OBS_OUTPUT_DISCONNECTED),
            Op::SetReconnecting(false),
        ];
        if delay_active {
            want.push(Op::ClearDelayActive);
        }
        want.push(Op::EndDataCapture);
        assert_eq!(m.ops, want, "delay_active {delay_active}");
        assert!(!m.delay_active);
    }
}

#[test]
fn a_zero_limit_gives_up_on_the_first_attempt_after_its_delay() {
    let m = run(
        Model {
            retry_max: 0,
            ..Model::new()
        },
        false,
    );
    assert_eq!(
        m.ops,
        [
            Op::SetCurMsec(2_000),
            Op::SetRetries(0),
            Op::SetStopCode(OBS_OUTPUT_DISCONNECTED),
            Op::SetReconnecting(false),
            Op::EndDataCapture,
        ]
    );
}

#[test]
fn a_failed_thread_warns_and_clears_reconnecting() {
    let m = run(
        Model {
            create_ok: false,
            ..Model::new()
        },
        false,
    );
    assert_eq!(
        m.ops[m.ops.len() - 3..],
        [
            Op::StartThread,
            Op::LogCreateFailed,
            Op::SetReconnecting(false),
        ]
    );
    assert!(!m.reconnecting);
    assert!(!m.ops.iter().any(|op| matches!(op, Op::SignalReconnect(_))));
}

#[test]
fn a_started_thread_logs_then_signals() {
    let m = run(
        Model {
            retry_sec: 0,
            ..Model::new()
        },
        false,
    );
    assert_eq!(m.ops[m.ops.len() - STARTED.len()..], STARTED);
}

/// #7014: once the thread exists, its next attempt can fail fast and grow
/// the delay before the line and the signal go out; they report the delay
/// this attempt waits.
#[test]
fn the_line_reports_the_delay_before_the_thread_runs() {
    let m = run(
        Model {
            racing_msec: Some(3_000),
            ..Model::new()
        },
        false,
    );
    assert_eq!(
        m.ops[m.ops.len() - 2..],
        [Op::LogReconnecting(2_000), Op::SignalReconnect(2_000)]
    );
    assert_eq!(m.cur_msec, 3_000);
}

/// The C, step by step.
fn model_c(m: &mut Model, was: bool) {
    if was && {
        m.stop_reads += 1;
        m.stop_requested
    } {
        m.set_reconnecting(false);
        return;
    }
    if !was {
        let d = obs_output::output_reconnect::first_delay(m.retry_sec);
        m.set_retry_cur_msec(d);
        m.set_retries(0);
    }
    if m.retries >= m.retry_max {
        m.set_stop_code(OBS_OUTPUT_DISCONNECTED);
        m.set_reconnecting(false);
        if m.delay_active {
            m.clear_delay_active();
        }
        m.end_data_capture();
        return;
    }
    if !was {
        m.set_reconnecting(true);
        m.ops.push(Op::ResetStopEvent);
    }
    if m.retries != 0 {
        let d = obs_output::output_reconnect::next_delay(m.cur_msec, m.retry_exp);
        m.set_retry_cur_msec(d);
    }
    let r = m.retries + 1;
    m.set_retries(r);
    m.set_stop_code(OBS_OUTPUT_DISCONNECTED);
    let msec = m.cur_msec;
    if m.start_thread() {
        m.log_reconnecting(msec);
        m.signal_reconnect(msec);
    } else {
        m.log_create_failed();
        m.set_reconnecting(false);
    }
}

proptest! {
    #[test]
    fn matches_a_model_of_the_c(
        was in any::<bool>(),
        stop_requested in any::<bool>(),
        retry_sec in 0i32..=900,
        retry_max in -2i32..=40,
        retry_exp in 0.0f32..=8.0,
        retries in 0i32..=40,
        cur_msec in 0u32..=MAX_MSEC,
        delay_active in any::<bool>(),
        create_ok in any::<bool>(),
        racing_msec in proptest::option::of(0u32..=MAX_MSEC),
    ) {
        let start = Model {
            stop_requested,
            retry_sec,
            retry_max,
            retry_exp,
            retries,
            cur_msec,
            delay_active,
            create_ok,
            reconnecting: was,
            racing_msec,
            ..Model::new()
        };
        let mut want = start.clone();
        model_c(&mut want, was);
        prop_assert_eq!(run(start, was), want);
    }
}

/// #7880: an output that was told to stop is not reconnected; an attempt that
/// runs already looks at the stop event instead.
#[test]
fn a_stop_before_the_first_attempt_gives_it_up() {
    let mut m = Model::new();
    m.told_to_stop = true;
    // An active delay marked it before the capture ended.
    m.reconnecting = true;
    let m = run(m, false);
    assert!(!m.reconnecting);
    assert!(!m.ops.contains(&Op::StartThread));
    assert!(!m.ops.iter().any(|op| matches!(op, Op::SignalReconnect(_))));

    let mut m = Model::new();
    m.told_to_stop = true;
    assert!(run(m, true).ops.contains(&Op::StartThread));
}
