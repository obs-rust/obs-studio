//! Tier 1 (#6725): `dup_last_error()` on a recording model of the output's
//! fields, where asking for an error makes a copy. The copy returned must
//! be the only one made (nothing copied and thrown away, nothing leaked),
//! and the fields must be asked in the C's order, stopping at the first
//! error: the output's own, every video slot, then every audio slot.
use obs_output::output_dup_last_error::dup_last_error;
use obs_output::output_get_last_error::LastErrorFields;
use obs_output::output_slots::{MAX_OUTPUT_AUDIO_ENCODERS, MAX_OUTPUT_VIDEO_ENCODERS};
use proptest::prelude::*;

const V: usize = MAX_OUTPUT_VIDEO_ENCODERS;
const A: usize = MAX_OUTPUT_AUDIO_ENCODERS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Own,
    Video(usize),
    Audio(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Read {
    Own,
    VideoSlot(usize),
    AudioSlot(usize),
    /// `obs_encoder_dup_last_error()` on the encoder of that slot.
    Dup(Field),
}

/// A copy: which field it was made from, and its serial number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Made {
    of: Field,
    serial: u32,
}

#[derive(Debug, Default)]
struct Model {
    own: bool,
    video_slots: [bool; V],
    audio_slots: [bool; A],
    video_errors: [bool; V],
    audio_errors: [bool; A],
    reads: Vec<Read>,
    copies: Vec<Made>,
}

impl Model {
    fn copy(&mut self, of: Field) -> Made {
        let c = Made {
            of,
            serial: u32::try_from(self.copies.len()).unwrap_or(u32::MAX),
        };
        self.copies.push(c);
        c
    }
}

impl LastErrorFields for Model {
    type Encoder = Field;
    type Error = Made;
    fn own(&mut self) -> Option<Made> {
        self.reads.push(Read::Own);
        self.own.then(|| self.copy(Field::Own))
    }
    fn video(&mut self, idx: usize) -> Option<Field> {
        self.reads.push(Read::VideoSlot(idx));
        self.video_slots[idx].then_some(Field::Video(idx))
    }
    fn audio(&mut self, idx: usize) -> Option<Field> {
        self.reads.push(Read::AudioSlot(idx));
        self.audio_slots[idx].then_some(Field::Audio(idx))
    }
    fn encoder_error(&mut self, encoder: Field) -> Option<Made> {
        self.reads.push(Read::Dup(encoder));
        let present = match encoder {
            Field::Video(idx) => self.video_errors[idx],
            Field::Audio(idx) => self.audio_errors[idx],
            Field::Own => unreachable!("the own error is not an encoder"),
        };
        present.then(|| self.copy(encoder))
    }
}

/// The C's walk over the model: the reads it makes and the field it copies.
fn expected(m: &Model) -> (Vec<Read>, Option<Field>) {
    let mut reads = vec![Read::Own];
    if m.own {
        return (reads, Some(Field::Own));
    }
    for idx in 0..V {
        reads.push(Read::VideoSlot(idx));
        if m.video_slots[idx] {
            reads.push(Read::Dup(Field::Video(idx)));
            if m.video_errors[idx] {
                return (reads, Some(Field::Video(idx)));
            }
        }
    }
    for idx in 0..A {
        reads.push(Read::AudioSlot(idx));
        if m.audio_slots[idx] {
            reads.push(Read::Dup(Field::Audio(idx)));
            if m.audio_errors[idx] {
                return (reads, Some(Field::Audio(idx)));
            }
        }
    }
    (reads, None)
}

fn check(m: &mut Model) {
    m.reads.clear();
    m.copies.clear();
    let (reads, field) = expected(m);
    let got = dup_last_error(m);
    assert_eq!(got.map(|c| c.of), field, "the error chosen");
    assert_eq!(m.reads, reads, "the fields asked, in order");
    // The one copy made is the one returned: nothing to free or leak.
    assert_eq!(m.copies, got.into_iter().collect::<Vec<_>>());
}

#[test]
fn nothing_set_gives_null() {
    let mut m = Model::default();
    check(&mut m);
    // Every slot holds an encoder, none has an error.
    m.video_slots = [true; V];
    m.audio_slots = [true; A];
    check(&mut m);
    assert_eq!(m.copies, []);
}

#[test]
fn own_error_wins_over_every_encoder() {
    let mut m = Model {
        own: true,
        video_slots: [true; V],
        audio_slots: [true; A],
        video_errors: [true; V],
        audio_errors: [true; A],
        ..Model::default()
    };
    check(&mut m);
    assert_eq!(m.reads, [Read::Own]);
}

#[test]
fn first_video_slot_with_an_error_wins() {
    for hit in 0..V {
        let mut m = Model {
            video_slots: [true; V],
            audio_slots: [true; A],
            audio_errors: [true; A],
            ..Model::default()
        };
        for err in m.video_errors.iter_mut().take(V).skip(hit) {
            *err = true;
        }
        check(&mut m);
        assert_eq!(m.copies.first().map(|c| c.of), Some(Field::Video(hit)));
    }
}

#[test]
fn audio_slots_are_asked_after_every_video_slot() {
    for hit in 0..A {
        let mut m = Model {
            video_slots: [true; V],
            audio_slots: [true; A],
            ..Model::default()
        };
        for err in m.audio_errors.iter_mut().take(A).skip(hit) {
            *err = true;
        }
        check(&mut m);
        assert_eq!(m.copies.first().map(|c| c.of), Some(Field::Audio(hit)));
        let first_audio = m.reads.iter().position(|r| matches!(r, Read::AudioSlot(_)));
        assert_eq!(first_audio, Some(1 + 2 * V));
    }
}

#[test]
fn empty_slots_and_encoders_without_an_error_are_skipped() {
    // An error on a detached encoder is never reached: the slot is empty.
    let mut m = Model {
        video_errors: [true; V],
        ..Model::default()
    };
    m.audio_slots[A - 1] = true;
    m.audio_errors[A - 1] = true;
    check(&mut m);
    assert_eq!(m.copies.first().map(|c| c.of), Some(Field::Audio(A - 1)));
    // Attached encoders with no error, then one with an error.
    let mut m = Model {
        video_slots: [true; V],
        ..Model::default()
    };
    m.video_errors[V - 1] = true;
    check(&mut m);
    assert_eq!(m.copies.first().map(|c| c.of), Some(Field::Video(V - 1)));
}

fn model() -> impl Strategy<Value = Model> {
    (
        any::<bool>(),
        any::<[bool; V]>(),
        any::<[bool; A]>(),
        any::<[bool; V]>(),
        any::<[bool; A]>(),
    )
        .prop_map(
            |(own, video_slots, audio_slots, video_errors, audio_errors)| Model {
                own,
                video_slots,
                audio_slots,
                video_errors,
                audio_errors,
                ..Model::default()
            },
        )
}

proptest! {
    #[test]
    fn any_layout_matches_the_c_walk(mut m in model()) {
        check(&mut m);
    }
}
