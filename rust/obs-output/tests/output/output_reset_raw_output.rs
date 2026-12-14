//! Tier 1 (#6774): `reset_raw_output()` on a recording model of its steps.
//! The buffers are cleared first, always; an output without audio only has
//! its start timestamps zeroed and its pause state reset; one with audio
//! takes the mix's rate, format and speakers, each replaced by a set
//! conversion field when a conversion is set, and writes the rate, the
//! planes, a zero frame count and the frame size of that result, in the C's
//! order, before the timestamps and the pause reset. A proptest runs any
//! mix, conversion and answer over a model of the C.
use obs_output::encoder_size::AudioFill;
use obs_output::output_reset_raw_output::{ResetRawOutputFields, reset_raw_output};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Clear,
    HasAudio,
    MixInfo,
    ConversionSet,
    Conversion,
    Planes(AudioFill),
    FrameSize(AudioFill),
    SampleRate(u32),
    SetPlanes(usize),
    ClearFrames,
    SetAudioSize(usize),
    ClearStartTs,
    PauseReset,
}

#[derive(Clone, Debug, Default)]
struct Model {
    audio: bool,
    mix: AudioFill,
    set: bool,
    conv: AudioFill,
    ops: Vec<Op>,
}

/// A stand-in for `get_audio_planes()` that tells each input apart.
fn planes_of(info: AudioFill) -> usize {
    usize::try_from(info.format.unsigned_abs()).unwrap() * 100
        + usize::try_from(info.speakers.unsigned_abs()).unwrap()
}

/// A stand-in for `get_audio_size(.., 1)` that tells each input apart.
fn size_of(info: AudioFill) -> usize {
    usize::try_from(info.format.unsigned_abs()).unwrap() * 1000
        + usize::try_from(info.speakers.unsigned_abs()).unwrap()
        + 7
}

impl ResetRawOutputFields for Model {
    fn clear_raw_audio_buffers(&mut self) {
        self.ops.push(Op::Clear);
    }
    fn has_audio(&mut self) -> bool {
        self.ops.push(Op::HasAudio);
        self.audio
    }
    fn mix_info(&mut self) -> AudioFill {
        self.ops.push(Op::MixInfo);
        self.mix
    }
    fn conversion_set(&mut self) -> bool {
        self.ops.push(Op::ConversionSet);
        self.set
    }
    fn conversion(&mut self) -> AudioFill {
        self.ops.push(Op::Conversion);
        self.conv
    }
    fn audio_planes(&mut self, info: AudioFill) -> usize {
        self.ops.push(Op::Planes(info));
        planes_of(info)
    }
    fn audio_frame_size(&mut self, info: AudioFill) -> usize {
        self.ops.push(Op::FrameSize(info));
        size_of(info)
    }
    fn set_sample_rate(&mut self, samples_per_sec: u32) {
        self.ops.push(Op::SampleRate(samples_per_sec));
    }
    fn set_planes(&mut self, planes: usize) {
        self.ops.push(Op::SetPlanes(planes));
    }
    fn clear_total_audio_frames(&mut self) {
        self.ops.push(Op::ClearFrames);
    }
    fn set_audio_size(&mut self, audio_size: usize) {
        self.ops.push(Op::SetAudioSize(audio_size));
    }
    fn clear_start_timestamps(&mut self) {
        self.ops.push(Op::ClearStartTs);
    }
    fn pause_reset(&mut self) {
        self.ops.push(Op::PauseReset);
    }
}

fn fill(format: i32, samples_per_sec: u32, speakers: i32) -> AudioFill {
    AudioFill {
        format,
        samples_per_sec,
        speakers,
    }
}

fn run(audio: bool, mix: AudioFill, set: bool, conv: AudioFill) -> Vec<Op> {
    let mut m = Model {
        audio,
        mix,
        set,
        conv,
        ops: Vec::new(),
    };
    reset_raw_output(&mut m);
    m.ops
}

/// The C, step by step, on the same model.
fn expected(audio: bool, mix: AudioFill, set: bool, conv: AudioFill) -> Vec<Op> {
    let mut ops = vec![Op::Clear, Op::HasAudio];
    if audio {
        ops.push(Op::MixInfo);
        ops.push(Op::ConversionSet);
        let mut info = mix;
        if set {
            ops.push(Op::Conversion);
            info = fill(
                if conv.format == 0 {
                    mix.format
                } else {
                    conv.format
                },
                if conv.samples_per_sec == 0 {
                    mix.samples_per_sec
                } else {
                    conv.samples_per_sec
                },
                if conv.speakers == 0 {
                    mix.speakers
                } else {
                    conv.speakers
                },
            );
        }
        ops.push(Op::SampleRate(info.samples_per_sec));
        ops.push(Op::Planes(info));
        ops.push(Op::SetPlanes(planes_of(info)));
        ops.push(Op::ClearFrames);
        ops.push(Op::FrameSize(info));
        ops.push(Op::SetAudioSize(size_of(info)));
    }
    ops.push(Op::ClearStartTs);
    ops.push(Op::PauseReset);
    ops
}

const MIX: AudioFill = AudioFill {
    format: 4,
    samples_per_sec: 48_000,
    speakers: 2,
};

#[test]
fn no_audio_only_clears_and_resets() {
    let ops = run(false, MIX, true, fill(1, 44_100, 1));
    assert_eq!(
        ops,
        vec![Op::Clear, Op::HasAudio, Op::ClearStartTs, Op::PauseReset]
    );
}

#[test]
fn audio_without_conversion_takes_the_mix() {
    let ops = run(true, MIX, false, fill(1, 44_100, 1));
    assert_eq!(ops, expected(true, MIX, false, fill(1, 44_100, 1)));
    assert!(!ops.contains(&Op::Conversion), "conversion read when unset");
    assert!(ops.contains(&Op::SampleRate(48_000)));
    assert!(ops.contains(&Op::Planes(MIX)));
}

#[test]
fn a_full_conversion_replaces_every_field() {
    let conv = fill(1, 44_100, 1);
    let ops = run(true, MIX, true, conv);
    assert!(ops.contains(&Op::SampleRate(44_100)));
    assert!(ops.contains(&Op::Planes(conv)));
    assert!(ops.contains(&Op::FrameSize(conv)));
    assert_eq!(ops, expected(true, MIX, true, conv));
}

#[test]
fn an_unset_conversion_field_keeps_the_mix_one() {
    for conv in [
        fill(0, 44_100, 1),
        fill(1, 0, 1),
        fill(1, 44_100, 0),
        fill(0, 0, 0),
    ] {
        let ops = run(true, MIX, true, conv);
        assert_eq!(ops, expected(true, MIX, true, conv), "{conv:?}");
    }
    let ops = run(true, MIX, true, fill(0, 0, 0));
    assert!(ops.contains(&Op::Planes(MIX)));
    assert!(ops.contains(&Op::SampleRate(48_000)));
}

#[test]
fn the_buffers_clear_first_and_the_pause_resets_last() {
    for audio in [false, true] {
        for set in [false, true] {
            let ops = run(audio, MIX, set, fill(1, 44_100, 1));
            assert_eq!(ops.first(), Some(&Op::Clear));
            assert_eq!(ops.last(), Some(&Op::PauseReset));
            assert_eq!(ops.iter().filter(|op| **op == Op::Clear).count(), 1);
        }
    }
}

#[test]
fn the_writes_follow_the_c_order() {
    let ops = run(true, MIX, false, MIX);
    let pos = |op: &Op| ops.iter().position(|o| o == op).unwrap();
    assert!(pos(&Op::SampleRate(48_000)) < pos(&Op::SetPlanes(planes_of(MIX))));
    assert!(pos(&Op::SetPlanes(planes_of(MIX))) < pos(&Op::ClearFrames));
    assert!(pos(&Op::ClearFrames) < pos(&Op::SetAudioSize(size_of(MIX))));
    assert!(pos(&Op::SetAudioSize(size_of(MIX))) < pos(&Op::ClearStartTs));
}

fn any_fill() -> impl Strategy<Value = AudioFill> {
    (
        prop_oneof![Just(0i32), 1i32..=8, any::<i32>()],
        prop_oneof![Just(0u32), Just(48_000u32), any::<u32>()],
        prop_oneof![Just(0i32), 1i32..=8, any::<i32>()],
    )
        .prop_map(|(format, rate, speakers)| fill(format, rate, speakers))
}

proptest! {
    #[test]
    fn matches_a_model_of_the_c(
        audio in any::<bool>(),
        set in any::<bool>(),
        mix in any_fill(),
        conv in any_fill(),
    ) {
        prop_assert_eq!(run(audio, mix, set, conv), expected(audio, mix, set, conv));
    }
}
