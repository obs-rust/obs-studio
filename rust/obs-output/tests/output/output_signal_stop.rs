//! Tier 1 for `obs_output::output_signal_stop` (#6244): the cases of
//! `test/cmocka/test_output_signal_stop.c` on a model output, plus the
//! order of every read and write.
use core::ffi::CStr;
use obs_output::output_reconnect::{OBS_OUTPUT_DISCONNECTED, OBS_OUTPUT_SUCCESS};
use obs_output::output_signal_stop::{Output, SIGNAL_STOP, signal_stop};

/// `OBS_OUTPUT_CONNECT_FAILED` and `OBS_OUTPUT_ERROR` of `obs-defs.h`.
const CONNECT_FAILED: i32 = -2;
const ERROR: i32 = -4;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    Valid(&'static CStr),
    SetStopCode(i32),
    RetryMax,
    AskCallback(i32),
    Reconnecting,
    DelayActive,
    AddRestartRef,
    SetReconnecting(bool),
    ReconnectComing,
    EndForReconnect,
    Reconnect(bool),
    ClearDelay,
    /// The capture end, with the stop code its "stop" signal reports.
    EndDataCapture(i32),
}

#[derive(Debug)]
struct Model {
    null: bool,
    retry_max: i32,
    /// A reconnect callback is set, and what it answers.
    callback: Option<bool>,
    reconnecting: bool,
    delay_active: bool,
    delay_capturing: bool,
    restart_refs: i64,
    stop_code: i32,
    calls: Vec<Call>,
}

impl Model {
    /// A registered output with reconnecting on (the cmocka fixture's
    /// settings), no callback, not reconnecting, no delay.
    fn new() -> Self {
        Self {
            null: false,
            retry_max: 20,
            callback: None,
            reconnecting: false,
            delay_active: false,
            delay_capturing: false,
            restart_refs: 0,
            stop_code: 99,
            calls: Vec::new(),
        }
    }

    fn take(&mut self) -> Vec<Call> {
        core::mem::take(&mut self.calls)
    }
}

impl Output for Model {
    fn valid(&mut self, func: &'static CStr) -> bool {
        self.calls.push(Call::Valid(func));
        !self.null
    }
    fn set_stop_code(&mut self, code: i32) {
        self.calls.push(Call::SetStopCode(code));
        self.stop_code = code;
    }
    fn reconnect_retry_max(&mut self) -> i32 {
        self.calls.push(Call::RetryMax);
        self.retry_max
    }
    fn check_reconnect_cb(&mut self, code: i32) -> bool {
        match self.callback {
            None => true,
            Some(allows) => {
                self.calls.push(Call::AskCallback(code));
                allows
            }
        }
    }
    fn reconnecting(&mut self) -> bool {
        self.calls.push(Call::Reconnecting);
        self.reconnecting
    }
    fn delay_active(&mut self) -> bool {
        self.calls.push(Call::DelayActive);
        self.delay_active
    }
    fn add_delay_restart_ref(&mut self) {
        self.calls.push(Call::AddRestartRef);
        self.restart_refs += 1;
    }
    fn set_reconnecting(&mut self, value: bool) {
        self.calls.push(Call::SetReconnecting(value));
        self.reconnecting = value;
    }
    fn reconnect_coming(&mut self) {
        self.calls.push(Call::ReconnectComing);
    }
    fn end_capture_for_reconnect(&mut self) {
        self.calls.push(Call::EndForReconnect);
        self.delay_capturing = false;
    }
    fn reconnect(&mut self, was_reconnecting: bool) {
        self.calls.push(Call::Reconnect(was_reconnecting));
        self.reconnecting = true;
    }
    fn clear_delay(&mut self) {
        self.calls.push(Call::ClearDelay);
        self.delay_capturing = false;
        self.delay_active = false;
    }
    /// The capture end signals "stop" with the stop code, then resets it.
    fn end_data_capture(&mut self) {
        self.calls.push(Call::EndDataCapture(self.stop_code));
        self.stop_code = OBS_OUTPUT_SUCCESS;
    }
}

/// The calls of the stop route after the reconnect decision, with no delay
/// and not reconnecting.
fn plain_stop(code: i32) -> Vec<Call> {
    vec![
        Call::DelayActive,
        Call::Reconnecting,
        Call::EndDataCapture(code),
    ]
}

/// The calls of the reconnect route after the reconnect decision, with no
/// delay.
fn plain_reconnect(was: bool) -> Vec<Call> {
    let mut calls = vec![Call::Reconnecting, Call::DelayActive, Call::DelayActive];
    if !was {
        // A first reconnect is announced before the capture ends (#8048).
        calls.push(Call::ReconnectComing);
    }
    calls.extend([Call::EndForReconnect, Call::Reconnect(was)]);
    calls
}

fn with(prefix: &[Call], rest: Vec<Call>) -> Vec<Call> {
    let mut v = prefix.to_vec();
    v.extend(rest);
    v
}

#[test]
fn the_name_is_the_public_entry() {
    assert_eq!(SIGNAL_STOP, c"obs_output_signal_stop");
}

#[test]
fn null_output_diagnostic() {
    let mut m = Model::new();
    m.null = true;
    signal_stop(&mut m, OBS_OUTPUT_DISCONNECTED);
    assert_eq!(m.take(), vec![Call::Valid(SIGNAL_STOP)]);
    assert_eq!(m.stop_code, 99);
}

#[test]
fn disconnect_without_reconnect_stops() {
    let mut m = Model::new();
    m.retry_max = 0;
    m.callback = Some(true);
    signal_stop(&mut m, OBS_OUTPUT_DISCONNECTED);
    let prefix = [
        Call::Valid(SIGNAL_STOP),
        Call::SetStopCode(OBS_OUTPUT_DISCONNECTED),
        Call::RetryMax,
        Call::Reconnecting,
    ];
    assert_eq!(m.take(), with(&prefix, plain_stop(OBS_OUTPUT_DISCONNECTED)));
    assert_eq!(m.stop_code, OBS_OUTPUT_SUCCESS);
    assert!(!m.reconnecting);
}

#[test]
fn a_negative_retry_max_is_off() {
    let mut m = Model::new();
    m.retry_max = -1;
    m.callback = Some(true);
    signal_stop(&mut m, OBS_OUTPUT_DISCONNECTED);
    assert!(
        !m.calls
            .contains(&Call::AskCallback(OBS_OUTPUT_DISCONNECTED))
    );
    assert!(m.calls.ends_with(&plain_stop(OBS_OUTPUT_DISCONNECTED)));
}

#[test]
fn success_stops() {
    let mut m = Model::new();
    m.callback = Some(true);
    signal_stop(&mut m, OBS_OUTPUT_SUCCESS);
    let prefix = [
        Call::Valid(SIGNAL_STOP),
        Call::SetStopCode(OBS_OUTPUT_SUCCESS),
        Call::RetryMax,
        Call::AskCallback(OBS_OUTPUT_SUCCESS),
        Call::Reconnecting,
    ];
    assert_eq!(m.take(), with(&prefix, plain_stop(OBS_OUTPUT_SUCCESS)));
    assert!(!m.reconnecting);
}

#[test]
fn other_failure_stops() {
    let mut m = Model::new();
    signal_stop(&mut m, ERROR);
    let prefix = [
        Call::Valid(SIGNAL_STOP),
        Call::SetStopCode(ERROR),
        Call::RetryMax,
        Call::Reconnecting,
    ];
    assert_eq!(m.take(), with(&prefix, plain_stop(ERROR)));
    assert_eq!(m.stop_code, OBS_OUTPUT_SUCCESS);
    assert!(!m.reconnecting);
}

#[test]
fn disconnect_reconnects() {
    let mut m = Model::new();
    signal_stop(&mut m, OBS_OUTPUT_DISCONNECTED);
    let prefix = [
        Call::Valid(SIGNAL_STOP),
        Call::SetStopCode(OBS_OUTPUT_DISCONNECTED),
        Call::RetryMax,
        Call::Reconnecting,
    ];
    assert_eq!(m.take(), with(&prefix, plain_reconnect(false)));
    assert_eq!(m.stop_code, OBS_OUTPUT_DISCONNECTED);
    assert!(m.reconnecting);
}

#[test]
fn callback_veto_stops() {
    let mut m = Model::new();
    m.callback = Some(false);
    signal_stop(&mut m, OBS_OUTPUT_DISCONNECTED);
    // The veto decides at once: `reconnecting` is not loaded for it.
    let prefix = [
        Call::Valid(SIGNAL_STOP),
        Call::SetStopCode(OBS_OUTPUT_DISCONNECTED),
        Call::RetryMax,
        Call::AskCallback(OBS_OUTPUT_DISCONNECTED),
    ];
    assert_eq!(m.take(), with(&prefix, plain_stop(OBS_OUTPUT_DISCONNECTED)));
    assert!(!m.reconnecting);
}

#[test]
fn callback_veto_stops_a_reconnect_in_progress() {
    let mut m = Model::new();
    m.callback = Some(false);
    m.reconnecting = true;
    signal_stop(&mut m, CONNECT_FAILED);
    assert!(m.calls.ends_with(&[
        Call::AskCallback(CONNECT_FAILED),
        Call::DelayActive,
        Call::Reconnecting,
        Call::SetReconnecting(false),
        Call::EndDataCapture(CONNECT_FAILED),
    ]));
    assert!(!m.reconnecting);
}

#[test]
fn callback_allow_reconnects() {
    let mut m = Model::new();
    m.callback = Some(true);
    signal_stop(&mut m, OBS_OUTPUT_DISCONNECTED);
    let prefix = [
        Call::Valid(SIGNAL_STOP),
        Call::SetStopCode(OBS_OUTPUT_DISCONNECTED),
        Call::RetryMax,
        Call::AskCallback(OBS_OUTPUT_DISCONNECTED),
        Call::Reconnecting,
    ];
    assert_eq!(m.take(), with(&prefix, plain_reconnect(false)));
    assert!(m.reconnecting);
}

#[test]
fn reconnecting_retries_any_failure() {
    let mut m = Model::new();
    m.reconnecting = true;
    signal_stop(&mut m, CONNECT_FAILED);
    let prefix = [
        Call::Valid(SIGNAL_STOP),
        Call::SetStopCode(CONNECT_FAILED),
        Call::RetryMax,
        Call::Reconnecting,
    ];
    assert_eq!(m.take(), with(&prefix, plain_reconnect(true)));
    assert!(m.reconnecting);
}

/// Reconnecting turned off meanwhile: a failed attempt still retries.
#[test]
fn reconnecting_retries_with_reconnect_off() {
    let mut m = Model::new();
    m.retry_max = 0;
    m.callback = Some(false);
    m.reconnecting = true;
    signal_stop(&mut m, ERROR);
    let prefix = [
        Call::Valid(SIGNAL_STOP),
        Call::SetStopCode(ERROR),
        Call::RetryMax,
        Call::Reconnecting,
    ];
    assert_eq!(m.take(), with(&prefix, plain_reconnect(true)));
}

/// `stopped_reconnect_is_dropped`: whether a stopped reconnect is dropped
/// is `output_reconnect()`'s (C) decision; the entry hands it a failure
/// while reconnecting as any retry.
#[test]
fn stopped_reconnect_is_handed_to_the_reconnect() {
    let mut m = Model::new();
    m.reconnecting = true;
    signal_stop(&mut m, ERROR);
    assert!(m.calls.ends_with(&plain_reconnect(true)));
    assert_eq!(m.stop_code, ERROR);
}

#[test]
fn reconnecting_success_stops() {
    let mut m = Model::new();
    m.reconnecting = true;
    signal_stop(&mut m, OBS_OUTPUT_SUCCESS);
    let prefix = [
        Call::Valid(SIGNAL_STOP),
        Call::SetStopCode(OBS_OUTPUT_SUCCESS),
        Call::RetryMax,
        Call::Reconnecting,
        Call::DelayActive,
        Call::Reconnecting,
        Call::SetReconnecting(false),
        Call::EndDataCapture(OBS_OUTPUT_SUCCESS),
    ];
    assert_eq!(m.take(), prefix.to_vec());
    assert!(!m.reconnecting);
}

#[test]
fn stop_clears_delay_flags() {
    let mut m = Model::new();
    m.retry_max = 0;
    m.delay_active = true;
    m.delay_capturing = true;
    signal_stop(&mut m, OBS_OUTPUT_DISCONNECTED);
    assert!(m.calls.ends_with(&[
        Call::DelayActive,
        Call::ClearDelay,
        Call::Reconnecting,
        Call::EndDataCapture(OBS_OUTPUT_DISCONNECTED),
    ]));
    assert!(!m.delay_active);
    assert!(!m.delay_capturing);
    assert_eq!(m.restart_refs, 0);
}

#[test]
fn reconnect_holds_active_delay() {
    let mut m = Model::new();
    m.delay_active = true;
    m.delay_capturing = true;
    signal_stop(&mut m, OBS_OUTPUT_DISCONNECTED);
    // The restart reference, then reconnecting (#5722), both before the
    // capture ends; the reconnect still gets the state from before.
    assert!(m.calls.ends_with(&[
        Call::Reconnecting,
        Call::DelayActive,
        Call::AddRestartRef,
        Call::DelayActive,
        Call::SetReconnecting(true),
        Call::ReconnectComing,
        Call::EndForReconnect,
        Call::Reconnect(false),
    ]));
    assert_eq!(m.restart_refs, 1);
    assert!(m.reconnecting);
    assert!(m.delay_active);
    assert!(!m.delay_capturing);
}

/// An active delay while already reconnecting: `was_reconnecting` is read
/// before reconnecting is set again.
#[test]
fn reconnect_with_delay_keeps_the_state_from_before() {
    let mut m = Model::new();
    m.reconnecting = true;
    m.delay_active = true;
    signal_stop(&mut m, ERROR);
    assert!(m.calls.ends_with(&[
        Call::Reconnecting,
        Call::Reconnecting,
        Call::DelayActive,
        Call::AddRestartRef,
        Call::DelayActive,
        Call::SetReconnecting(true),
        Call::EndForReconnect,
        Call::Reconnect(true),
    ]));
}

/// Every code on every state: the route matches `can_reconnect()`.
#[test]
fn the_route_follows_the_policy() {
    for retry_max in [-1, 0, 1, 20] {
        for callback in [None, Some(false), Some(true)] {
            for reconnecting in [false, true] {
                for code in [
                    OBS_OUTPUT_SUCCESS,
                    -1,
                    CONNECT_FAILED,
                    -3,
                    ERROR,
                    OBS_OUTPUT_DISCONNECTED,
                    -6,
                    1,
                ] {
                    let mut m = Model::new();
                    m.retry_max = retry_max;
                    m.callback = callback;
                    m.reconnecting = reconnecting;
                    signal_stop(&mut m, code);
                    let on = retry_max > 0;
                    let vetoed = on && callback == Some(false);
                    let asked = on && callback.is_some();
                    let reconnects = !vetoed
                        && ((reconnecting && code != OBS_OUTPUT_SUCCESS)
                            || (on && code == OBS_OUTPUT_DISCONNECTED));
                    let case = (retry_max, callback, reconnecting, code);
                    assert_eq!(
                        m.calls.contains(&Call::AskCallback(code)),
                        asked,
                        "{case:?}"
                    );
                    assert_eq!(
                        m.calls.contains(&Call::Reconnect(reconnecting)),
                        reconnects,
                        "{case:?}"
                    );
                    assert_eq!(
                        m.calls.contains(&Call::EndDataCapture(code)),
                        !reconnects,
                        "{case:?}"
                    );
                }
            }
        }
    }
}

/// A first reconnect is announced before the capture ends, so a stop that
/// finds the output neither active nor reconnecting yet is still seen by the
/// reconnect (#8048), with and without an active delay.
#[test]
fn a_first_reconnect_is_announced_before_the_capture_ends() {
    for delay_active in [false, true] {
        let mut m = Model::new();
        m.delay_active = delay_active;
        signal_stop(&mut m, OBS_OUTPUT_DISCONNECTED);
        let calls = m.take();
        let coming = calls.iter().position(|c| *c == Call::ReconnectComing);
        let end = calls.iter().position(|c| *c == Call::EndForReconnect);
        assert!(coming.is_some() && coming < end, "{calls:?}");
    }
}

/// A retry is already reconnecting, and a stop route reconnects nothing:
/// neither announces a reconnect.
#[test]
fn only_a_first_reconnect_is_announced() {
    let mut m = Model::new();
    m.reconnecting = true;
    signal_stop(&mut m, ERROR);
    assert!(m.calls.contains(&Call::Reconnect(true)));
    assert!(!m.take().contains(&Call::ReconnectComing));

    let mut m = Model::new();
    m.retry_max = 0;
    signal_stop(&mut m, OBS_OUTPUT_DISCONNECTED);
    assert!(!m.take().contains(&Call::ReconnectComing));
}
