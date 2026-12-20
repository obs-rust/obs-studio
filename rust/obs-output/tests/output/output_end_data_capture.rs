//! Tier 1 for `obs_output::output_end_data_capture` (#6248): the cases of
//! `test/cmocka/test_output_end_data_capture.c` on a model output, plus the
//! order of every read and write and the route over every state.
//!
//! Intentional difference from the C (#7086): the stop code is reset right
//! after the stop parameters copy it, before any thread starts or "stop" is
//! sent. The C resets it last, after the end thread can already have woken a
//! new start, which then has its code overwritten.
use core::ffi::CStr;
use obs_output::output_end_data_capture::{END_DATA_CAPTURE, Output, end_data_capture};
use obs_output::output_reconnect::{OBS_OUTPUT_DISCONNECTED, OBS_OUTPUT_SUCCESS};
use obs_output::output_stop::{OBS_OUTPUT_ENCODED, OBS_OUTPUT_VIDEO};

/// `OBS_OUTPUT_CONNECT_FAILED` and `OBS_OUTPUT_ERROR` of `obs-defs.h`.
const CONNECT_FAILED: i32 = -2;
const ERROR: i32 = -4;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    Valid(&'static CStr),
    ClearStarting,
    Active,
    DataActive,
    Flags,
    DataCaptureEnding,
    /// The stop parameters, with the stop code they copy.
    StopParams(i32),
    JoinEndThread,
    SetEndThreadActive(bool),
    CreateShutdownThread,
    SetEndThreadJoinable,
    /// "stop", with the stop code its parameters copied.
    SignalStop(i32),
    ResetStopCode,
    SignalStopping,
    DelayActive,
    ClearDelayCapturing,
    DelayRestartRefs,
    ClearDelayActive,
    ClearDataActive,
    LogFrameInfo,
    CreateEndThread,
    WarnEndThreadFailed,
    RunEndThread,
}

#[derive(Debug)]
struct Model {
    null: bool,
    flags: u32,
    starting: bool,
    active: bool,
    data_active: bool,
    delay_active: bool,
    delay_capturing: bool,
    restart_refs: i64,
    end_thread_active: bool,
    end_thread_joinable: bool,
    /// What `pthread_create()` returns.
    create_ret: i32,
    stop_code: i32,
    stopping_set: bool,
    /// A thread that starts finishes at once and a new start runs, which
    /// fails with this code (`actual_start()` clears the code, then the
    /// failure sets it).
    restart_on_thread: Option<i32>,
    /// A "stop" handler starts the output again, which fails with this code.
    restart_on_stop: Option<i32>,
    calls: Vec<Call>,
}

impl Model {
    /// A registered encoded output that is stopped, with a stop in progress
    /// (the cmocka fixture's state).
    fn new() -> Self {
        Self {
            null: false,
            flags: OBS_OUTPUT_ENCODED,
            starting: false,
            active: false,
            data_active: false,
            delay_active: false,
            delay_capturing: false,
            restart_refs: 0,
            end_thread_active: false,
            end_thread_joinable: false,
            create_ret: 0,
            stop_code: OBS_OUTPUT_SUCCESS,
            stopping_set: false,
            restart_on_thread: None,
            restart_on_stop: None,
            calls: Vec::new(),
        }
    }

    /// Active with its data active.
    fn capturing() -> Self {
        let mut m = Self::new();
        m.active = true;
        m.data_active = true;
        m
    }

    /// A thread start that works, with a restart waiting on it.
    fn thread_started(&mut self) {
        if self.create_ret == 0
            && let Some(code) = self.restart_on_thread
        {
            self.stop_code = code;
        }
    }

    fn take(&mut self) -> Vec<Call> {
        core::mem::take(&mut self.calls)
    }

    fn signals(&self) -> Vec<i32> {
        self.calls
            .iter()
            .filter_map(|c| match c {
                Call::SignalStop(code) => Some(*code),
                _ => None,
            })
            .collect()
    }
}

impl Output for Model {
    type Params = i32;

    fn valid(&mut self, func: &'static CStr) -> bool {
        self.calls.push(Call::Valid(func));
        !self.null
    }
    fn clear_starting(&mut self) {
        self.calls.push(Call::ClearStarting);
        self.starting = false;
    }
    fn active(&mut self) -> bool {
        self.calls.push(Call::Active);
        self.active
    }
    fn data_active(&mut self) -> bool {
        self.calls.push(Call::DataActive);
        self.data_active
    }
    fn flags(&mut self) -> u32 {
        self.calls.push(Call::Flags);
        self.flags
    }
    fn data_capture_ending(&mut self) -> bool {
        self.calls.push(Call::DataCaptureEnding);
        self.end_thread_active
    }
    fn stop_params(&mut self) -> i32 {
        self.calls.push(Call::StopParams(self.stop_code));
        self.stop_code
    }
    fn join_end_thread(&mut self) {
        self.calls.push(Call::JoinEndThread);
        self.end_thread_joinable = false;
    }
    fn set_end_thread_active(&mut self, value: bool) {
        self.calls.push(Call::SetEndThreadActive(value));
        self.end_thread_active = value;
    }
    fn create_shutdown_thread(&mut self) -> i32 {
        self.calls.push(Call::CreateShutdownThread);
        self.thread_started();
        self.create_ret
    }
    fn set_end_thread_joinable(&mut self) {
        self.calls.push(Call::SetEndThreadJoinable);
        self.end_thread_joinable = true;
    }
    fn signal_stop(&mut self, params: i32) {
        self.calls.push(Call::SignalStop(params));
        if let Some(code) = self.restart_on_stop {
            self.stop_code = code;
        }
    }
    fn reset_stop_code(&mut self) {
        self.calls.push(Call::ResetStopCode);
        self.stop_code = OBS_OUTPUT_SUCCESS;
    }
    fn signal_stopping(&mut self) {
        self.calls.push(Call::SignalStopping);
        self.stopping_set = true;
    }
    fn delay_active(&mut self) -> bool {
        self.calls.push(Call::DelayActive);
        self.delay_active
    }
    fn clear_delay_capturing(&mut self) {
        self.calls.push(Call::ClearDelayCapturing);
        self.delay_capturing = false;
    }
    fn delay_restart_refs(&mut self) -> i64 {
        self.calls.push(Call::DelayRestartRefs);
        self.restart_refs
    }
    fn clear_delay_active(&mut self) {
        self.calls.push(Call::ClearDelayActive);
        self.delay_active = false;
    }
    fn clear_data_active(&mut self) {
        self.calls.push(Call::ClearDataActive);
        self.data_active = false;
    }
    fn log_frame_info(&mut self) {
        self.calls.push(Call::LogFrameInfo);
    }
    fn create_end_thread(&mut self) -> i32 {
        self.calls.push(Call::CreateEndThread);
        self.thread_started();
        self.create_ret
    }
    fn warn_end_thread_failed(&mut self) {
        self.calls.push(Call::WarnEndThreadFailed);
    }
    /// The thread body clears `active`, sets the stopping event and marks
    /// itself done.
    fn run_end_thread(&mut self) {
        self.calls.push(Call::RunEndThread);
        self.active = false;
        self.stopping_set = true;
        self.end_thread_active = false;
    }
}

const PREFIX: [Call; 2] = [Call::Valid(END_DATA_CAPTURE), Call::ClearStarting];

fn with(prefix: &[Call], rest: &[Call]) -> Vec<Call> {
    let mut v = prefix.to_vec();
    v.extend_from_slice(rest);
    v
}

#[test]
fn the_name_is_the_public_entry() {
    assert_eq!(END_DATA_CAPTURE, c"obs_output_end_data_capture");
}

#[test]
fn null_output_diagnostic() {
    for signal in [true, false] {
        let mut m = Model::new();
        m.null = true;
        m.starting = true;
        end_data_capture(&mut m, signal);
        assert_eq!(m.take(), vec![Call::Valid(END_DATA_CAPTURE)]);
        assert!(m.starting);
    }
}

/// `inactive_output_signals_stop`: "starting" cleared, one "stop" with the
/// code it had, the code reset, the stopping event set, and the unstarted
/// encoders' thread started and joinable.
#[test]
fn inactive_output_signals_stop() {
    let mut m = Model::new();
    m.starting = true;
    m.stop_code = CONNECT_FAILED;
    end_data_capture(&mut m, true);
    assert_eq!(
        m.take(),
        with(
            &PREFIX,
            &[
                Call::Active,
                Call::StopParams(CONNECT_FAILED),
                Call::ResetStopCode,
                Call::Active,
                Call::Flags,
                Call::DataCaptureEnding,
                Call::JoinEndThread,
                Call::SetEndThreadActive(true),
                Call::CreateShutdownThread,
                Call::SetEndThreadJoinable,
                Call::SignalStop(CONNECT_FAILED),
                Call::SignalStopping,
            ]
        )
    );
    assert_eq!(m.stop_code, OBS_OUTPUT_SUCCESS);
    assert!(!m.starting);
    assert!(m.stopping_set);
    assert!(m.end_thread_joinable);
    assert!(!m.active);
}

/// `inactive_output_signals_each_time`: each end signals with the code it
/// sees, and joins before it starts the next thread.
#[test]
fn inactive_output_signals_each_time() {
    let mut m = Model::new();
    m.stop_code = OBS_OUTPUT_DISCONNECTED;
    end_data_capture(&mut m, true);
    m.end_thread_active = false;
    end_data_capture(&mut m, true);
    assert_eq!(
        m.signals(),
        vec![OBS_OUTPUT_DISCONNECTED, OBS_OUTPUT_SUCCESS]
    );
    let joins = m
        .calls
        .iter()
        .filter(|c| **c == Call::JoinEndThread)
        .count();
    assert_eq!(joins, 2);
    assert!(m.end_thread_joinable);
}

/// `inactive_output_with_thread_running`: no second thread, the signal and
/// code reset still happen.
#[test]
fn inactive_output_with_thread_running() {
    let mut m = Model::new();
    m.end_thread_active = true;
    m.stop_code = ERROR;
    end_data_capture(&mut m, true);
    assert_eq!(
        m.take(),
        with(
            &PREFIX,
            &[
                Call::Active,
                Call::StopParams(ERROR),
                Call::ResetStopCode,
                Call::Active,
                Call::Flags,
                Call::DataCaptureEnding,
                Call::SignalStop(ERROR),
                Call::SignalStopping,
            ]
        )
    );
    assert!(!m.end_thread_joinable);
    assert!(m.end_thread_active);
}

/// `inactive_raw_output_starts_no_thread`.
#[test]
fn inactive_raw_output_starts_no_thread() {
    let mut m = Model::new();
    m.flags = 0;
    end_data_capture(&mut m, true);
    assert_eq!(
        m.take(),
        with(
            &PREFIX,
            &[
                Call::Active,
                Call::StopParams(OBS_OUTPUT_SUCCESS),
                Call::ResetStopCode,
                Call::Active,
                Call::Flags,
                Call::SignalStop(OBS_OUTPUT_SUCCESS),
                Call::SignalStopping,
            ]
        )
    );
    assert!(!m.end_thread_joinable);
}

/// A failed shutdown thread is not marked running or joinable.
#[test]
fn failed_shutdown_thread_is_dropped() {
    let mut m = Model::new();
    m.create_ret = 11;
    end_data_capture(&mut m, true);
    let calls = m.take();
    let at = calls
        .iter()
        .position(|c| *c == Call::CreateShutdownThread)
        .unwrap();
    assert_eq!(
        calls[at + 1..],
        [
            Call::SetEndThreadActive(false),
            Call::SignalStop(OBS_OUTPUT_SUCCESS),
            Call::SignalStopping,
        ]
    );
    assert!(!m.end_thread_active);
    assert!(!m.end_thread_joinable);
}

/// `data_inactive_output_signals_stop`: still active, so no thread.
#[test]
fn data_inactive_output_signals_stop() {
    let mut m = Model::new();
    m.active = true;
    m.starting = true;
    m.stop_code = OBS_OUTPUT_DISCONNECTED;
    end_data_capture(&mut m, true);
    assert_eq!(
        m.take(),
        with(
            &PREFIX,
            &[
                Call::Active,
                Call::DataActive,
                Call::StopParams(OBS_OUTPUT_DISCONNECTED),
                Call::ResetStopCode,
                Call::Active,
                Call::SignalStop(OBS_OUTPUT_DISCONNECTED),
                Call::SignalStopping,
            ]
        )
    );
    assert!(!m.starting);
    assert!(m.active);
}

/// Not asked to signal (the reconnect's end), an inactive output only
/// clears "starting".
#[test]
fn inactive_output_without_signal_does_nothing_more() {
    for active in [false, true] {
        let mut m = Model::new();
        m.active = active;
        m.starting = true;
        m.stop_code = ERROR;
        end_data_capture(&mut m, false);
        let mut rest = vec![Call::Active];
        if active {
            rest.push(Call::DataActive);
        }
        assert_eq!(m.take(), with(&PREFIX, &rest));
        assert_eq!(m.stop_code, ERROR);
        assert!(!m.stopping_set);
        assert!(!m.starting);
    }
}

/// `delay_restart_holds_capture`: nothing signalled, the code kept.
#[test]
fn delay_restart_holds_capture() {
    for signal in [true, false] {
        let mut m = Model::capturing();
        m.delay_active = true;
        m.delay_capturing = true;
        m.restart_refs = 1;
        m.stop_code = OBS_OUTPUT_DISCONNECTED;
        end_data_capture(&mut m, signal);
        assert_eq!(
            m.take(),
            with(
                &PREFIX,
                &[
                    Call::Active,
                    Call::DataActive,
                    Call::DelayActive,
                    Call::ClearDelayCapturing,
                    Call::DelayRestartRefs,
                    Call::SignalStopping,
                ]
            )
        );
        assert!(!m.delay_capturing);
        assert!(m.delay_active);
        assert!(m.data_active);
        assert_eq!(m.stop_code, OBS_OUTPUT_DISCONNECTED);
    }
}

/// A negative restart count holds the delay too.
#[test]
fn negative_restart_refs_hold() {
    let mut m = Model::capturing();
    m.delay_active = true;
    m.restart_refs = -1;
    end_data_capture(&mut m, true);
    assert!(m.delay_active);
    assert!(m.signals().is_empty());
}

fn active_route(signal: bool, code: i32, video: bool) -> Vec<Call> {
    let mut v = with(
        &PREFIX,
        &[Call::Active, Call::DataActive, Call::DelayActive],
    );
    v.push(Call::ClearDataActive);
    v.push(Call::Flags);
    if video {
        v.push(Call::LogFrameInfo);
    }
    v.push(Call::JoinEndThread);
    if signal {
        v.extend([Call::StopParams(code), Call::ResetStopCode]);
    }
    v.extend([
        Call::SetEndThreadActive(true),
        Call::CreateEndThread,
        Call::SetEndThreadJoinable,
    ]);
    if signal {
        v.push(Call::SignalStop(code));
    }
    v
}

/// `active_output_ends_capture`: the parameters are copied before the
/// thread starts, "stop" reports them after; no frame log without video.
#[test]
fn active_output_ends_capture() {
    let mut m = Model::capturing();
    m.stop_code = OBS_OUTPUT_DISCONNECTED;
    end_data_capture(&mut m, true);
    assert_eq!(m.take(), active_route(true, OBS_OUTPUT_DISCONNECTED, false));
    assert_eq!(m.stop_code, OBS_OUTPUT_SUCCESS);
    assert!(!m.data_active);
    assert!(m.end_thread_joinable);
}

/// The reconnect's end: the capture ends with no parameters and no signal.
#[test]
fn active_output_without_signal() {
    let mut m = Model::capturing();
    m.stop_code = OBS_OUTPUT_DISCONNECTED;
    end_data_capture(&mut m, false);
    assert_eq!(m.take(), active_route(false, 0, false));
    assert_eq!(m.stop_code, OBS_OUTPUT_DISCONNECTED);
}

/// `delay_ends_with_capture`.
#[test]
fn delay_ends_with_capture() {
    let mut m = Model::capturing();
    m.delay_active = true;
    m.delay_capturing = true;
    end_data_capture(&mut m, true);
    let calls = m.take();
    assert_eq!(
        calls[..7],
        with(
            &PREFIX,
            &[
                Call::Active,
                Call::DataActive,
                Call::DelayActive,
                Call::ClearDelayCapturing,
                Call::DelayRestartRefs,
            ]
        )[..]
    );
    assert_eq!(calls[7], Call::ClearDelayActive);
    assert_eq!(calls[8], Call::ClearDataActive);
    assert!(!m.delay_capturing);
    assert!(!m.delay_active);
    assert!(!m.data_active);
    assert!(calls.contains(&Call::SignalStop(OBS_OUTPUT_SUCCESS)));
}

/// `video_output_logs_frames`: before the join and the thread.
#[test]
fn video_output_logs_frames() {
    let mut m = Model::capturing();
    m.flags = OBS_OUTPUT_ENCODED | OBS_OUTPUT_VIDEO;
    end_data_capture(&mut m, true);
    assert_eq!(m.take(), active_route(true, OBS_OUTPUT_SUCCESS, true));
}

/// A thread that cannot start: a warning, then the body runs inline and
/// the output is not marked joinable.
#[test]
fn failed_end_thread_runs_inline() {
    let mut m = Model::capturing();
    m.create_ret = 11;
    m.stop_code = ERROR;
    end_data_capture(&mut m, true);
    let calls = m.take();
    let at = calls
        .iter()
        .position(|c| *c == Call::CreateEndThread)
        .unwrap();
    assert_eq!(
        calls[at + 1..],
        [
            Call::WarnEndThreadFailed,
            Call::RunEndThread,
            Call::SignalStop(ERROR),
        ]
    );
    assert!(!m.end_thread_joinable);
    assert!(!m.active);
}

/// Over every state, flag word and thread result: the stop signal is sent
/// exactly when asked and the output was not held by a delay restart, and
/// "starting" always ends cleared.
#[test]
fn route_over_every_state() {
    for bits in 0u32..128 {
        for flags in [0, OBS_OUTPUT_ENCODED, OBS_OUTPUT_VIDEO, u32::MAX] {
            for signal in [false, true] {
                let mut m = Model::new();
                m.flags = flags;
                m.starting = true;
                m.active = bits & 1 != 0;
                m.data_active = bits & 2 != 0;
                m.delay_active = bits & 4 != 0;
                m.restart_refs = i64::from(bits & 8 != 0);
                m.end_thread_active = bits & 16 != 0;
                m.create_ret = i32::from(bits & 32 != 0);
                m.stop_code = if bits & 64 != 0 {
                    ERROR
                } else {
                    OBS_OUTPUT_SUCCESS
                };
                let code = m.stop_code;
                end_data_capture(&mut m, signal);
                let capturing = bits & 3 == 3;
                let held = capturing && bits & 4 != 0 && bits & 8 != 0;
                let expect = if signal && !held { vec![code] } else { vec![] };
                assert_eq!(m.signals(), expect, "bits {bits} flags {flags:#x} {signal}");
                assert!(!m.starting);
                let shutdown = m.calls.contains(&Call::CreateShutdownThread);
                assert_eq!(
                    shutdown,
                    signal && bits & 1 == 0 && flags & OBS_OUTPUT_ENCODED != 0 && bits & 16 == 0
                );
                let logs = m.calls.contains(&Call::LogFrameInfo);
                assert_eq!(logs, capturing && !held && flags & OBS_OUTPUT_VIDEO != 0);
            }
        }
    }
}

/// #7086: the end thread wakes a new start as soon as it is done, and that
/// start can fail before this call returns. Its code is kept: the reset comes
/// before the thread starts. "stop" still reports the code it copied.
#[test]
fn restart_after_end_thread_keeps_its_code() {
    let mut m = Model::capturing();
    m.stop_code = OBS_OUTPUT_DISCONNECTED;
    m.restart_on_thread = Some(CONNECT_FAILED);
    end_data_capture(&mut m, true);
    assert_eq!(m.signals(), vec![OBS_OUTPUT_DISCONNECTED]);
    assert_eq!(m.stop_code, CONNECT_FAILED);
}

/// #7086: the same on the inactive path, where the thread that starts is the
/// one that shuts the unstarted encoders down.
#[test]
fn restart_after_shutdown_thread_keeps_its_code() {
    let mut m = Model::new();
    m.stop_code = ERROR;
    m.restart_on_thread = Some(CONNECT_FAILED);
    end_data_capture(&mut m, true);
    assert!(m.calls.contains(&Call::CreateShutdownThread));
    assert_eq!(m.signals(), vec![ERROR]);
    assert_eq!(m.stop_code, CONNECT_FAILED);
}

/// #7086: a "stop" handler that starts the output again, and fails, keeps
/// its code on both paths.
#[test]
fn restart_from_stop_handler_keeps_its_code() {
    for mut m in [Model::new(), Model::capturing()] {
        m.stop_code = OBS_OUTPUT_DISCONNECTED;
        m.restart_on_stop = Some(ERROR);
        end_data_capture(&mut m, true);
        assert_eq!(m.signals(), vec![OBS_OUTPUT_DISCONNECTED]);
        assert_eq!(m.stop_code, ERROR);
    }
}

/// #7086, over every state: when "stop" is sent, the reset is the call right
/// after the copy of the stop parameters, and nothing starts a thread or
/// signals in between.
#[test]
fn reset_follows_the_copy_over_every_state() {
    for bits in 0u32..64 {
        for flags in [0, OBS_OUTPUT_ENCODED, OBS_OUTPUT_VIDEO, u32::MAX] {
            let mut m = Model::new();
            m.flags = flags;
            m.active = bits & 1 != 0;
            m.data_active = bits & 2 != 0;
            m.delay_active = bits & 4 != 0;
            m.restart_refs = i64::from(bits & 8 != 0);
            m.end_thread_active = bits & 16 != 0;
            m.create_ret = i32::from(bits & 32 != 0);
            m.stop_code = ERROR;
            end_data_capture(&mut m, true);
            let calls = m.take();
            if let Some(at) = calls.iter().position(|c| matches!(c, Call::StopParams(_))) {
                assert_eq!(
                    calls.get(at + 1),
                    Some(&Call::ResetStopCode),
                    "bits {bits} flags {flags:#x}"
                );
            }
            let resets = calls.iter().filter(|c| **c == Call::ResetStopCode).count();
            let signals = calls
                .iter()
                .filter(|c| matches!(c, Call::SignalStop(_)))
                .count();
            assert_eq!(resets, signals, "bits {bits} flags {flags:#x}");
        }
    }
}
