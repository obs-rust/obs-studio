//! Tier 1 for `obs_output::output_begin_data_capture` (#6261): the cases of
//! `test/cmocka/test_output_begin_data_capture.c` on a model output, plus
//! the order of every read and write and the route over every state.
use core::ffi::CStr;
use obs_output::output_begin_data_capture::{BEGIN_DATA_CAPTURE, Output, begin_data_capture};
use obs_output::output_start::{
    OBS_OUTPUT_AUDIO, OBS_OUTPUT_ENCODED, OBS_OUTPUT_SERVICE, OBS_OUTPUT_VIDEO,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Valid(&'static CStr),
    DelayActive,
    BeginDelayed,
    Active,
    ClearTotalFrames,
    ClearDeliveredPacket,
    Flags,
    ResetRaw,
    CanBegin,
    Pair,
    SetDataActive,
    Hook,
    BatchSize,
    ActivateService,
    /// "activate", with `data_active` and `active` as it sees them.
    SignalActivate {
        data_active: bool,
        active: bool,
    },
    SetActive,
    Reconnecting,
    /// "reconnect_success", with `reconnecting` as it sees it.
    SignalReconnectSuccess {
        reconnecting: bool,
    },
    ClearReconnecting,
    SignalStarting,
    /// "start", with `active` as it sees it.
    SignalStart {
        active: bool,
    },
    ClearStarting,
}

#[derive(Debug)]
#[allow(clippy::struct_excessive_bools)]
struct Model {
    null: bool,
    flags: u32,
    starting: bool,
    active: bool,
    data_active: bool,
    delay_active: bool,
    reconnecting: bool,
    delivered_packet: bool,
    total_frames: i64,
    /// What `begin_delayed_capture()` answers.
    delayed: bool,
    /// What `can_begin_data_capture()` answers.
    can_begin: bool,
    /// "activate" turns the delay on (a handler that does).
    delay_on_activate: bool,
    calls: Vec<Call>,
}

impl Model {
    /// The cmocka fixture's output: a raw audio output that is idle, still
    /// marked starting by its `obs_output_start()`.
    fn new() -> Self {
        Self {
            null: false,
            flags: OBS_OUTPUT_AUDIO,
            starting: true,
            active: false,
            data_active: false,
            delay_active: false,
            reconnecting: false,
            delivered_packet: true,
            total_frames: 42,
            delayed: true,
            can_begin: true,
            delay_on_activate: false,
            calls: Vec::new(),
        }
    }

    fn signals(&self) -> String {
        self.calls
            .iter()
            .filter_map(|c| match c {
                Call::SignalActivate { .. } => Some('a'),
                Call::SignalStart { .. } => Some('s'),
                Call::SignalStarting => Some('g'),
                Call::SignalReconnectSuccess { .. } => Some('r'),
                _ => None,
            })
            .collect()
    }

    fn has(&self, call: Call) -> bool {
        self.calls.contains(&call)
    }
}

impl Output for Model {
    fn valid(&mut self, func: &'static CStr) -> bool {
        self.calls.push(Call::Valid(func));
        !self.null
    }
    fn delay_active(&mut self) -> bool {
        self.calls.push(Call::DelayActive);
        self.delay_active
    }
    fn begin_delayed_capture(&mut self) -> bool {
        self.calls.push(Call::BeginDelayed);
        self.delayed
    }
    fn active(&mut self) -> bool {
        self.calls.push(Call::Active);
        self.active
    }
    fn clear_total_frames(&mut self) {
        self.calls.push(Call::ClearTotalFrames);
        self.total_frames = 0;
    }
    fn clear_delivered_packet(&mut self) {
        self.calls.push(Call::ClearDeliveredPacket);
        self.delivered_packet = false;
    }
    fn flags(&mut self) -> u32 {
        self.calls.push(Call::Flags);
        self.flags
    }
    fn reset_raw_output(&mut self) {
        self.calls.push(Call::ResetRaw);
    }
    fn can_begin_data_capture(&mut self) -> bool {
        self.calls.push(Call::CanBegin);
        self.can_begin
    }
    fn pair_encoders(&mut self) {
        self.calls.push(Call::Pair);
    }
    fn set_data_active(&mut self) {
        self.calls.push(Call::SetDataActive);
        self.data_active = true;
    }
    fn hook_data_capture(&mut self) {
        self.calls.push(Call::Hook);
    }
    fn calculate_batch_size(&mut self) {
        self.calls.push(Call::BatchSize);
    }
    fn activate_service(&mut self) {
        self.calls.push(Call::ActivateService);
    }
    fn signal_activate(&mut self) {
        self.calls.push(Call::SignalActivate {
            data_active: self.data_active,
            active: self.active,
        });
        if self.delay_on_activate {
            self.delay_active = true;
        }
    }
    fn set_active(&mut self) {
        self.calls.push(Call::SetActive);
        self.active = true;
    }
    fn reconnecting(&mut self) -> bool {
        self.calls.push(Call::Reconnecting);
        self.reconnecting
    }
    fn signal_reconnect_success(&mut self) {
        self.calls.push(Call::SignalReconnectSuccess {
            reconnecting: self.reconnecting,
        });
    }
    fn clear_reconnecting(&mut self) {
        self.calls.push(Call::ClearReconnecting);
        self.reconnecting = false;
    }
    fn signal_starting(&mut self) {
        self.calls.push(Call::SignalStarting);
    }
    fn signal_start(&mut self) {
        self.calls.push(Call::SignalStart {
            active: self.active,
        });
    }
    fn clear_starting(&mut self) {
        self.calls.push(Call::ClearStarting);
        self.starting = false;
    }
}

/// What a begin that did not get past the active test leaves.
fn assert_untouched(m: &Model) {
    assert_eq!(m.total_frames, 42);
    assert!(m.delivered_packet);
    assert!(!m.data_active);
    assert!(!m.has(Call::ResetRaw));
    assert!(!m.has(Call::CanBegin));
    assert!(!m.has(Call::Hook));
    assert_eq!(m.signals(), "");
}

/// `test_null_output`: the diagnostic names the public function, and nothing
/// else runs; `starting` is not touched.
#[test]
fn null_output() {
    let mut m = Model::new();
    m.null = true;
    assert!(!begin_data_capture(&mut m));
    assert_eq!(m.calls, [Call::Valid(BEGIN_DATA_CAPTURE)]);
    assert!(m.starting);
    assert_eq!(BEGIN_DATA_CAPTURE, c"obs_output_begin_data_capture");
}

/// `test_begin_idle`: everything is reset, `data_active` is set before
/// "activate", `active` only after it, then "start"; `starting` cleared.
#[test]
fn begin_idle() {
    let mut m = Model::new();
    assert!(begin_data_capture(&mut m));
    assert_eq!(m.total_frames, 0);
    assert!(!m.delivered_packet);
    assert!(m.data_active);
    assert!(m.active);
    assert!(!m.starting);
    assert_eq!(m.signals(), "as");
    assert!(m.has(Call::SignalActivate {
        data_active: true,
        active: false,
    }));
    assert!(m.has(Call::SignalStart { active: true }));
}

/// The full order of an idle raw audio output's begin.
#[test]
fn idle_call_order() {
    let mut m = Model::new();
    assert!(begin_data_capture(&mut m));
    assert_eq!(
        m.calls,
        [
            Call::Valid(BEGIN_DATA_CAPTURE),
            Call::DelayActive,
            Call::Active,
            Call::ClearTotalFrames,
            Call::ClearDeliveredPacket,
            Call::Flags,
            Call::ResetRaw,
            Call::CanBegin,
            Call::Flags,
            Call::SetDataActive,
            Call::Hook,
            Call::BatchSize,
            Call::Flags,
            Call::SignalActivate {
                data_active: true,
                active: false,
            },
            Call::SetActive,
            Call::Reconnecting,
            Call::DelayActive,
            Call::SignalStart { active: true },
            Call::ClearStarting,
        ]
    );
}

/// `test_begin_active_refused`: refused before anything is reset, and
/// `starting` still cleared.
#[test]
fn begin_active_refused() {
    let mut m = Model::new();
    m.active = true;
    assert!(!begin_data_capture(&mut m));
    assert_untouched(&m);
    assert!(!m.starting);
    assert_eq!(
        m.calls,
        [
            Call::Valid(BEGIN_DATA_CAPTURE),
            Call::DelayActive,
            Call::Active,
            Call::ClearStarting,
        ]
    );
}

/// `test_capture_check_refused`: the reset runs, the capture check refuses,
/// nothing is hooked or signalled, and `starting` is cleared.
#[test]
fn capture_check_refused() {
    let mut m = Model::new();
    m.can_begin = false;
    assert!(!begin_data_capture(&mut m));
    assert_eq!(m.total_frames, 0);
    assert!(!m.delivered_packet);
    assert!(m.has(Call::ResetRaw));
    assert!(!m.data_active);
    assert!(!m.active);
    assert!(!m.starting);
    assert_eq!(m.signals(), "");
    assert_eq!(
        m.calls.last().copied(),
        Some(Call::ClearStarting),
        "{:?}",
        m.calls
    );
    assert_eq!(m.calls.get(m.calls.len() - 2), Some(&Call::CanBegin));
}

/// An encoded output skips the raw reset.
#[test]
fn encoded_skips_raw_reset() {
    let mut m = Model::new();
    m.flags = OBS_OUTPUT_ENCODED | OBS_OUTPUT_AUDIO;
    assert!(begin_data_capture(&mut m));
    assert!(!m.has(Call::ResetRaw));
    assert!(!m.has(Call::Pair));
}

/// A video and audio output pairs its encoders after the capture check and
/// before `data_active`.
#[test]
fn video_and_audio_pair() {
    let mut m = Model::new();
    m.flags = OBS_OUTPUT_ENCODED | OBS_OUTPUT_VIDEO | OBS_OUTPUT_AUDIO;
    assert!(begin_data_capture(&mut m));
    let at = |c: Call| m.calls.iter().position(|x| *x == c).unwrap();
    assert!(at(Call::CanBegin) < at(Call::Pair));
    assert!(at(Call::Pair) < at(Call::SetDataActive));
    let mut v = Model::new();
    v.flags = OBS_OUTPUT_VIDEO;
    assert!(begin_data_capture(&mut v));
    assert!(!v.has(Call::Pair));
}

/// A service output activates its service after the batch size and before
/// "activate".
#[test]
fn service_activated() {
    let mut m = Model::new();
    m.flags = OBS_OUTPUT_ENCODED | OBS_OUTPUT_AUDIO | OBS_OUTPUT_SERVICE;
    assert!(begin_data_capture(&mut m));
    let at = |c: Call| m.calls.iter().position(|x| *x == c).unwrap();
    assert!(at(Call::BatchSize) < at(Call::ActivateService));
    assert!(
        at(Call::ActivateService)
            < m.calls
                .iter()
                .position(|x| matches!(x, Call::SignalActivate { .. }))
                .unwrap()
    );
    let mut n = Model::new();
    assert!(begin_data_capture(&mut n));
    assert!(!n.has(Call::ActivateService));
}

/// `test_begin_reconnecting`: "reconnect_success" instead of "start", with
/// `reconnecting` cleared only after the signal.
#[test]
fn begin_reconnecting() {
    let mut m = Model::new();
    m.reconnecting = true;
    assert!(begin_data_capture(&mut m));
    assert_eq!(m.signals(), "ar");
    assert!(m.has(Call::SignalReconnectSuccess { reconnecting: true }));
    assert!(!m.reconnecting);
    let tail = &m.calls[m.calls.len() - 4..];
    assert_eq!(
        tail,
        [
            Call::Reconnecting,
            Call::SignalReconnectSuccess { reconnecting: true },
            Call::ClearReconnecting,
            Call::ClearStarting,
        ]
    );
}

/// `test_begin_delay_turned_on`: a delay that becomes active during
/// "activate" turns "start" into "starting".
#[test]
fn begin_delay_turned_on() {
    let mut m = Model::new();
    m.delay_on_activate = true;
    assert!(begin_data_capture(&mut m));
    assert_eq!(m.signals(), "ag");
    assert!(m.active);
    assert!(!m.starting);
}

/// `test_begin_delayed` and `test_begin_delayed_reconnecting`: a delayed
/// output begins its delayed capture and returns its answer; nothing else
/// runs, and `starting` is cleared either way.
#[test]
fn begin_delayed() {
    for delayed in [true, false] {
        let mut m = Model::new();
        m.delay_active = true;
        m.delayed = delayed;
        assert_eq!(begin_data_capture(&mut m), delayed);
        assert_untouched(&m);
        assert!(!m.starting);
        assert_eq!(
            m.calls,
            [
                Call::Valid(BEGIN_DATA_CAPTURE),
                Call::DelayActive,
                Call::BeginDelayed,
                Call::ClearStarting,
            ]
        );
    }
}

/// Every route: the result and the last call over every state.
#[test]
fn every_state_routes() {
    for bits in 0..64u32 {
        let mut m = Model::new();
        m.delay_active = bits & 1 != 0;
        m.delayed = bits & 2 != 0;
        m.active = bits & 4 != 0;
        m.can_begin = bits & 8 != 0;
        m.reconnecting = bits & 16 != 0;
        m.delay_on_activate = bits & 32 != 0;
        let expected = if m.delay_active {
            m.delayed
        } else {
            !m.active && m.can_begin
        };
        let delay_on_activate = m.delay_on_activate;
        let reconnecting = m.reconnecting;
        let began = !m.delay_active && expected;
        assert_eq!(begin_data_capture(&mut m), expected, "{bits:#b}");
        assert_eq!(m.calls.last(), Some(&Call::ClearStarting), "{bits:#b}");
        assert!(!m.starting);
        let signals = if !began {
            ""
        } else if reconnecting {
            "ar"
        } else if delay_on_activate {
            "ag"
        } else {
            "as"
        };
        assert_eq!(m.signals(), signals, "{bits:#b}");
        assert_eq!(m.active, began || bits & 4 != 0, "{bits:#b}");
        assert_eq!(m.data_active, began, "{bits:#b}");
    }
}
