//! Tier 1 for `obs_output::output_force_stop` (#6221): the cases of
//! `test/cmocka/test_output_force_stop.c` on a model output, plus the order
//! of every read and write.
use core::ffi::CStr;
use obs_output::output_force_stop::{FORCE_STOP, Output, force_stop};

/// `OBS_OUTPUT_SUCCESS`, `OBS_OUTPUT_CONNECT_FAILED`, `OBS_OUTPUT_ERROR`,
/// `OBS_OUTPUT_DISCONNECTED`, `OBS_OUTPUT_BAD_PATH`.
const SUCCESS: i32 = 0;
const CONNECT_FAILED: i32 = -2;
const ERROR: i32 = -4;
const DISCONNECTED: i32 = -5;
const BAD_PATH: i32 = -1;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    Valid(&'static CStr),
    Stopping,
    ClearStopCode,
    SignalStopping,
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
}

#[derive(Debug)]
struct Model {
    null: bool,
    /// A stop is in progress (the stopping event is unsignaled).
    in_progress: bool,
    stop_code: i32,
    /// The plugin's stop ends the data capture (else it leaves the stop in
    /// progress).
    stop_ends_capture: bool,
    calls: Vec<Call>,
    events: Vec<Event>,
}

impl Model {
    fn new() -> Self {
        Self {
            null: false,
            in_progress: false,
            stop_code: SUCCESS,
            stop_ends_capture: true,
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
}

impl Output for Model {
    fn valid(&mut self, func: &'static CStr) -> bool {
        self.calls.push(Call::Valid(func));
        !self.null
    }
    fn stopping(&mut self) -> bool {
        self.calls.push(Call::Stopping);
        self.in_progress
    }
    fn clear_stop_code(&mut self) {
        self.calls.push(Call::ClearStopCode);
        self.stop_code = SUCCESS;
    }
    fn signal_stopping(&mut self) {
        self.calls.push(Call::SignalStopping);
        self.events.push(Event::Stopping(self.stop_code));
    }
    /// `obs_output_actual_stop()` as the cmocka output drives it: the
    /// stopping event is reset, the plugin's stop runs, and ending the
    /// capture sends "stop" with the code and ends the stop.
    fn actual_stop(&mut self, force: bool, ts: u64) {
        self.calls.push(Call::ActualStop(force, ts));
        self.in_progress = true;
        self.events.push(Event::PluginStop(ts));
        if self.stop_ends_capture {
            self.events.push(Event::Stop(self.stop_code));
            self.in_progress = false;
        }
    }
}

/// The calls of a forced stop with no stop in progress.
fn full() -> Vec<Call> {
    vec![
        Call::Valid(FORCE_STOP),
        Call::Stopping,
        Call::ClearStopCode,
        Call::SignalStopping,
        Call::ActualStop(true, 0),
    ]
}

#[test]
fn the_name_is_the_public_entry() {
    assert_eq!(FORCE_STOP, c"obs_output_force_stop");
}

#[test]
fn null_output_diagnostic() {
    let mut m = Model::new();
    m.null = true;
    m.stop_code = ERROR;
    force_stop(&mut m);
    assert_eq!(m.take(), (vec![Call::Valid(FORCE_STOP)], vec![]));
    assert_eq!(m.stop_code, ERROR);
}

#[test]
fn idle_output_clears_code_and_stops() {
    let mut m = Model::new();
    m.stop_code = DISCONNECTED;
    force_stop(&mut m);
    assert_eq!(
        m.take(),
        (
            full(),
            vec![
                Event::Stopping(SUCCESS),
                Event::PluginStop(0),
                Event::Stop(SUCCESS)
            ]
        )
    );
    assert_eq!(m.stop_code, SUCCESS);
    assert!(!m.in_progress);
}

/// A started output that is still connecting is not stopping either: the
/// same sequence.
#[test]
fn starting_output_clears_code_and_stops() {
    let mut m = Model::new();
    m.stop_code = CONNECT_FAILED;
    force_stop(&mut m);
    assert_eq!(
        m.take(),
        (
            full(),
            vec![
                Event::Stopping(SUCCESS),
                Event::PluginStop(0),
                Event::Stop(SUCCESS)
            ]
        )
    );
    assert!(!m.in_progress);
}

#[test]
fn stop_in_progress_keeps_code_and_signal() {
    let mut m = Model::new();
    m.stop_ends_capture = false;
    force_stop(&mut m);
    assert_eq!(
        m.take(),
        (full(), vec![Event::Stopping(SUCCESS), Event::PluginStop(0)])
    );
    assert!(m.in_progress);

    m.stop_code = ERROR;
    force_stop(&mut m);
    assert_eq!(
        m.take(),
        (
            vec![
                Call::Valid(FORCE_STOP),
                Call::Stopping,
                Call::ActualStop(true, 0)
            ],
            vec![Event::PluginStop(0)]
        )
    );
    assert_eq!(m.stop_code, ERROR);
    assert!(m.in_progress);

    // The plugin ends the stop on the next forced stop.
    m.stop_ends_capture = true;
    force_stop(&mut m);
    assert_eq!(
        m.take(),
        (
            vec![
                Call::Valid(FORCE_STOP),
                Call::Stopping,
                Call::ActualStop(true, 0)
            ],
            vec![Event::PluginStop(0), Event::Stop(ERROR)]
        )
    );
    assert!(!m.in_progress);
}

#[test]
fn repeated_force_stop_repeats() {
    let mut m = Model::new();
    for _ in 0..3 {
        m.stop_code = BAD_PATH;
        force_stop(&mut m);
        assert_eq!(
            m.take(),
            (
                full(),
                vec![
                    Event::Stopping(SUCCESS),
                    Event::PluginStop(0),
                    Event::Stop(SUCCESS)
                ]
            )
        );
        assert!(!m.in_progress);
    }
}
