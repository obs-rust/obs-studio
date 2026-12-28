//! Tier 1 for `obs_output::output_stop_entry` (#6239): the cases of
//! `test/cmocka/test_output_stop.c` on a model output, plus the order of
//! every read and write.
use core::ffi::CStr;
use obs_output::output_stop::{OBS_OUTPUT_AUDIO, OBS_OUTPUT_ENCODED, OBS_OUTPUT_VIDEO};
use obs_output::output_stop_entry::{Output, STOP, stop};

/// `OBS_OUTPUT_SUCCESS`, `OBS_OUTPUT_ERROR`, `OBS_OUTPUT_DISCONNECTED`.
const SUCCESS: i32 = 0;
const ERROR: i32 = -4;
const DISCONNECTED: i32 = -5;

/// The time the model's clock reads.
const NOW: u64 = 1_234_567_890;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    Valid(&'static CStr),
    HasData,
    Active,
    Reconnecting,
    StopBeforeReconnect,
    ForceStop,
    Flags,
    ActiveDelayNs,
    DelayStop,
    Stopping,
    SignalStopping,
    Now,
    ActualStop(bool, u64),
}

/// What the stop sends and sees, as the cmocka test records it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Event {
    /// The "stopping" signal, with the stop code it saw.
    Stopping(i32),
    /// The plugin's stop, with its timestamp.
    PluginStop(u64),
    /// The "stop" signal at the end of the capture, with its code.
    Stop(i32),
    /// A stop message queued on the delay.
    DelayMessage,
}

#[derive(Debug)]
struct Model {
    null: bool,
    data: bool,
    active: bool,
    reconnecting: bool,
    flags: u32,
    active_delay_ns: u64,
    /// A stop is in progress (the stopping event is unsignaled).
    in_progress: bool,
    stop_code: i32,
    /// The plugin's stop ends the data capture (else it leaves the stop in
    /// progress).
    stop_ends_capture: bool,
    /// The capture is ending for a first reconnect that has not looked for
    /// a stop yet (#8048).
    reconnect_coming: bool,
    /// The coming reconnect saw a stop and did not start.
    reconnect_refused: bool,
    /// The reconnect succeeds right after the first read of `active`: the
    /// start sets `active`, then clears `reconnecting` (#8048).
    reconnects_after_first_read: bool,
    /// The reconnect begins right after a stop found the output idle: it
    /// marks the output as reconnecting (#8048).
    reconnect_begins_after_idle_read: bool,
    /// The coming reconnect looks, begins and succeeds right after a stop
    /// found the output idle: it sets `active`, then clears `reconnecting`
    /// (#8048).
    reconnect_succeeds_after_idle_read: bool,
    calls: Vec<Call>,
    events: Vec<Event>,
}

impl Model {
    /// A registered output with plugin data, not started.
    fn new() -> Self {
        Self {
            null: false,
            data: true,
            active: false,
            reconnecting: false,
            flags: OBS_OUTPUT_VIDEO | OBS_OUTPUT_AUDIO,
            active_delay_ns: 0,
            in_progress: false,
            stop_code: SUCCESS,
            stop_ends_capture: true,
            reconnect_coming: false,
            reconnect_refused: false,
            reconnects_after_first_read: false,
            reconnect_begins_after_idle_read: false,
            reconnect_succeeds_after_idle_read: false,
            calls: Vec::new(),
            events: Vec::new(),
        }
    }

    fn take(&mut self) -> (Vec<Call>, Vec<Event>) {
        (
            core::mem::take(&mut self.calls),
            core::mem::take(&mut self.events),
        )
    }

    /// `obs_output_actual_stop()` as the cmocka output drives it.
    fn run_stop(&mut self, ts: u64) {
        self.in_progress = true;
        self.events.push(Event::PluginStop(ts));
        if self.stop_ends_capture {
            self.active = false;
            self.reconnecting = false;
            self.events.push(Event::Stop(self.stop_code));
            self.stop_code = SUCCESS;
            self.in_progress = false;
        }
    }
}

impl Output for Model {
    fn valid(&mut self, func: &'static CStr) -> bool {
        self.calls.push(Call::Valid(func));
        !self.null
    }
    fn has_data(&mut self) -> bool {
        self.calls.push(Call::HasData);
        self.data
    }
    fn active(&mut self) -> bool {
        self.calls.push(Call::Active);
        let active = self.active;
        if core::mem::take(&mut self.reconnects_after_first_read) {
            self.active = true;
            self.reconnecting = false;
        }
        active
    }
    fn reconnecting(&mut self) -> bool {
        self.calls.push(Call::Reconnecting);
        self.reconnecting
    }
    /// The record's step: a coming reconnect takes the stop and is refused.
    fn stop_before_reconnect(&mut self) -> bool {
        self.calls.push(Call::StopBeforeReconnect);
        if core::mem::take(&mut self.reconnect_begins_after_idle_read) {
            self.reconnecting = true;
        }
        if core::mem::take(&mut self.reconnect_succeeds_after_idle_read) {
            self.reconnect_coming = false;
            self.active = true;
            self.reconnecting = false;
        }
        if self.reconnect_coming {
            self.reconnect_refused = true;
        }
        self.reconnect_coming
    }
    /// `obs_output_force_stop()`: the stop code cleared, "stopping", and a
    /// forced stop with timestamp 0.
    fn force_stop(&mut self) {
        self.calls.push(Call::ForceStop);
        if !self.in_progress {
            self.stop_code = SUCCESS;
            self.events.push(Event::Stopping(self.stop_code));
        }
        self.run_stop(0);
    }
    fn flags(&mut self) -> u32 {
        self.calls.push(Call::Flags);
        self.flags
    }
    fn active_delay_ns(&mut self) -> u64 {
        self.calls.push(Call::ActiveDelayNs);
        self.active_delay_ns
    }
    /// `obs_output_delay_stop()`: a queued stop message, then "stopping".
    fn delay_stop(&mut self) {
        self.calls.push(Call::DelayStop);
        self.events.push(Event::DelayMessage);
        self.events.push(Event::Stopping(self.stop_code));
    }
    fn stopping(&mut self) -> bool {
        self.calls.push(Call::Stopping);
        self.in_progress
    }
    fn signal_stopping(&mut self) {
        self.calls.push(Call::SignalStopping);
        self.events.push(Event::Stopping(self.stop_code));
    }
    fn now(&mut self) -> u64 {
        self.calls.push(Call::Now);
        NOW
    }
    fn actual_stop(&mut self, force: bool, ts: u64) {
        self.calls.push(Call::ActualStop(force, ts));
        self.run_stop(ts);
    }
}

/// The calls that reach the gates of an output with data that is active
/// and not reconnecting.
fn gates() -> Vec<Call> {
    vec![
        Call::Valid(STOP),
        Call::HasData,
        Call::Active,
        Call::Reconnecting,
    ]
}

/// The calls that find an output idle: `active` read again (#8048), then
/// the stop record asked about a coming reconnect, and `reconnecting` and
/// `active` read again.
fn idle_gates() -> Vec<Call> {
    let mut calls = gates();
    calls.extend([
        Call::Active,
        Call::StopBeforeReconnect,
        Call::Reconnecting,
        Call::Active,
    ]);
    calls
}

/// The calls of a plain stop with no stop in progress, after the flags.
fn plain_tail() -> Vec<Call> {
    vec![
        Call::Stopping,
        Call::SignalStopping,
        Call::Now,
        Call::ActualStop(false, NOW),
    ]
}

#[test]
fn the_name_is_the_public_entry() {
    assert_eq!(STOP, c"obs_output_stop");
}

#[test]
fn null_output_diagnostic() {
    let mut m = Model::new();
    m.null = true;
    stop(&mut m);
    assert_eq!(m.take(), (vec![Call::Valid(STOP)], vec![]));
}

#[test]
fn output_without_data_is_refused() {
    let mut m = Model::new();
    m.data = false;
    m.reconnecting = true;
    m.stop_code = ERROR;
    stop(&mut m);
    assert_eq!(m.take(), (vec![Call::Valid(STOP), Call::HasData], vec![]));
    assert_eq!(m.stop_code, ERROR);
    assert!(!m.in_progress);
    assert!(m.reconnecting);
}

#[test]
fn idle_output_is_a_no_op() {
    let mut m = Model::new();
    m.stop_code = DISCONNECTED;
    stop(&mut m);
    assert_eq!(m.take(), (idle_gates(), vec![]));
    assert_eq!(m.stop_code, DISCONNECTED);
    assert!(!m.in_progress);
}

/// A start still connecting is neither active nor reconnecting.
#[test]
fn starting_output_is_left_alone() {
    let mut m = Model::new();
    m.flags |= OBS_OUTPUT_ENCODED;
    m.active_delay_ns = 5;
    stop(&mut m);
    assert_eq!(m.take(), (idle_gates(), vec![]));
    assert!(!m.in_progress);
}

/// A reconnect that succeeds between the reads of `active` and
/// `reconnecting` (#8048): the start set `active` before it cleared
/// `reconnecting`, so `active` read again is true, and the output stops.
#[test]
fn a_stop_while_a_reconnect_succeeds_stops_the_output() {
    let mut m = Model::new();
    m.reconnecting = true;
    m.reconnects_after_first_read = true;
    stop(&mut m);
    let (calls, events) = m.take();
    assert!(calls.ends_with(&plain_tail()), "{calls:?}");
    assert_eq!(
        events,
        vec![
            Event::Stopping(SUCCESS),
            Event::PluginStop(NOW),
            Event::Stop(SUCCESS)
        ]
    );
    assert!(!m.active);
}

/// A stop between the end of the capture and the reconnect that a dropped
/// connection starts (#8048): the output is neither active nor reconnecting
/// yet. The stop is left to that reconnect, which does not start; nothing
/// else runs, as the capture has already ended.
#[test]
fn a_stop_before_a_first_reconnect_refuses_it() {
    let mut m = Model::new();
    m.reconnect_coming = true;
    stop(&mut m);
    let (calls, events) = m.take();
    assert!(calls.contains(&Call::StopBeforeReconnect), "{calls:?}");
    assert!(!calls.contains(&Call::ForceStop), "{calls:?}");
    assert_eq!(events, vec![]);
    assert!(m.reconnect_refused);
}

/// The reconnect looked first and marked the output as reconnecting: the
/// stop reads `reconnecting` again and stops the reconnect (#8048).
#[test]
fn a_stop_that_the_reconnect_beat_force_stops_it() {
    let mut m = Model::new();
    m.reconnect_begins_after_idle_read = true;
    stop(&mut m);
    let (calls, events) = m.take();
    assert_eq!(calls.last(), Some(&Call::ForceStop), "{calls:?}");
    assert_eq!(events.first(), Some(&Event::Stopping(SUCCESS)));
    assert!(!m.reconnecting);
}

/// The coming reconnect looked, began and succeeded after the stop found
/// the output idle, before the stop decided (#8048): the record no longer
/// takes the stop and `reconnecting` is clear again, but `active` read last
/// is true, and the output stops once.
#[test]
fn a_stop_that_a_succeeding_reconnect_beat_stops_the_output() {
    let mut m = Model::new();
    m.reconnect_coming = true;
    m.reconnect_succeeds_after_idle_read = true;
    stop(&mut m);
    let (calls, events) = m.take();
    let mut expected = idle_gates();
    expected.push(Call::Reconnecting);
    expected.push(Call::Flags);
    expected.extend(plain_tail());
    assert_eq!(calls, expected);
    assert_eq!(
        events,
        vec![
            Event::Stopping(SUCCESS),
            Event::PluginStop(NOW),
            Event::Stop(SUCCESS)
        ]
    );
    assert!(!m.reconnect_refused);
    assert!(!m.active);
}

#[test]
fn active_output_stops_with_current_time() {
    let mut m = Model::new();
    m.active = true;
    m.stop_code = DISCONNECTED;
    stop(&mut m);
    let mut calls = vec![
        Call::Valid(STOP),
        Call::HasData,
        Call::Active,
        Call::Reconnecting,
        Call::Flags,
    ];
    calls.extend(plain_tail());
    assert_eq!(
        m.take(),
        (
            calls,
            vec![
                Event::Stopping(DISCONNECTED),
                Event::PluginStop(NOW),
                Event::Stop(DISCONNECTED)
            ]
        )
    );
    assert_eq!(m.stop_code, SUCCESS);
    assert!(!m.in_progress);
    assert!(!m.active);
}

#[test]
fn stop_in_progress_is_not_repeated() {
    let mut m = Model::new();
    m.active = true;
    m.stop_ends_capture = false;
    stop(&mut m);
    let mut calls = gates();
    calls.push(Call::Flags);
    calls.extend(plain_tail());
    assert_eq!(
        m.take(),
        (
            calls,
            vec![Event::Stopping(SUCCESS), Event::PluginStop(NOW)]
        )
    );
    assert!(m.in_progress);

    m.stop_code = ERROR;
    stop(&mut m);
    let mut calls = gates();
    calls.extend([Call::Flags, Call::Stopping]);
    assert_eq!(m.take(), (calls, vec![]));
    assert_eq!(m.stop_code, ERROR);
    assert!(m.in_progress);
}

#[test]
fn reconnecting_output_is_force_stopped() {
    let mut m = Model::new();
    m.reconnecting = true;
    stop(&mut m);
    assert_eq!(
        m.take(),
        (
            vec![
                Call::Valid(STOP),
                Call::HasData,
                Call::Active,
                Call::Reconnecting,
                Call::Reconnecting,
                Call::ForceStop
            ],
            vec![
                Event::Stopping(SUCCESS),
                Event::PluginStop(0),
                Event::Stop(SUCCESS)
            ]
        )
    );
    assert!(!m.in_progress);
}

/// An active output is not asked whether it reconnects until the hand-off:
/// a reconnecting one is force-stopped even with an encoded delay running.
#[test]
fn reconnecting_wins_over_active_delay() {
    let mut m = Model::new();
    m.active = true;
    m.reconnecting = true;
    m.flags |= OBS_OUTPUT_ENCODED;
    m.active_delay_ns = 2_000_000_000;
    stop(&mut m);
    assert_eq!(
        m.take(),
        (
            vec![
                Call::Valid(STOP),
                Call::HasData,
                Call::Active,
                Call::Reconnecting,
                Call::ForceStop
            ],
            vec![
                Event::Stopping(SUCCESS),
                Event::PluginStop(0),
                Event::Stop(SUCCESS)
            ]
        )
    );
}

#[test]
fn delayed_output_queues_stop() {
    let mut m = Model::new();
    m.active = true;
    m.flags |= OBS_OUTPUT_ENCODED;
    m.active_delay_ns = 2_000_000_000;
    m.stop_code = DISCONNECTED;
    let mut calls = gates();
    calls.extend([Call::Flags, Call::ActiveDelayNs, Call::DelayStop]);
    stop(&mut m);
    assert_eq!(
        m.take(),
        (
            calls.clone(),
            vec![Event::DelayMessage, Event::Stopping(DISCONNECTED)]
        )
    );
    assert_eq!(m.stop_code, DISCONNECTED);
    assert!(!m.in_progress);

    // A second stop queues again: the delayed stop does not look at a stop
    // in progress.
    m.in_progress = true;
    stop(&mut m);
    assert_eq!(
        m.take(),
        (
            calls,
            vec![Event::DelayMessage, Event::Stopping(DISCONNECTED)]
        )
    );
}

/// An encoded output with no delay running stops at once, and the delay is
/// not read for a raw output.
#[test]
fn delay_needs_an_encoded_output_and_a_delay() {
    let mut m = Model::new();
    m.active = true;
    m.flags |= OBS_OUTPUT_ENCODED;
    stop(&mut m);
    let mut calls = gates();
    calls.extend([Call::Flags, Call::ActiveDelayNs]);
    calls.extend(plain_tail());
    assert_eq!(m.take().0, calls);

    let mut m = Model::new();
    m.active = true;
    m.active_delay_ns = 2_000_000_000;
    stop(&mut m);
    let mut calls = gates();
    calls.push(Call::Flags);
    calls.extend(plain_tail());
    assert_eq!(m.take().0, calls);
}
