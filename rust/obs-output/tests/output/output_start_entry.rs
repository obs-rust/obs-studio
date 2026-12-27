//! Tier 1 for `obs_output::output_start_entry` (#6242, #8092): the cases of
//! `test/cmocka/test_output_start.c` on a model output, plus the order of
//! every read and write and the reset lock held on each path.
use core::ffi::CStr;
use obs_output::output_start::{OBS_OUTPUT_AUDIO, OBS_OUTPUT_SERVICE, OBS_OUTPUT_VIDEO};
use obs_output::output_start_entry::{Output, START, start};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    Valid(&'static CStr),
    HasData,
    ResetLock,
    Starting,
    DelayActive,
    WarnAlreadyStarting,
    Flags,
    CanTryToConnect,
    Initialize,
    DelaySec,
    DelayStart,
    ActualStart,
    SignalStarting,
    ResetUnlock,
}

#[derive(Debug)]
struct Model {
    null: bool,
    data: bool,
    starting: bool,
    delay_active: bool,
    flags: u32,
    can_connect: bool,
    initializes: bool,
    delay_sec: u32,
    /// What `obs_output_delay_start()` answers.
    delay_starts: bool,
    /// What `obs_output_actual_start_checked()` answers.
    actual_starts: bool,
    locked: bool,
    calls: Vec<Call>,
}

impl Model {
    /// A registered raw output with plugin data whose start succeeds.
    fn new() -> Self {
        Self {
            null: false,
            data: true,
            starting: false,
            delay_active: false,
            flags: OBS_OUTPUT_VIDEO | OBS_OUTPUT_AUDIO,
            can_connect: true,
            initializes: true,
            delay_sec: 0,
            delay_starts: true,
            actual_starts: true,
            locked: false,
            calls: Vec::new(),
        }
    }

    fn service() -> Self {
        let mut m = Self::new();
        m.flags |= OBS_OUTPUT_SERVICE;
        m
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
    fn has_data(&mut self) -> bool {
        self.calls.push(Call::HasData);
        self.data
    }
    fn reset_lock(&mut self) {
        assert!(!self.locked, "took the reset lock twice");
        self.calls.push(Call::ResetLock);
        self.locked = true;
    }
    fn reset_unlock(&mut self) {
        assert!(self.locked, "released a reset lock it did not hold");
        self.calls.push(Call::ResetUnlock);
        self.locked = false;
    }
    fn starting(&mut self) -> bool {
        self.calls.push(Call::Starting);
        self.starting
    }
    fn delay_active(&mut self) -> bool {
        self.calls.push(Call::DelayActive);
        self.delay_active
    }
    fn warn_already_starting(&mut self) {
        self.calls.push(Call::WarnAlreadyStarting);
    }
    fn flags(&mut self) -> u32 {
        self.calls.push(Call::Flags);
        self.flags
    }
    fn service_can_try_to_connect(&mut self) -> bool {
        self.calls.push(Call::CanTryToConnect);
        self.can_connect
    }
    fn service_initialize(&mut self) -> bool {
        self.calls.push(Call::Initialize);
        self.initializes
    }
    fn delay_sec(&mut self) -> u32 {
        self.calls.push(Call::DelaySec);
        self.delay_sec
    }
    fn delay_start(&mut self) -> bool {
        assert!(self.locked, "delayed start outside the reset lock");
        self.calls.push(Call::DelayStart);
        self.delay_starts
    }
    /// The plugin's start: a successful one leaves the output starting.
    fn actual_start(&mut self) -> bool {
        assert!(!self.locked, "actual start under the reset lock");
        self.calls.push(Call::ActualStart);
        if self.actual_starts {
            self.starting = true;
        }
        self.actual_starts
    }
    fn signal_starting(&mut self) {
        self.calls.push(Call::SignalStarting);
    }
}

/// The calls up to the flags of an output with data that is not starting.
fn gates() -> Vec<Call> {
    vec![
        Call::Valid(START),
        Call::HasData,
        Call::ResetLock,
        Call::Starting,
        Call::Flags,
    ]
}

#[test]
fn the_name_is_the_public_entry() {
    assert_eq!(START, c"obs_output_start");
}

#[test]
fn null_output_diagnostic() {
    let mut m = Model::new();
    m.null = true;
    assert!(!start(&mut m));
    assert_eq!(m.take(), vec![Call::Valid(START)]);
}

#[test]
fn output_without_data_is_refused() {
    let mut m = Model::new();
    m.data = false;
    m.starting = true;
    assert!(!start(&mut m));
    assert_eq!(m.take(), vec![Call::Valid(START), Call::HasData]);
}

#[test]
fn start_runs_plugin_then_signals() {
    let mut m = Model::new();
    assert!(start(&mut m));
    let mut calls = gates();
    calls.extend([
        Call::DelaySec,
        Call::ResetUnlock,
        Call::ActualStart,
        Call::SignalStarting,
    ]);
    assert_eq!(m.take(), calls);
    assert!(m.starting);
}

#[test]
fn failed_start_sends_no_signal() {
    let mut m = Model::new();
    m.actual_starts = false;
    assert!(!start(&mut m));
    let mut calls = gates();
    calls.extend([Call::DelaySec, Call::ResetUnlock, Call::ActualStart]);
    assert_eq!(m.take(), calls);
}

/// `delay_active` is read only while starting.
#[test]
fn second_start_is_refused() {
    let mut m = Model::new();
    assert!(start(&mut m));
    m.take();
    assert!(!start(&mut m));
    assert_eq!(
        m.take(),
        vec![
            Call::Valid(START),
            Call::HasData,
            Call::ResetLock,
            Call::Starting,
            Call::DelayActive,
            Call::WarnAlreadyStarting,
            Call::ResetUnlock
        ]
    );
}

#[test]
fn active_delay_restarts_while_starting() {
    let mut m = Model::new();
    m.starting = true;
    m.delay_active = true;
    m.delay_sec = 10;
    assert!(start(&mut m));
    assert_eq!(
        m.take(),
        vec![
            Call::Valid(START),
            Call::HasData,
            Call::ResetLock,
            Call::Starting,
            Call::DelayActive,
            Call::Flags,
            Call::DelaySec,
            Call::DelayStart,
            Call::ResetUnlock
        ]
    );
}

#[test]
fn active_delay_without_raw_delay_starts_again() {
    let mut m = Model::new();
    m.starting = true;
    m.delay_active = true;
    assert!(start(&mut m));
    assert_eq!(
        m.take(),
        vec![
            Call::Valid(START),
            Call::HasData,
            Call::ResetLock,
            Call::Starting,
            Call::DelayActive,
            Call::Flags,
            Call::DelaySec,
            Call::ResetUnlock,
            Call::ActualStart,
            Call::SignalStarting
        ]
    );
}

/// The delayed start's answer is returned as is, and no signal is sent.
#[test]
fn raw_delay_hands_off_to_delayed_start() {
    for answer in [true, false] {
        let mut m = Model::new();
        m.delay_sec = 1;
        m.delay_starts = answer;
        assert_eq!(start(&mut m), answer);
        let mut calls = gates();
        calls.extend([Call::DelaySec, Call::DelayStart, Call::ResetUnlock]);
        assert_eq!(m.take(), calls);
    }
}

#[test]
fn service_gate_then_start() {
    let mut m = Model::service();
    assert!(start(&mut m));
    let mut calls = gates();
    calls.extend([
        Call::CanTryToConnect,
        Call::Initialize,
        Call::DelaySec,
        Call::ResetUnlock,
        Call::ActualStart,
        Call::SignalStarting,
    ]);
    assert_eq!(m.take(), calls);
}

/// Covers the cmocka case of a service output with no service, whose
/// can-connect check refuses a NULL service.
#[test]
fn service_cannot_connect_refuses() {
    let mut m = Model::service();
    m.can_connect = false;
    assert!(!start(&mut m));
    let mut calls = gates();
    calls.extend([Call::CanTryToConnect, Call::ResetUnlock]);
    assert_eq!(m.take(), calls);
}

#[test]
fn service_initialize_failure_refuses() {
    let mut m = Model::service();
    m.initializes = false;
    assert!(!start(&mut m));
    let mut calls = gates();
    calls.extend([Call::CanTryToConnect, Call::Initialize, Call::ResetUnlock]);
    assert_eq!(m.take(), calls);
}

#[test]
fn service_gate_before_delayed_start() {
    let mut m = Model::service();
    m.delay_sec = 5;
    m.can_connect = false;
    assert!(!start(&mut m));
    let mut calls = gates();
    calls.extend([Call::CanTryToConnect, Call::ResetUnlock]);
    assert_eq!(m.take(), calls);
}

#[test]
fn starting_refusal_before_service_gate() {
    let mut m = Model::service();
    m.starting = true;
    assert!(!start(&mut m));
    assert_eq!(
        m.take(),
        vec![
            Call::Valid(START),
            Call::HasData,
            Call::ResetLock,
            Call::Starting,
            Call::DelayActive,
            Call::WarnAlreadyStarting,
            Call::ResetUnlock
        ]
    );
}

/// A raw output never asks the service.
#[test]
fn raw_output_skips_the_service() {
    let mut m = Model::new();
    m.can_connect = false;
    m.initializes = false;
    assert!(start(&mut m));
    let mut calls = gates();
    calls.extend([
        Call::DelaySec,
        Call::ResetUnlock,
        Call::ActualStart,
        Call::SignalStarting,
    ]);
    assert_eq!(m.take(), calls);
}
