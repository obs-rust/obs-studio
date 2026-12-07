//! Tier 1 for `obs_output::output_remove_encoder` (#6259): the cases of
//! `test/cmocka/test_output_remove_encoder.c` on a model output, plus the
//! public entry's active gate, a NULL output, an encoder of neither type and
//! the order of every read and write.
use core::ffi::CStr;
use obs_output::output_remove_encoder::{
    Output, REMOVE_ENCODER, REMOVE_ENCODER_INTERNAL, remove_encoder, remove_encoder_internal,
};
use obs_output::output_slots::{
    MAX_OUTPUT_AUDIO_ENCODERS, MAX_OUTPUT_VIDEO_ENCODERS, OBS_ENCODER_AUDIO, OBS_ENCODER_VIDEO,
    SlotKind,
};

/// The encoder being removed; other encoders are other numbers, 0 is NULL.
const DOOMED: u32 = 7;
const KEPT: u32 = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    Valid(&'static CStr),
    Active,
    EncoderType,
    Slot(SlotKind, usize),
    Clear(SlotKind, usize),
    /// The release, with the slot's content when it runs.
    Release(u32, u32),
}

#[derive(Debug)]
struct Model {
    null: bool,
    active: bool,
    encoder_type: i32,
    video: [u32; MAX_OUTPUT_VIDEO_ENCODERS],
    audio: [u32; MAX_OUTPUT_AUDIO_ENCODERS],
    /// The slot last read, so a release can show whether it was cleared.
    last: (SlotKind, usize),
    released: Vec<u32>,
    calls: Vec<Call>,
}

impl Model {
    /// An idle output with empty slots and a video encoder to remove.
    fn new() -> Self {
        Self {
            null: false,
            active: false,
            encoder_type: OBS_ENCODER_VIDEO,
            video: [0; MAX_OUTPUT_VIDEO_ENCODERS],
            audio: [0; MAX_OUTPUT_AUDIO_ENCODERS],
            last: (SlotKind::Video, 0),
            released: Vec::new(),
            calls: Vec::new(),
        }
    }

    fn get(&self, kind: SlotKind, idx: usize) -> u32 {
        match kind {
            SlotKind::Video => self.video[idx],
            SlotKind::Audio => self.audio[idx],
        }
    }

    /// The slot reads and clears after the checks, without the checks.
    fn walk(&self) -> Vec<Call> {
        self.calls
            .iter()
            .filter(|c| !matches!(c, Call::Valid(_) | Call::Active | Call::EncoderType))
            .cloned()
            .collect()
    }
}

impl Output for Model {
    type Encoder = u32;
    fn valid(&mut self, func: &'static CStr) -> bool {
        self.calls.push(Call::Valid(func));
        !self.null
    }
    fn active(&mut self) -> bool {
        self.calls.push(Call::Active);
        self.active
    }
    fn encoder_type(&mut self) -> i32 {
        self.calls.push(Call::EncoderType);
        self.encoder_type
    }
    fn encoder(&self) -> u32 {
        DOOMED
    }
    fn slot(&mut self, kind: SlotKind, idx: usize) -> u32 {
        self.calls.push(Call::Slot(kind, idx));
        self.last = (kind, idx);
        self.get(kind, idx)
    }
    fn clear_slot(&mut self, kind: SlotKind, idx: usize) {
        self.calls.push(Call::Clear(kind, idx));
        match kind {
            SlotKind::Video => self.video[idx] = 0,
            SlotKind::Audio => self.audio[idx] = 0,
        }
    }
    fn release(&mut self, encoder: u32) {
        let (kind, idx) = self.last;
        let now = self.get(kind, idx);
        self.calls.push(Call::Release(encoder, now));
        self.released.push(encoder);
    }
}

/// Every slot read of a kind, in order, with the clear and release after
/// each slot listed in `hits`.
fn expected_walk(kind: SlotKind, hits: &[usize]) -> Vec<Call> {
    let mut calls = Vec::new();
    for idx in 0..kind.count() {
        calls.push(Call::Slot(kind, idx));
        if hits.contains(&idx) {
            calls.push(Call::Clear(kind, idx));
            calls.push(Call::Release(DOOMED, 0));
        }
    }
    calls
}

/// `video_destroy_clears_its_slots`: both slots holding the encoder are
/// cleared and released once each; the other video slot and the audio
/// slots are untouched.
#[test]
fn video_encoder_clears_its_slots() {
    let mut m = Model::new();
    m.video[0] = DOOMED;
    m.video[1] = KEPT;
    m.video[2] = DOOMED;
    m.audio[0] = KEPT;
    remove_encoder_internal(&mut m);
    assert_eq!(m.video[0], 0);
    assert_eq!(m.video[1], KEPT);
    assert_eq!(m.video[2], 0);
    assert_eq!(m.audio[0], KEPT);
    assert_eq!(m.released, [DOOMED, DOOMED]);
    assert_eq!(m.walk(), expected_walk(SlotKind::Video, &[0, 2]));
}

/// `audio_destroy_clears_its_slots`, the last audio slot included; the
/// video slots are not looked at.
#[test]
fn audio_encoder_clears_its_slots() {
    let mut m = Model::new();
    m.encoder_type = OBS_ENCODER_AUDIO;
    m.video[0] = DOOMED;
    m.audio[0] = DOOMED;
    m.audio[1] = KEPT;
    m.audio[MAX_OUTPUT_AUDIO_ENCODERS - 1] = DOOMED;
    remove_encoder_internal(&mut m);
    assert_eq!(m.audio[0], 0);
    assert_eq!(m.audio[1], KEPT);
    assert_eq!(m.audio[MAX_OUTPUT_AUDIO_ENCODERS - 1], 0);
    assert_eq!(m.video[0], DOOMED);
    assert_eq!(m.released, [DOOMED, DOOMED]);
    assert_eq!(
        m.walk(),
        expected_walk(SlotKind::Audio, &[0, MAX_OUTPUT_AUDIO_ENCODERS - 1])
    );
}

/// `destroy_clears_every_output_even_active`: the internal removal does
/// not ask whether the output is active.
#[test]
fn internal_clears_an_active_output() {
    let mut m = Model::new();
    m.active = true;
    m.video[3] = DOOMED;
    remove_encoder_internal(&mut m);
    assert_eq!(m.video[3], 0);
    assert_eq!(m.released, [DOOMED]);
    assert!(!m.calls.contains(&Call::Active));
}

/// `cleared_slot_is_not_revisited`: a slot that no longer holds the encoder
/// is read but neither cleared nor released.
#[test]
fn other_encoder_is_left_alone() {
    let mut m = Model::new();
    m.video[0] = KEPT;
    remove_encoder_internal(&mut m);
    assert_eq!(m.video[0], KEPT);
    assert!(m.released.is_empty());
    assert_eq!(m.walk(), expected_walk(SlotKind::Video, &[]));
}

/// The walk goes on past the first match, to the last slot.
#[test]
fn every_slot_is_cleared() {
    let mut m = Model::new();
    m.video = [DOOMED; MAX_OUTPUT_VIDEO_ENCODERS];
    remove_encoder_internal(&mut m);
    assert_eq!(m.video, [0; MAX_OUTPUT_VIDEO_ENCODERS]);
    assert_eq!(m.released.len(), MAX_OUTPUT_VIDEO_ENCODERS);
    let all: Vec<usize> = (0..MAX_OUTPUT_VIDEO_ENCODERS).collect();
    assert_eq!(m.walk(), expected_walk(SlotKind::Video, &all));
}

/// An encoder of neither type looks in no slot, even one that holds it.
#[test]
fn neither_type_looks_nowhere() {
    for encoder_type in [-1, 2, 99, i32::MIN, i32::MAX] {
        let mut m = Model::new();
        m.encoder_type = encoder_type;
        m.video[0] = DOOMED;
        m.audio[0] = DOOMED;
        remove_encoder_internal(&mut m);
        assert_eq!(m.video[0], DOOMED);
        assert_eq!(m.audio[0], DOOMED);
        assert_eq!(
            m.calls,
            [Call::Valid(REMOVE_ENCODER_INTERNAL), Call::EncoderType]
        );
    }
}

/// A NULL output stops at each entry's own diagnostic.
#[test]
fn null_output_is_refused() {
    let mut m = Model::new();
    m.null = true;
    remove_encoder_internal(&mut m);
    assert_eq!(m.calls, [Call::Valid(REMOVE_ENCODER_INTERNAL)]);

    let mut m = Model::new();
    m.null = true;
    remove_encoder(&mut m);
    assert_eq!(m.calls, [Call::Valid(REMOVE_ENCODER)]);
}

/// The public entry leaves an active output alone.
#[test]
fn public_entry_skips_an_active_output() {
    let mut m = Model::new();
    m.active = true;
    m.video[0] = DOOMED;
    remove_encoder(&mut m);
    assert_eq!(m.video[0], DOOMED);
    assert!(m.released.is_empty());
    assert_eq!(m.calls, [Call::Valid(REMOVE_ENCODER), Call::Active]);
}

/// The public entry on an idle output: its own check, the active load, then
/// the whole internal removal, which checks the output again.
#[test]
fn public_entry_runs_the_internal_removal() {
    let mut m = Model::new();
    m.video[1] = DOOMED;
    remove_encoder(&mut m);
    assert_eq!(m.video[1], 0);
    let mut expected = vec![
        Call::Valid(REMOVE_ENCODER),
        Call::Active,
        Call::Valid(REMOVE_ENCODER_INTERNAL),
        Call::EncoderType,
    ];
    expected.extend(expected_walk(SlotKind::Video, &[1]));
    assert_eq!(m.calls, expected);
}

/// The order of one hit: the slot is read, cleared, then the reference it
/// held released (the slot is already NULL when the release runs).
#[test]
fn clear_comes_before_release() {
    let mut m = Model::new();
    m.encoder_type = OBS_ENCODER_AUDIO;
    m.audio[2] = DOOMED;
    remove_encoder_internal(&mut m);
    let at = m
        .calls
        .iter()
        .position(|c| *c == Call::Slot(SlotKind::Audio, 2))
        .expect("slot 2 read");
    assert_eq!(
        m.calls[at..at + 3],
        [
            Call::Slot(SlotKind::Audio, 2),
            Call::Clear(SlotKind::Audio, 2),
            Call::Release(DOOMED, 0),
        ]
    );
}
