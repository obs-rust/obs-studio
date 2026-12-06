//! Tier 1 for `obs_output::output_pause_entry` (#6236): the cases of
//! `test/cmocka/test_output_pause.c` on a model output, plus the order of
//! every read and call.
use core::ffi::CStr;
use obs_output::output_pause_entry::{Output, PAUSE, SIGNAL_PAUSE, SIGNAL_UNPAUSE, pause};

/// `OBS_OUTPUT_VIDEO`, `OBS_OUTPUT_AUDIO`, `OBS_OUTPUT_ENCODED`,
/// `OBS_OUTPUT_CAN_PAUSE`.
const VIDEO: u32 = 1 << 0;
const AUDIO: u32 = 1 << 1;
const ENCODED: u32 = 1 << 2;
const CAN_PAUSE: u32 = 1 << 5;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    Valid(&'static CStr),
    Flags,
    Active,
    Paused,
    Encoded,
    EncodedPause(bool),
    RawPause(bool),
    SetPaused(bool),
    Signal(&'static CStr),
    Log(&'static CStr),
}

#[derive(Debug, Default)]
struct Model {
    null: bool,
    flags: u32,
    active: bool,
    paused: bool,
    /// The encoders' (or the raw record's) own pause state.
    inner_paused: bool,
    /// The encoders or the raw record refuse the change.
    refuse: bool,
    calls: Vec<Call>,
}

impl Model {
    fn raw() -> Self {
        Self {
            flags: VIDEO | AUDIO | CAN_PAUSE,
            active: true,
            ..Self::default()
        }
    }

    fn encoded() -> Self {
        Self {
            flags: VIDEO | AUDIO | ENCODED | CAN_PAUSE,
            ..Self::raw()
        }
    }

    fn take(&mut self) -> Vec<Call> {
        core::mem::take(&mut self.calls)
    }

    fn inner(&mut self, pause: bool) -> bool {
        if self.refuse || self.inner_paused == pause {
            return false;
        }
        self.inner_paused = pause;
        true
    }
}

impl Output for Model {
    fn valid(&mut self, func: &'static CStr) -> bool {
        self.calls.push(Call::Valid(func));
        !self.null
    }
    fn flags(&mut self) -> u32 {
        self.calls.push(Call::Flags);
        self.flags
    }
    fn active(&mut self) -> bool {
        self.calls.push(Call::Active);
        self.active
    }
    fn paused(&mut self) -> bool {
        self.calls.push(Call::Paused);
        self.paused
    }
    fn encoded(&mut self) -> bool {
        self.calls.push(Call::Encoded);
        self.flags & ENCODED != 0
    }
    fn encoded_pause(&mut self, pause: bool) -> bool {
        self.calls.push(Call::EncodedPause(pause));
        self.inner(pause)
    }
    fn raw_pause(&mut self, pause: bool) -> bool {
        self.calls.push(Call::RawPause(pause));
        self.inner(pause)
    }
    fn set_paused(&mut self, pause: bool) {
        self.calls.push(Call::SetPaused(pause));
        self.paused = pause;
    }
    fn signal(&mut self, signal: &'static CStr) {
        self.calls.push(Call::Signal(signal));
    }
    fn log_paused(&mut self, prefix: &'static CStr) {
        self.calls.push(Call::Log(prefix));
    }
}

/// The calls up to the route.
fn gates() -> Vec<Call> {
    vec![
        Call::Valid(PAUSE),
        Call::Flags,
        Call::Active,
        Call::Paused,
        Call::Encoded,
    ]
}

/// The calls of a change through `route` that succeeds.
fn changed(route: Call, pause: bool) -> Vec<Call> {
    let mut calls = gates();
    calls.extend([
        route,
        Call::SetPaused(pause),
        Call::Signal(if pause { SIGNAL_PAUSE } else { SIGNAL_UNPAUSE }),
        Call::Log(if pause { c"" } else { c"un" }),
    ]);
    calls
}

#[test]
fn the_names_are_the_public_ones() {
    assert_eq!(PAUSE, c"obs_output_pause");
    assert_eq!(SIGNAL_PAUSE, c"pause");
    assert_eq!(SIGNAL_UNPAUSE, c"unpause");
}

#[test]
fn null_output_diagnostic() {
    for p in [true, false] {
        let mut m = Model::raw();
        m.null = true;
        assert!(!pause(&mut m, p));
        assert_eq!(m.take(), vec![Call::Valid(PAUSE)]);
    }
}

/// Without `OBS_OUTPUT_CAN_PAUSE`, nothing else is read, active or not.
#[test]
fn needs_can_pause_flag() {
    for p in [true, false] {
        let mut m = Model::raw();
        m.flags &= !CAN_PAUSE;
        assert!(!pause(&mut m, p));
        assert_eq!(m.take(), vec![Call::Valid(PAUSE), Call::Flags]);
        assert!(!m.paused);
    }
}

#[test]
fn inactive_output_refuses() {
    for p in [true, false] {
        let mut m = Model::raw();
        m.active = false;
        m.paused = !p;
        assert!(!pause(&mut m, p));
        assert_eq!(
            m.take(),
            vec![Call::Valid(PAUSE), Call::Flags, Call::Active]
        );
        assert_eq!(m.paused, !p);
    }
}

/// Already in the wanted state: true, with no route, store, signal or log.
#[test]
fn already_in_that_state_succeeds_quietly() {
    for p in [true, false] {
        let mut m = Model::raw();
        m.paused = p;
        assert!(pause(&mut m, p));
        assert_eq!(
            m.take(),
            vec![Call::Valid(PAUSE), Call::Flags, Call::Active, Call::Paused]
        );
    }
}

#[test]
fn raw_pause_and_unpause() {
    let mut m = Model::raw();
    assert!(pause(&mut m, true));
    assert!(m.paused);
    assert_eq!(m.take(), changed(Call::RawPause(true), true));

    assert!(pause(&mut m, false));
    assert!(!m.paused);
    assert_eq!(m.take(), changed(Call::RawPause(false), false));
}

/// A raw record that refuses leaves `paused`, with no signal or log.
#[test]
fn raw_record_refuses() {
    let mut m = Model::raw();
    m.refuse = true;
    assert!(!pause(&mut m, true));
    assert!(!m.paused);
    let mut calls = gates();
    calls.push(Call::RawPause(true));
    assert_eq!(m.take(), calls);
}

#[test]
fn encoded_pause_and_unpause() {
    let mut m = Model::encoded();
    assert!(pause(&mut m, true));
    assert!(m.paused);
    assert_eq!(m.take(), changed(Call::EncodedPause(true), true));

    assert!(pause(&mut m, false));
    assert!(!m.paused);
    assert_eq!(m.take(), changed(Call::EncodedPause(false), false));
}

/// The encoders refusing (no video encoder, or one record that refuses)
/// leaves the output as it was.
#[test]
fn encoded_refusal_changes_nothing() {
    for p in [true, false] {
        let mut m = Model::encoded();
        m.paused = !p;
        m.inner_paused = !p;
        m.refuse = true;
        assert!(!pause(&mut m, p));
        assert_eq!(m.paused, !p);
        let mut calls = gates();
        calls.push(Call::EncodedPause(p));
        assert_eq!(m.take(), calls);
    }
}

/// `paused` and the route's own state disagreeing: the route answers.
#[test]
fn the_route_decides_when_out_of_step() {
    let mut m = Model::raw();
    m.inner_paused = true;
    assert!(!pause(&mut m, true));
    assert!(!m.paused);
}

/// Every flag word with `OBS_OUTPUT_CAN_PAUSE` routes by `encoded` alone.
#[test]
fn route_follows_encoded() {
    for flags in [CAN_PAUSE, CAN_PAUSE | VIDEO, CAN_PAUSE | ENCODED, u32::MAX] {
        let mut m = Model::raw();
        m.flags = flags;
        assert!(pause(&mut m, true));
        let route = if flags & ENCODED != 0 {
            Call::EncodedPause(true)
        } else {
            Call::RawPause(true)
        };
        assert_eq!(m.take(), changed(route, true), "{flags:#x}");
    }
}
