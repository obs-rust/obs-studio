//! Tier 1 for `obs_output::output_initialize_encoders` (#6212): the cases
//! of `test/cmocka/test_output_initialize_encoders.c` on a model output,
//! plus the order of every read and call.
use core::ffi::CStr;
use obs_output::output_initialize_encoders::{INITIALIZE_ENCODERS, Output, initialize_encoders};

const VIDEO: u32 = 1 << 0;
const AUDIO: u32 = 1 << 1;
const ENCODED: u32 = 1 << 2;
const VIDEO_SLOTS: usize = 10;
const AUDIO_SLOTS: usize = 6;

/// An encoder: its number, unique across both kinds.
type Enc = u8;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    Valid(&'static CStr),
    FlagEncoded(&'static CStr),
    Active,
    DelayActive,
    Flags,
    Video(usize),
    Audio(usize),
    Initialize(Enc),
    TakeLastError(Enc),
}

#[derive(Clone, Debug)]
struct Model {
    null: bool,
    flags: u32,
    active: bool,
    delay_active: bool,
    video: [Option<Enc>; VIDEO_SLOTS],
    audio: [Option<Enc>; AUDIO_SLOTS],
    /// The encoders whose initialization fails.
    failing: Vec<Enc>,
    initialized: Vec<Enc>,
    last_error: Option<Enc>,
    calls: Vec<Call>,
}

impl Model {
    /// The fixture of the C test: an encoded audio/video output with
    /// encoders 1 and 2 in video slots 1 and 9, 3 and 4 in audio slots 1
    /// and 5.
    fn new() -> Self {
        let mut video = [None; VIDEO_SLOTS];
        video[1] = Some(1);
        video[VIDEO_SLOTS - 1] = Some(2);
        let mut audio = [None; AUDIO_SLOTS];
        audio[1] = Some(3);
        audio[AUDIO_SLOTS - 1] = Some(4);
        Self {
            null: false,
            flags: ENCODED | VIDEO | AUDIO,
            active: false,
            delay_active: false,
            video,
            audio,
            failing: Vec::new(),
            initialized: Vec::new(),
            last_error: None,
            calls: Vec::new(),
        }
    }

    fn take_calls(&mut self) -> Vec<Call> {
        core::mem::take(&mut self.calls)
    }

    fn initializations(&self) -> Vec<Enc> {
        self.calls
            .iter()
            .filter_map(|c| match c {
                Call::Initialize(e) => Some(*e),
                _ => None,
            })
            .collect()
    }
}

impl Output for Model {
    type Encoder = Enc;

    fn valid(&mut self, func: &'static CStr) -> bool {
        self.calls.push(Call::Valid(func));
        !self.null
    }
    fn flag_encoded(&mut self, func: &'static CStr) -> bool {
        self.calls.push(Call::FlagEncoded(func));
        self.flags & ENCODED != 0
    }
    fn active(&mut self) -> bool {
        self.calls.push(Call::Active);
        self.active
    }
    fn delay_active(&mut self) -> bool {
        self.calls.push(Call::DelayActive);
        self.delay_active
    }
    fn flags(&mut self) -> u32 {
        self.calls.push(Call::Flags);
        self.flags
    }
    fn video_slots(&self) -> usize {
        VIDEO_SLOTS
    }
    fn audio_slots(&self) -> usize {
        AUDIO_SLOTS
    }
    fn video_encoder(&mut self, index: usize) -> Option<Enc> {
        self.calls.push(Call::Video(index));
        self.video[index]
    }
    fn audio_encoder(&mut self, index: usize) -> Option<Enc> {
        self.calls.push(Call::Audio(index));
        self.audio[index]
    }
    fn initialize(&mut self, encoder: Enc) -> bool {
        self.calls.push(Call::Initialize(encoder));
        if self.failing.contains(&encoder) {
            return false;
        }
        self.initialized.push(encoder);
        true
    }
    fn take_last_error(&mut self, encoder: Enc) {
        self.calls.push(Call::TakeLastError(encoder));
        self.last_error = Some(encoder);
    }
}

#[test]
fn null_and_raw_refuse() {
    let mut m = Model::new();
    m.null = true;
    assert!(!initialize_encoders(&mut m, u32::MAX));
    assert_eq!(m.take_calls(), [Call::Valid(INITIALIZE_ENCODERS)]);

    let mut m = Model::new();
    m.flags = VIDEO | AUDIO;
    assert!(!initialize_encoders(&mut m, 0));
    assert_eq!(
        m.take_calls(),
        [
            Call::Valid(INITIALIZE_ENCODERS),
            Call::FlagEncoded(INITIALIZE_ENCODERS)
        ]
    );
    assert_eq!(m.last_error, None);
}

#[test]
fn active_uses_only_delay() {
    for delay in [false, true] {
        let mut m = Model::new();
        m.active = true;
        m.delay_active = delay;
        assert_eq!(initialize_encoders(&mut m, u32::MAX), delay);
        assert_eq!(
            m.take_calls(),
            [
                Call::Valid(INITIALIZE_ENCODERS),
                Call::FlagEncoded(INITIALIZE_ENCODERS),
                Call::Active,
                Call::DelayActive
            ]
        );
        assert!(m.initialized.is_empty());
    }
}

#[test]
fn sparse_order_and_ignored_flags() {
    for flags in [AUDIO, u32::MAX, 0] {
        let mut m = Model::new();
        assert!(initialize_encoders(&mut m, flags));
        assert_eq!(m.initialized, [1, 2, 3, 4]);
        assert_eq!(m.last_error, None);
    }
}

#[test]
fn every_slot_is_read_in_order() {
    let mut m = Model::new();
    assert!(initialize_encoders(&mut m, 0));
    let mut expected = vec![
        Call::Valid(INITIALIZE_ENCODERS),
        Call::FlagEncoded(INITIALIZE_ENCODERS),
        Call::Active,
        Call::Flags,
    ];
    for i in 0..VIDEO_SLOTS {
        expected.push(Call::Video(i));
        match i {
            1 => expected.push(Call::Initialize(1)),
            9 => expected.push(Call::Initialize(2)),
            _ => {}
        }
    }
    expected.push(Call::Flags);
    for i in 0..AUDIO_SLOTS {
        expected.push(Call::Audio(i));
        match i {
            1 => expected.push(Call::Initialize(3)),
            5 => expected.push(Call::Initialize(4)),
            _ => {}
        }
    }
    assert_eq!(m.take_calls(), expected);
}

#[test]
fn inactive_delay_still_initializes() {
    let mut m = Model::new();
    m.delay_active = true;
    assert!(initialize_encoders(&mut m, 0));
    assert_eq!(m.initialized, [1, 2, 3, 4]);
    assert!(!m.calls.contains(&Call::DelayActive));
}

#[test]
fn output_flags_select_types() {
    let mut m = Model::new();
    m.flags = ENCODED;
    assert!(initialize_encoders(&mut m, VIDEO | AUDIO));
    assert!(m.initialized.is_empty());

    let mut m = Model::new();
    m.flags = ENCODED | AUDIO;
    assert!(initialize_encoders(&mut m, VIDEO));
    assert_eq!(m.initialized, [3, 4]);

    let mut m = Model::new();
    m.flags = ENCODED | VIDEO;
    assert!(initialize_encoders(&mut m, AUDIO));
    assert_eq!(m.initialized, [1, 2]);
    assert!(!m.calls.iter().any(|c| matches!(c, Call::Audio(_))));
}

/// Encoder `failing` fails: everything before it is initialized, nothing
/// after it is tried, and its last error is the output's.
fn run_failure(failing: Enc) {
    let mut m = Model::new();
    m.failing.push(failing);
    assert!(!initialize_encoders(&mut m, 0));
    assert_eq!(m.initializations(), (1..=failing).collect::<Vec<_>>());
    assert_eq!(m.initialized, (1..failing).collect::<Vec<_>>());
    assert_eq!(m.last_error, Some(failing));
    assert_eq!(m.calls.last(), Some(&Call::TakeLastError(failing)));

    // Once it succeeds, the call goes through and initializes them all again.
    m.failing.clear();
    m.initialized.clear();
    m.calls.clear();
    assert!(initialize_encoders(&mut m, u32::MAX));
    assert_eq!(m.initialized, [1, 2, 3, 4]);
}

#[test]
fn first_video_failure() {
    run_failure(1);
}

#[test]
fn last_video_failure() {
    run_failure(2);
}

#[test]
fn first_audio_failure() {
    run_failure(3);
}

#[test]
fn last_audio_failure() {
    run_failure(4);
}

#[test]
fn empty_slots_succeed() {
    let mut m = Model::new();
    m.video = [None; VIDEO_SLOTS];
    m.audio = [None; AUDIO_SLOTS];
    assert!(initialize_encoders(&mut m, u32::MAX));
    assert!(m.initialized.is_empty());
    assert_eq!(m.last_error, None);
    assert_eq!(
        m.calls
            .iter()
            .filter(|c| matches!(c, Call::Video(_)))
            .count(),
        VIDEO_SLOTS
    );
    assert_eq!(
        m.calls
            .iter()
            .filter(|c| matches!(c, Call::Audio(_)))
            .count(),
        AUDIO_SLOTS
    );
}
