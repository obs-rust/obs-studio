//! Tier 3 (#6774): the verbatim C `reset_raw_output()` against the Rust
//! export `obs_output_reset_raw_output()`, over the same real-layout output.
//! The export runs the production adapter; the original runs the C
//! reference's fill rule; both run the real `get_audio_planes()` and
//! `get_audio_size()`. Recording stand-ins for `clear_raw_audio_buffers()`,
//! `audio_output_get_info()` and `pause_reset()` log each step, whether it
//! got the output's own record and the output's `sample_rate`, `planes`,
//! `audio_size`, `total_audio_frames` and start timestamps when it ran. The
//! log and the fields afterwards must match. Planted mutants of the
//! original run through the same fixture and must be caught. No
//! intentional differences.
use core::ffi::c_void;
use obs_output::ffi::output_reset_raw_output::obs_output_reset_raw_output;
use proptest::prelude::*;

type ResetFn = unsafe extern "C" fn(*mut c_void);

const LOG_MAX: usize = 8;

const CLEAR: u32 = 1;
const MIX_INFO: u32 = 2;
const PAUSE_RESET: u32 = 3;

/// `struct orr_input` of `oracle/output_reset_raw_output.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Input {
    sample_rate: u64,
    planes: u64,
    audio_size: u64,
    total_audio_frames: u64,
    audio_start_ts: u64,
    video_start_ts: u64,
    mix_rate: u32,
    mix_format: i32,
    mix_speakers: i32,
    conv_rate: u32,
    conv_format: i32,
    conv_speakers: i32,
    has_audio: u8,
    conversion_set: u8,
    pad: [u8; 6],
}

/// `struct orr_fields`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Fields {
    sample_rate: u64,
    planes: u64,
    audio_size: u64,
    total_audio_frames: u64,
    audio_start_ts: u64,
    video_start_ts: u64,
}

/// `struct orr_entry`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Entry {
    op: u32,
    ok: u32,
    at: Fields,
}

/// `struct orr_run`, compared field by field.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Run {
    out: Fields,
    log_count: u32,
    pad: u32,
    log: [Entry; LOG_MAX],
}

unsafe extern "C" {
    fn oracle_output_reset_raw_output_layout(out: *mut usize);
    fn oracle_output_reset_raw_output_run(fun: Option<ResetFn>, input: *const Input, run: *mut Run);
    fn oracle_output_reset_raw_output_mutants() -> u32;
    fn oracle_output_reset_raw_output_mutant_run(index: u32, input: *const Input, run: *mut Run);
}

fn run(fun: Option<ResetFn>, input: &Input) -> Run {
    let mut out = Run::default();
    // SAFETY: the oracle builds the output itself; the function runs on
    // this thread over its stand-ins.
    unsafe { oracle_output_reset_raw_output_run(fun, input, &raw mut out) };
    out
}

fn original(input: &Input) -> Run {
    run(None, input)
}

fn rust(input: &Input) -> Run {
    run(Some(obs_output_reset_raw_output), input)
}

fn mutant(index: u32, input: &Input) -> Run {
    let mut out = Run::default();
    // SAFETY: as for `run`; the index is below the oracle's count.
    unsafe { oracle_output_reset_raw_output_mutant_run(index, input, &raw mut out) };
    out
}

/// Decoys in every field the function writes, so a missed write shows.
fn decoyed(input: Input) -> Input {
    Input {
        sample_rate: 11_025,
        planes: 77,
        audio_size: 99,
        total_audio_frames: 1234,
        audio_start_ts: 5_000,
        video_start_ts: 6_000,
        ..input
    }
}

/// (rate, format, speakers): unknown and set rates, every format
/// (`AUDIO_FORMAT_UNKNOWN` to `AUDIO_FORMAT_FLOAT_PLANAR`) and speaker
/// layout the helpers know, plus values they do not.
const FORMATS: [i32; 6] = [0, 1, 4, 5, 8, 42];
const SPEAKERS: [i32; 6] = [0, 1, 2, 3, 8, 42];
const RATES: [u32; 3] = [0, 44_100, u32::MAX];

/// Every combination of the answers over edge mixes and conversions.
fn grid() -> Vec<Input> {
    let mut out = Vec::new();
    for has_audio in [false, true] {
        for conversion_set in [false, true] {
            for mix_format in [1, 8] {
                for mix_speakers in [2, 8] {
                    for conv_rate in RATES {
                        for conv_format in FORMATS {
                            for conv_speakers in SPEAKERS {
                                out.push(decoyed(Input {
                                    mix_rate: 48_000,
                                    mix_format,
                                    mix_speakers,
                                    conv_rate,
                                    conv_format,
                                    conv_speakers,
                                    has_audio: u8::from(has_audio),
                                    conversion_set: u8::from(conversion_set),
                                    ..Input::default()
                                }));
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

#[test]
fn layout_matches_the_oracle() {
    let mut sizes = [0usize; 3];
    // SAFETY: the oracle writes three sizes.
    unsafe { oracle_output_reset_raw_output_layout(sizes.as_mut_ptr()) };
    assert_eq!(sizes[0], size_of::<Input>());
    assert_eq!(sizes[1], size_of::<Run>());
    assert_eq!(sizes[2], size_of::<i32>(), "enum audio_format is an int");
}

#[test]
fn the_steps_of_the_original_are_what_the_fixture_expects() {
    let no_audio = original(&decoyed(Input::default()));
    assert_eq!(no_audio.log_count, 2);
    assert_eq!(no_audio.log[0].op, CLEAR);
    assert_eq!(no_audio.log[1].op, PAUSE_RESET);
    assert!(no_audio.log[..2].iter().all(|e| e.ok == 1));
    assert_eq!(no_audio.out.sample_rate, 11_025, "no audio keeps the rate");
    assert_eq!(no_audio.out.video_start_ts, 0);

    let audio = original(&decoyed(Input {
        mix_rate: 48_000,
        mix_format: 8,
        mix_speakers: 2,
        has_audio: 1,
        ..Input::default()
    }));
    assert_eq!(audio.log_count, 3);
    assert_eq!(audio.log[1].op, MIX_INFO);
    assert_eq!(audio.out.sample_rate, 48_000);
    assert_eq!(audio.out.planes, 2, "float planar stereo");
    assert_eq!(audio.out.audio_size, 4, "one float");
    assert_eq!(audio.out.total_audio_frames, 0);
}

#[test]
fn the_export_matches_the_original_on_the_grid() {
    let cases = grid();
    assert_eq!(cases.len(), 2 * 2 * 2 * 2 * 3 * 6 * 6);
    for input in &cases {
        assert_eq!(rust(input), original(input), "{input:?}");
    }
}

#[test]
fn every_planted_mutant_is_caught() {
    let cases = grid();
    // SAFETY: a plain count.
    let count = unsafe { oracle_output_reset_raw_output_mutants() };
    assert_eq!(count, 11);
    for index in 0..count {
        let caught = cases
            .iter()
            .any(|input| mutant(index, input) != original(input));
        assert!(caught, "mutant {index} survived the grid");
    }
}

proptest! {
    #[test]
    fn the_export_matches_the_original_on_any_input(
        fields in any::<[u64; 6]>(),
        mix_rate in any::<u32>(),
        mix_format in 0i32..=9,
        mix_speakers in 0i32..=9,
        conv_rate in prop_oneof![Just(0u32), any::<u32>()],
        conv_format in prop_oneof![Just(0i32), 0i32..=9],
        conv_speakers in prop_oneof![Just(0i32), 0i32..=9],
        has_audio in any::<bool>(),
        conversion_set in any::<bool>(),
    ) {
        let input = Input {
            sample_rate: fields[0],
            planes: fields[1],
            audio_size: fields[2],
            total_audio_frames: fields[3],
            audio_start_ts: fields[4],
            video_start_ts: fields[5],
            mix_rate,
            mix_format,
            mix_speakers,
            conv_rate,
            conv_format,
            conv_speakers,
            has_audio: u8::from(has_audio),
            conversion_set: u8::from(conversion_set),
            pad: [0; 6],
        };
        prop_assert_eq!(rust(&input), original(&input));
    }
}
