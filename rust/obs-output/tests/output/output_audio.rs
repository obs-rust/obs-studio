//! Tier 1 for `obs_output::output_audio` (#5655): the cases of
//! `test/cmocka/test_output_audio.c` on a model output, plus the order of
//! every read.
use obs_output::output_audio::{Output, audio};

/// The audio slots (`MAX_OUTPUT_AUDIO_ENCODERS`).
const SLOTS: usize = 6;

/// An audio: its index, never 0.
type Audio = u8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Valid,
    Encoded,
    Own,
    First,
    EncoderAudio(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Model {
    null: bool,
    encoded: bool,
    own: Option<Audio>,
    /// Each slot: empty, or an encoder with its media.
    slots: [Option<Option<Audio>>; SLOTS],
    calls: Vec<Call>,
}

impl Model {
    fn raw(own: Option<Audio>) -> Self {
        Self {
            null: false,
            encoded: false,
            own,
            slots: [None; SLOTS],
            calls: Vec::new(),
        }
    }

    fn encoded(own: Option<Audio>, slots: [Option<Option<Audio>>; SLOTS]) -> Self {
        Self {
            encoded: true,
            slots,
            ..Self::raw(own)
        }
    }

    /// The model without its call log.
    fn state(&self) -> Self {
        Self {
            calls: Vec::new(),
            ..self.clone()
        }
    }
}

impl Output for Model {
    type Audio = Audio;

    fn valid(&mut self) -> bool {
        self.calls.push(Call::Valid);
        !self.null
    }
    fn encoded(&mut self) -> bool {
        self.calls.push(Call::Encoded);
        self.encoded
    }
    fn own_audio(&mut self) -> Option<Audio> {
        self.calls.push(Call::Own);
        self.own
    }
    fn first_encoder(&mut self) -> Option<usize> {
        self.calls.push(Call::First);
        self.slots.iter().position(Option::is_some)
    }
    fn encoder_audio(&mut self, index: usize) -> Option<Audio> {
        self.calls.push(Call::EncoderAudio(index));
        self.slots.get(index).copied().flatten().flatten()
    }
}

fn check(model: &mut Model, expected: Option<Audio>) {
    let before = model.state();
    assert_eq!(audio(model), expected, "{before:?}");
    assert_eq!(model.state(), before, "the getter changed the output");
}

/// `null_output`: the diagnostic and NULL, nothing else read.
#[test]
fn null_output_only_logs() {
    let mut output = Model::encoded(Some(1), [Some(Some(2)); SLOTS]);
    output.null = true;
    assert_eq!(audio(&mut output), None);
    assert_eq!(output.calls, [Call::Valid]);
}

/// `raw_uses_own_audio`: a raw output gives its own audio (or NULL) and
/// never looks at its slots.
#[test]
fn raw_uses_own_audio() {
    for own in [Some(1), None] {
        let mut output = Model::raw(own);
        output.slots[0] = Some(Some(2));
        check(&mut output, own);
        assert_eq!(output.calls, [Call::Valid, Call::Encoded, Call::Own]);
    }
}

/// `encoded_uses_first_occupied_slot`: every occupancy mask; the first
/// occupied slot's audio, else NULL; the output's own audio is never read.
#[test]
fn encoded_uses_first_occupied_slot() {
    for mask in 0u32..(1 << SLOTS) {
        let mut slots = [None; SLOTS];
        for (i, slot) in slots.iter_mut().enumerate() {
            if mask & (1 << i) != 0 {
                *slot = Some(Some(u8::try_from(i % 2 + 1).unwrap()));
            }
        }
        let first = slots.iter().position(Option::is_some);
        let expected = first.and_then(|i| slots[i]).flatten();
        let mut output = Model::encoded(Some(9), slots);
        check(&mut output, expected);
        let mut calls = vec![Call::Valid, Call::Encoded, Call::First];
        if let Some(i) = first {
            calls.push(Call::EncoderAudio(i));
        }
        assert_eq!(output.calls, calls, "mask {mask:#x}");
    }
}

/// `first_encoder_without_media_does_not_fall_through`: a first encoder
/// with no media gives NULL, not a later encoder's audio or the output's.
#[test]
fn first_encoder_without_media_does_not_fall_through() {
    for i in 0..SLOTS - 1 {
        let mut slots = [None; SLOTS];
        slots[SLOTS - 1] = Some(Some(2));
        slots[i] = Some(None);
        let mut output = Model::encoded(Some(1), slots);
        check(&mut output, None);
        assert_eq!(
            output.calls,
            [
                Call::Valid,
                Call::Encoded,
                Call::First,
                Call::EncoderAudio(i)
            ]
        );
        output.slots[i] = None;
        output.calls.clear();
        check(&mut output, Some(2));
        assert_eq!(output.calls.last(), Some(&Call::EncoderAudio(SLOTS - 1)));
    }
}
