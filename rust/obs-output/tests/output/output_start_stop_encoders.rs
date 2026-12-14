//! Tier 1 (#6821): `start_audio_encoders()`, `start_video_encoders()`,
//! `stop_audio_encoders()` and `stop_video_encoders()` on a recording model
//! of their steps. Each slot of the function's own array is tested once in
//! index order, the other array never; each filled slot gets one start (or
//! stop) with the caller's callback unchanged, and no empty slot does. A
//! proptest runs any slot pattern over a model of the C.
use obs_output::output_start_stop_encoders::{
    MAX_OUTPUT_AUDIO_ENCODERS, MAX_OUTPUT_VIDEO_ENCODERS, StartStopEncodersFields, Track,
    start_audio_encoders, start_video_encoders, stop_audio_encoders, stop_video_encoders,
};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Has(Track, usize),
    Start(Track, usize, u32),
    Stop(Track, usize, u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fn {
    StartAudio,
    StartVideo,
    StopAudio,
    StopVideo,
}

const FNS: [Fn; 4] = [Fn::StartAudio, Fn::StartVideo, Fn::StopAudio, Fn::StopVideo];

impl Fn {
    fn track(self) -> Track {
        match self {
            Self::StartAudio | Self::StopAudio => Track::Audio,
            Self::StartVideo | Self::StopVideo => Track::Video,
        }
    }
    fn start(self) -> bool {
        matches!(self, Self::StartAudio | Self::StartVideo)
    }
}

/// Bit `i` of each mask: slot `i` holds an encoder.
#[derive(Clone, Debug, Default)]
struct Model {
    audio: u32,
    video: u32,
    ops: Vec<Op>,
}

impl StartStopEncodersFields for Model {
    type Callback = u32;
    fn has_encoder(&mut self, track: Track, idx: usize) -> bool {
        assert!(idx < track.slots(), "{track:?} slot {idx} out of range");
        self.ops.push(Op::Has(track, idx));
        let mask = match track {
            Track::Audio => self.audio,
            Track::Video => self.video,
        };
        mask >> idx & 1 != 0
    }
    fn start(&mut self, track: Track, idx: usize, cb: u32) {
        self.ops.push(Op::Start(track, idx, cb));
    }
    fn stop(&mut self, track: Track, idx: usize, cb: u32) {
        self.ops.push(Op::Stop(track, idx, cb));
    }
}

fn run(f: Fn, audio: u32, video: u32, cb: u32) -> Vec<Op> {
    let mut m = Model {
        audio,
        video,
        ops: Vec::new(),
    };
    match f {
        Fn::StartAudio => start_audio_encoders(&mut m, cb),
        Fn::StartVideo => start_video_encoders(&mut m, cb),
        Fn::StopAudio => stop_audio_encoders(&mut m, cb),
        Fn::StopVideo => stop_video_encoders(&mut m, cb),
    }
    m.ops
}

/// The C, step by step.
fn expected(f: Fn, audio: u32, video: u32, cb: u32) -> Vec<Op> {
    let track = f.track();
    let mask = if track == Track::Audio { audio } else { video };
    let mut ops = Vec::new();
    for idx in 0..track.slots() {
        ops.push(Op::Has(track, idx));
        if mask >> idx & 1 != 0 {
            ops.push(if f.start() {
                Op::Start(track, idx, cb)
            } else {
                Op::Stop(track, idx, cb)
            });
        }
    }
    ops
}

/// Only the starts and stops of a run, as `(slot, callback)`.
fn calls(ops: &[Op]) -> Vec<(usize, u32)> {
    ops.iter()
        .filter_map(|op| match *op {
            Op::Start(_, idx, cb) | Op::Stop(_, idx, cb) => Some((idx, cb)),
            Op::Has(..) => None,
        })
        .collect()
}

#[test]
fn the_slot_counts_are_the_c_ones() {
    assert_eq!(MAX_OUTPUT_AUDIO_ENCODERS, 6);
    assert_eq!(MAX_OUTPUT_VIDEO_ENCODERS, 10);
    assert_eq!(Track::Audio.slots(), 6);
    assert_eq!(Track::Video.slots(), 10);
}

#[test]
fn no_encoders_tests_every_slot_and_calls_nothing() {
    for f in FNS {
        let ops = run(f, 0, 0, 7);
        assert_eq!(ops, expected(f, 0, 0, 7), "{f:?}");
        assert!(calls(&ops).is_empty(), "{f:?}");
        assert_eq!(ops.len(), f.track().slots(), "{f:?}");
    }
}

#[test]
fn slot_zero_only() {
    for f in FNS {
        assert_eq!(calls(&run(f, 1, 1, 3)), [(0, 3)], "{f:?}");
    }
}

#[test]
fn slots_zero_and_two_in_order() {
    for f in FNS {
        let ops = run(f, 0b101, 0b101, 9);
        assert_eq!(calls(&ops), [(0, 9), (2, 9)], "{f:?}");
        assert_eq!(ops, expected(f, 0b101, 0b101, 9), "{f:?}");
    }
}

#[test]
fn every_slot_filled() {
    for f in FNS {
        let n = f.track().slots();
        let want: Vec<(usize, u32)> = (0..n).map(|i| (i, 5)).collect();
        assert_eq!(calls(&run(f, u32::MAX, u32::MAX, 5)), want, "{f:?}");
    }
}

#[test]
fn the_other_array_is_never_read() {
    for f in FNS {
        let ops = run(f, 0b11, 0b1100, 1);
        let track = f.track();
        assert!(
            ops.iter().all(|op| matches!(*op,
                Op::Has(t, _) | Op::Start(t, _, _) | Op::Stop(t, _, _) if t == track)),
            "{f:?}: {ops:?}"
        );
    }
}

#[test]
fn starts_never_stop_and_stops_never_start() {
    for f in FNS {
        let ops = run(f, u32::MAX, u32::MAX, 2);
        if f.start() {
            assert!(!ops.iter().any(|op| matches!(op, Op::Stop(..))), "{f:?}");
        } else {
            assert!(!ops.iter().any(|op| matches!(op, Op::Start(..))), "{f:?}");
        }
    }
}

#[test]
fn stop_matches_its_start() {
    for (start, stop) in [
        (Fn::StartAudio, Fn::StopAudio),
        (Fn::StartVideo, Fn::StopVideo),
    ] {
        for mask in [0, 1, 0b10_1010, 0b11_1111_1111] {
            assert_eq!(
                calls(&run(start, mask, mask, 4)),
                calls(&run(stop, mask, mask, 4)),
                "{start:?} {mask:#b}"
            );
        }
    }
}

proptest! {
    #[test]
    fn matches_a_model_of_the_c(
        f in 0usize..4,
        audio in any::<u32>(),
        video in any::<u32>(),
        cb in any::<u32>(),
    ) {
        let f = FNS[f];
        prop_assert_eq!(run(f, audio, video, cb), expected(f, audio, video, cb));
    }
}
