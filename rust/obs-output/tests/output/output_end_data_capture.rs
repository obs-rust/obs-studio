//! Tier 1 for `obs_output::output_end_data_capture` (#6248): the cases of
//! `test/cmocka/test_output_end_data_capture.c` on a model output, plus the
//! order of every read and write and the route over every state.
//!
//! Intentional difference from the C (#7086): the stop code is reset right
//! after the stop parameters copy it, before any thread starts or "stop" is
//! sent. The C resets it last, after the end thread can already have woken a
//! new start, which then has its code overwritten.
//!
//! Intentional difference from the C (#7903): of the callers that end the same
//! capture at the same time, one starts an end thread, not each. The others
//! return without waiting for it, as in the C.
use core::ffi::CStr;
use obs_output::output_end_data_capture::{
    END_DATA_CAPTURE, EndThreadStart, Output, end_data_capture,
};
use obs_output::output_reconnect::{OBS_OUTPUT_DISCONNECTED, OBS_OUTPUT_SUCCESS};
use obs_output::output_stop::{OBS_OUTPUT_ENCODED, OBS_OUTPUT_VIDEO};
use obs_output::output_threads::{EndMirror, EndStart, EndThreads};
use std::io;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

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
    StartShutdownThread,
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
    StartEndThread,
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
    /// Another caller cleared `data_active` right before this one does.
    ended_by_another: bool,
    /// The destroy joins no thread any more.
    refused: bool,
    /// libobs sent the "stop" of this stop (#7927).
    answered: bool,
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
            ended_by_another: false,
            refused: false,
            answered: false,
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
    fn claim_shutdown(&mut self) -> bool {
        self.calls.push(Call::DataCaptureEnding);
        !self.end_thread_active
    }
    fn claim_answer(&mut self) -> bool {
        !self.answered
    }
    fn stop_params(&mut self) -> i32 {
        self.calls.push(Call::StopParams(self.stop_code));
        self.stop_code
    }
    fn join_end_thread(&mut self) {
        self.calls.push(Call::JoinEndThread);
        self.end_thread_joinable = false;
    }
    fn start_shutdown_thread(&mut self) {
        self.calls.push(Call::StartShutdownThread);
        self.thread_started();
        self.end_thread_active = self.create_ret == 0;
        self.end_thread_joinable = self.create_ret == 0;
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
    fn clear_data_active(&mut self) -> bool {
        self.calls.push(Call::ClearDataActive);
        core::mem::take(&mut self.data_active) && !self.ended_by_another
    }
    fn log_frame_info(&mut self) {
        self.calls.push(Call::LogFrameInfo);
    }
    fn start_end_thread(&mut self) -> EndThreadStart {
        self.end_thread_active = true;
        if self.refused {
            return EndThreadStart::Refused;
        }
        self.calls.push(Call::StartEndThread);
        self.thread_started();
        self.end_thread_joinable = self.create_ret == 0;
        if self.create_ret == 0 {
            EndThreadStart::Started
        } else {
            EndThreadStart::Failed
        }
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
                Call::StartShutdownThread,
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
        .position(|c| *c == Call::StartShutdownThread)
        .unwrap();
    assert_eq!(
        calls[at + 1..],
        [Call::SignalStop(OBS_OUTPUT_SUCCESS), Call::SignalStopping,]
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
    v.push(Call::StartEndThread);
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
        .position(|c| *c == Call::StartEndThread)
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

/// #7705: a destroy that joins no thread any more gets none. The body runs
/// inline, with no thread created and nothing to warn about.
#[test]
fn a_refused_end_thread_runs_inline() {
    for signal in [true, false] {
        let mut m = Model::capturing();
        m.refused = true;
        m.stop_code = ERROR;
        end_data_capture(&mut m, signal);
        assert!(m.calls.contains(&Call::RunEndThread));
        assert!(!m.calls.contains(&Call::StartEndThread));
        assert!(!m.calls.contains(&Call::WarnEndThreadFailed));
        assert!(!m.end_thread_joinable);
        assert!(!m.end_thread_active);
        assert!(!m.active);
        assert!(m.stopping_set);
        assert_eq!(m.signals(), if signal { vec![ERROR] } else { vec![] });
    }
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
                let shutdown = m.calls.contains(&Call::StartShutdownThread);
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
    assert!(m.calls.contains(&Call::StartShutdownThread));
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

/// The caller that finds the capture ended by another one starts nothing and
/// sends its "stop" (#7903), as a caller that comes later does.
#[test]
fn a_capture_that_another_caller_ended_starts_no_thread() {
    let mut m = Model::capturing();
    m.ended_by_another = true;
    m.stop_code = OBS_OUTPUT_DISCONNECTED;
    end_data_capture(&mut m, true);
    assert_eq!(
        m.take(),
        with(
            &PREFIX,
            &[
                Call::Active,
                Call::DataActive,
                Call::DelayActive,
                Call::ClearDataActive,
                Call::StopParams(OBS_OUTPUT_DISCONNECTED),
                Call::ResetStopCode,
                Call::Active,
                Call::SignalStop(OBS_OUTPUT_DISCONNECTED),
                Call::SignalStopping,
            ]
        )
    );
}

/// Longer than any step here takes; only a failure waits for it.
const LONG: Duration = Duration::from_secs(10);
/// Long enough for a wrong step to happen.
const MOMENT: Duration = Duration::from_millis(50);

/// What a caller or an end thread does at one of its steps, once.
type Hook = Mutex<Option<Box<dyn FnOnce() + Send>>>;

/// The two C fields that copy the table, as every store left them.
#[derive(Clone, Default)]
struct Copies(Arc<Mutex<Vec<(bool, bool)>>>);

impl EndMirror for Copies {
    fn copy(&self, joinable: bool, active: bool) {
        self.0.lock().unwrap().push((joinable, active));
    }
}

/// One output that several threads end at the same moment (#7903), with the
/// production owner of its end threads.
struct Shared {
    active: AtomicBool,
    data_active: AtomicBool,
    copies: Copies,
    threads: Arc<EndThreads<Copies>>,
    created: AtomicUsize,
    /// The threads that did their work.
    ended: AtomicUsize,
    /// The ends that did the thread's work themselves.
    inline: AtomicUsize,
    stops: AtomicUsize,
    stop_code: AtomicI32,
    /// The codes that the "stop" signals reported.
    signalled: Mutex<Vec<i32>>,
    stopping_set: AtomicBool,
    /// The callers that took the look which decides who starts the thread.
    looked: Mutex<usize>,
    both_looked: Condvar,
    meet: bool,
    /// Before a join, before a thread is created, and on an end thread.
    before_join: Hook,
    before_create: Hook,
    in_thread: Hook,
    /// No thread can be created.
    no_threads: bool,
}

impl Default for Shared {
    fn default() -> Self {
        let copies = Copies::default();
        Self {
            active: AtomicBool::default(),
            data_active: AtomicBool::default(),
            copies: copies.clone(),
            threads: Arc::new(EndThreads::new(copies)),
            created: AtomicUsize::default(),
            ended: AtomicUsize::default(),
            inline: AtomicUsize::default(),
            stops: AtomicUsize::default(),
            stop_code: AtomicI32::default(),
            signalled: Mutex::default(),
            stopping_set: AtomicBool::default(),
            looked: Mutex::default(),
            both_looked: Condvar::default(),
            meet: false,
            before_join: Hook::default(),
            before_create: Hook::default(),
            in_thread: Hook::default(),
            no_threads: false,
        }
    }
}

impl Shared {
    fn capturing() -> Self {
        let output = Self::default();
        output.begin();
        output
    }

    /// Holds a caller right after its look until the other one looked too, or
    /// for a moment: another may be refused the look.
    fn meet(&self) {
        if !self.meet {
            return;
        }
        let mut looked = self.looked.lock().unwrap();
        *looked += 1;
        self.both_looked.notify_all();
        drop(
            self.both_looked
                .wait_timeout_while(looked, Duration::from_millis(200), |n| *n < 2),
        );
    }

    fn end(self: &Arc<Self>) {
        let mut caller = Caller {
            output: Arc::clone(self),
            start: None,
        };
        end_data_capture(&mut caller, true);
        assert!(caller.start.is_none(), "a destroy would wait for ever");
    }

    /// The end on a thread of its own, and the message that it returned.
    fn end_on_a_thread(self: &Arc<Self>) -> Receiver<()> {
        let output = Arc::clone(self);
        let (done, returned) = channel();
        thread::spawn(move || {
            output.end();
            let _ = done.send(());
        });
        returned
    }

    /// The work of an end, on its thread or on its caller's.
    fn work(&self) {
        self.active.store(false, SeqCst);
        self.threads.finish();
    }

    /// Starts the capture once more.
    fn begin(&self) {
        self.active.store(true, SeqCst);
        self.data_active.store(true, SeqCst);
    }

    fn wait_until_no_end_works(&self) {
        let start = Instant::now();
        while self.threads.ending() {
            assert!(start.elapsed() < LONG);
            thread::yield_now();
        }
    }

    fn copies(&self) -> Vec<(bool, bool)> {
        self.copies.0.lock().unwrap().clone()
    }

    /// The destroy's wait and join: every created thread did its work, and
    /// nothing is left to join.
    fn destroy(&self) {
        self.threads.close();
        self.threads.wait_published();
        self.threads.join();
        assert_eq!(self.ended.load(SeqCst), self.created.load(SeqCst));
        assert!(!self.threads.ending());
        assert_eq!(self.copies().last(), Some(&(false, false)));
    }
}

fn run(at: &Hook) {
    let hook = at.lock().unwrap().take();
    if let Some(hook) = hook {
        hook();
    }
}

fn hook(at: &Hook, step: impl FnOnce() + Send + 'static) {
    *at.lock().unwrap() = Some(Box::new(step));
}

/// A hook that tells that it was reached and waits until it may go on.
fn hold(at: &Hook) -> (Receiver<()>, Sender<()>) {
    let (reached, is_reached) = channel();
    let (go_on, may_go_on) = channel();
    hook(at, move || {
        reached.send(()).unwrap();
        let _ = may_go_on.recv_timeout(LONG);
    });
    (is_reached, go_on)
}

struct Caller {
    output: Arc<Shared>,
    start: Option<EndStart<Copies>>,
}

impl Caller {
    /// What was asked for before the thread, and how to create it.
    fn thread(
        &mut self,
    ) -> (
        Option<EndStart<Copies>>,
        impl FnOnce(thread::Builder) -> io::Result<JoinHandle<()>> + use<>,
    ) {
        let start = self.start.take();
        if start.is_some() {
            run(&self.output.before_create);
        }
        let output = Arc::clone(&self.output);
        (start, move |thread: thread::Builder| {
            if output.no_threads {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            output.created.fetch_add(1, SeqCst);
            thread.spawn(move || {
                run(&output.in_thread);
                output.ended.fetch_add(1, SeqCst);
                output.work();
            })
        })
    }
}

impl Output for Caller {
    type Params = i32;

    fn valid(&mut self, _: &'static CStr) -> bool {
        true
    }
    fn clear_starting(&mut self) {}
    fn active(&mut self) -> bool {
        self.output.active.load(SeqCst)
    }
    fn data_active(&mut self) -> bool {
        let data_active = self.output.data_active.load(SeqCst);
        self.output.meet();
        data_active
    }
    fn flags(&mut self) -> u32 {
        OBS_OUTPUT_ENCODED
    }
    fn claim_shutdown(&mut self) -> bool {
        self.start = self.output.threads.claim_shutdown();
        self.output.meet();
        self.start.is_some()
    }
    fn claim_answer(&mut self) -> bool {
        true
    }
    fn stop_params(&mut self) -> i32 {
        self.output.stop_code.load(SeqCst)
    }
    fn join_end_thread(&mut self) {
        run(&self.output.before_join);
        self.output.threads.join();
    }
    fn start_shutdown_thread(&mut self) {
        let (start, create) = self.thread();
        assert_eq!(start.unwrap().spawn(create), !self.output.no_threads);
    }
    fn signal_stop(&mut self, code: i32) {
        self.output.stops.fetch_add(1, SeqCst);
        self.output.signalled.lock().unwrap().push(code);
    }
    fn reset_stop_code(&mut self) {
        self.output.stop_code.store(OBS_OUTPUT_SUCCESS, SeqCst);
    }
    fn signal_stopping(&mut self) {
        self.output.stopping_set.store(true, SeqCst);
    }
    fn delay_active(&mut self) -> bool {
        false
    }
    fn clear_delay_capturing(&mut self) {}
    fn delay_restart_refs(&mut self) -> i64 {
        0
    }
    fn clear_delay_active(&mut self) {}
    fn clear_data_active(&mut self) -> bool {
        self.start = self.output.threads.start();
        let cleared = self.output.data_active.swap(false, SeqCst);
        if !cleared {
            self.start = None;
        }
        cleared
    }
    fn log_frame_info(&mut self) {}
    fn start_end_thread(&mut self) -> EndThreadStart {
        let (start, create) = self.thread();
        self.output.threads.start_end(start, create)
    }
    fn warn_end_thread_failed(&mut self) {}
    fn run_end_thread(&mut self) {
        self.output.inline.fetch_add(1, SeqCst);
        self.output.work();
    }
}

/// Both callers may find the data active: one of them starts the end thread,
/// and both send their "stop".
#[test]
fn two_ends_of_a_running_capture_start_one_thread() {
    let output = Arc::new(Shared {
        meet: true,
        ..Shared::capturing()
    });
    let (_running, go_on) = hold(&output.in_thread);
    let ends = [output.end_on_a_thread(), output.end_on_a_thread()];
    for end in ends {
        end.recv_timeout(LONG).unwrap();
    }
    assert_eq!(output.created.load(SeqCst), 1);
    assert_eq!(output.stops.load(SeqCst), 2);
    go_on.send(()).unwrap();
    output.destroy();
}

/// The same for the thread that shuts down encoders that never started.
#[test]
fn two_ends_of_an_inactive_output_start_one_thread() {
    let output = Arc::new(Shared {
        meet: true,
        ..Shared::default()
    });
    let (_running, go_on) = hold(&output.in_thread);
    let ends = [output.end_on_a_thread(), output.end_on_a_thread()];
    for end in ends {
        end.recv_timeout(LONG).unwrap();
    }
    assert_eq!(output.created.load(SeqCst), 1);
    assert_eq!(output.stops.load(SeqCst), 2);
    go_on.send(()).unwrap();
    output.destroy();
}

/// An end thread that still runs: no second one, and nobody waits for it. The
/// "stop" is still signalled with the output's code, which is then reset, and
/// the stopping event is set.
#[test]
fn an_end_while_a_thread_runs_starts_none_and_still_signals() {
    let output = Arc::new(Shared::default());
    let (running, go_on) = hold(&output.in_thread);
    output.end();
    running.recv_timeout(LONG).unwrap();
    output.stop_code.store(ERROR, SeqCst);
    output.stopping_set.store(false, SeqCst);

    output.end_on_a_thread().recv_timeout(LONG / 2).unwrap();
    assert_eq!(output.created.load(SeqCst), 1);
    assert_eq!(output.copies().last(), Some(&(true, true)));
    assert_eq!(
        *output.signalled.lock().unwrap(),
        [OBS_OUTPUT_SUCCESS, ERROR]
    );
    assert_eq!(output.stop_code.load(SeqCst), OBS_OUTPUT_SUCCESS);
    assert!(output.stopping_set.load(SeqCst));
    go_on.send(()).unwrap();
    output.destroy();
}

/// The first caller joins the previous end thread. The "deactivate" handler on
/// that thread waits for a third thread, which ends the same output: it must
/// return without waiting for the first caller, or all three hang.
#[test]
fn a_handler_on_the_joined_thread_may_wait_for_another_end() {
    let output = Arc::new(Shared::capturing());
    let (joining, is_joining) = channel();
    let (answer, other_ended) = channel();
    let other = Arc::clone(&output);
    hook(&output.in_thread, move || {
        // The handler runs while the first caller is in the join.
        is_joining.recv_timeout(LONG).unwrap();
        let ended = other.end_on_a_thread().recv_timeout(LONG).is_ok();
        answer.send(ended).unwrap();
    });
    output.end();
    output.begin();
    hook(&output.before_join, move || joining.send(()).unwrap());

    let first = output.end_on_a_thread();
    assert!(
        other_ended.recv_timeout(LONG * 2).unwrap(),
        "the third thread waited for the caller that joins the handler's thread"
    );
    first.recv_timeout(LONG).unwrap();
    assert_eq!(output.created.load(SeqCst), 2);
    assert_eq!(output.stops.load(SeqCst), 3);
    output.destroy();
}

/// The same for the join before a shutdown thread.
#[test]
fn an_inactive_end_does_not_wait_for_one_that_joins() {
    let output = Arc::new(Shared::default());
    output.end();
    output.wait_until_no_end_works();
    let (joining, go_on) = hold(&output.before_join);
    let first = output.end_on_a_thread();
    joining.recv_timeout(LONG).unwrap();
    output.end_on_a_thread().recv_timeout(LONG / 2).unwrap();
    assert_eq!(output.created.load(SeqCst), 1);
    go_on.send(()).unwrap();
    first.recv_timeout(LONG).unwrap();
    assert_eq!(output.created.load(SeqCst), 2);
    output.destroy();
}

/// A capture that begins and ends while a shutdown thread is being started
/// needs a thread of its own: both are kept, and nobody waits.
#[test]
fn a_capture_that_ends_during_a_shutdown_start_loses_no_thread() {
    let output = Arc::new(Shared::default());
    let (creating, go_on) = hold(&output.before_create);
    let shutdown = output.end_on_a_thread();
    creating.recv_timeout(LONG).unwrap();
    output.begin();
    output.end_on_a_thread().recv_timeout(LONG / 2).unwrap();
    assert_eq!(output.created.load(SeqCst), 1);
    go_on.send(()).unwrap();
    shutdown.recv_timeout(LONG).unwrap();
    assert_eq!(output.created.load(SeqCst), 2);
    output.destroy();
}

/// A destroy waits for a thread that another caller is about to create, and
/// then joins it.
#[test]
fn a_destroy_waits_for_a_thread_that_is_not_published() {
    let output = Arc::new(Shared::capturing());
    let (creating, go_on) = hold(&output.before_create);
    let end = output.end_on_a_thread();
    creating.recv_timeout(LONG).unwrap();
    let destroyed = Arc::clone(&output);
    let (done, is_done) = channel();
    thread::spawn(move || {
        destroyed.destroy();
        let _ = done.send(());
    });
    assert!(is_done.recv_timeout(MOMENT).is_err());
    go_on.send(()).unwrap();
    is_done.recv_timeout(LONG).unwrap();
    end.recv_timeout(LONG).unwrap();
    assert_eq!(output.created.load(SeqCst), 1);
}

/// #7705: a plugin may end a capture in its own destroy, after libobs joined
/// the output's threads. Nobody would join another one.
#[test]
fn an_end_after_the_destroy_joined_starts_no_thread() {
    for capturing in [true, false] {
        let output = Arc::new(Shared::default());
        output.destroy();
        if capturing {
            output.begin();
        }
        output.end();
        assert_eq!(output.created.load(SeqCst), 0);
        assert_eq!(output.inline.load(SeqCst), usize::from(capturing));
        assert_eq!(output.stops.load(SeqCst), 1);
        assert!(!output.active.load(SeqCst));
        assert!(!output.threads.ending());
    }
}

/// The race: a thread that was about to start before the destroy closed the
/// table is created and joined, one that comes later is not, and neither end
/// waits for the destroy.
#[test]
fn an_end_while_the_destroy_waits_starts_no_thread() {
    let output = Arc::new(Shared::capturing());
    let (creating, go_on) = hold(&output.before_create);
    let first = output.end_on_a_thread();
    creating.recv_timeout(LONG).unwrap();

    output.threads.close();
    output.begin();
    output.end_on_a_thread().recv_timeout(LONG / 2).unwrap();
    assert_eq!(output.created.load(SeqCst), 0);
    assert_eq!(output.inline.load(SeqCst), 1);

    go_on.send(()).unwrap();
    first.recv_timeout(LONG).unwrap();
    output.destroy();
    assert_eq!(output.created.load(SeqCst), 1);
    assert_eq!(output.stops.load(SeqCst), 2);
}

/// #7705: a thread that finished is joinable by the time anybody sees that it
/// finished, however short its work is. The C marked it joinable after it was
/// created, which could be later.
#[test]
fn a_finished_thread_is_never_seen_without_being_joinable() {
    for _ in 0..200 {
        let output = Arc::new(Shared::capturing());
        output.end();
        output.wait_until_no_end_works();
        // Nothing to join before it, then: about to be created, created, done.
        assert_eq!(
            output.copies(),
            [(false, false), (false, true), (true, true), (true, false)]
        );
        output.destroy();
    }
}

/// #7705: an end whose thread cannot be created goes on on its caller's thread.
/// It works all the time in between: nobody sees it finished, and nobody can
/// claim a shutdown thread, before its work is done.
#[test]
fn an_end_whose_thread_cannot_start_never_looks_finished() {
    let output = Arc::new(Shared {
        no_threads: true,
        ..Shared::capturing()
    });
    output.end();
    assert_eq!(output.inline.load(SeqCst), 1);
    assert_eq!(output.stops.load(SeqCst), 1);
    // Nothing to join before it, then: about to be created, not created, done.
    assert_eq!(
        output.copies(),
        [(false, false), (false, true), (false, true), (false, false)]
    );
    output.destroy();
}

/// A shutdown thread that cannot be created: nobody does its work, so no end
/// works, and the next end may try again.
#[test]
fn a_shutdown_thread_that_cannot_start_leaves_no_end_working() {
    let output = Arc::new(Shared {
        no_threads: true,
        ..Shared::default()
    });
    output.end();
    assert!(!output.threads.ending());
    assert_eq!(output.copies().last(), Some(&(false, false)));
    assert_eq!(output.inline.load(SeqCst), 0);
    assert!(output.threads.claim_shutdown().is_some());
    output.destroy();
}

/// Dropping an unused shutdown claim releases it for a later end.
#[test]
fn a_dropped_shutdown_claim_can_be_taken_again() {
    let output = Arc::new(Shared::default());
    let claim = output.threads.claim_shutdown();
    assert!(claim.is_some());
    drop(claim);
    let next = output.threads.claim_shutdown();
    assert!(next.is_some());
    drop(next);
    output.destroy();
}

/// A plain start token never clears another token's shutdown claim.
#[test]
fn a_plain_start_does_not_clear_a_shutdown_claim() {
    let output = Arc::new(Shared::default());
    let shutdown = output.threads.claim_shutdown().unwrap();
    let plain = output.threads.start().unwrap();
    let threads = Arc::clone(&output.threads);
    assert!(matches!(
        output.threads.start_end(Some(plain), move |builder| builder
            .spawn(move || threads.finish())),
        EndThreadStart::Started
    ));
    output.wait_until_no_end_works();
    assert!(
        output.threads.claim_shutdown().is_none(),
        "a plain start token cleared another token's shutdown claim"
    );
    drop(shutdown);
    let next = output.threads.claim_shutdown();
    assert!(next.is_some());
    drop(next);
    output.destroy();
}

/// #7705: a "deactivate" handler on the end thread asks whether the output can
/// begin, which joins the end thread. It cannot join itself, and is kept for
/// the next caller.
#[test]
fn an_end_thread_does_not_join_itself() {
    let output = Arc::new(Shared::capturing());
    let same = Arc::clone(&output);
    hook(&output.in_thread, move || same.threads.join());
    output.end();
    output.wait_until_no_end_works();
    assert_eq!(output.copies().last(), Some(&(true, false)));
    output.destroy();
}

/// #7927: once libobs answered the stop, a plugin's end sends no "stop" and
/// leaves the stop code and the stopping event to the one who answered. The
/// encoders that never started are still shut down.
#[test]
fn an_answered_stop_is_not_signalled_again() {
    let mut m = Model::new();
    m.answered = true;
    m.stop_code = ERROR;
    end_data_capture(&mut m, true);
    assert!(m.signals().is_empty());
    assert!(!m.stopping_set);
    assert_eq!(m.stop_code, ERROR);
    assert!(m.calls.contains(&Call::StartShutdownThread));

    // A capture that ran always sends its own.
    let mut m = Model::capturing();
    m.answered = true;
    end_data_capture(&mut m, true);
    assert_eq!(m.signals(), [OBS_OUTPUT_SUCCESS]);
}
