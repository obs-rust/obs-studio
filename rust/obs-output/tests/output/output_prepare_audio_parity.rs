//! Tier 3 (#6729): the verbatim C `prepare_audio()` (on the C raw-audio
//! decisions) against the Rust export `obs_output_prepare_audio()`, over the
//! same real-layout output and packets. The export reads the output through
//! the production adapter; recording stand-ins for the pause mutex keep a
//! decoy `last_video_ts` outside the lock and log `video_start_ts` at each
//! lock and unlock. The result, the new packet (or that it was not
//! written), every plane address, `video_start_ts` afterwards and the lock
//! log must all match. Planted mutants of the original run through the same
//! fixture and must be caught. No intentional differences; the only input
//! kept out is a sample rate of 0, where the C divides by zero
//! (`raw_audio_trim`'s documented difference, not this unit's).
use core::ffi::c_void;
use obs_output::ffi::output_prepare_audio::obs_output_prepare_audio;
use obs_output::output_prepare_audio::{AudioData, MAX_AV_PLANES};
use proptest::prelude::*;

type PrepareFn = unsafe extern "C" fn(*mut c_void, *const AudioData, *mut AudioData) -> bool;

const VIDEO: u32 = 1;
const LOG_MAX: usize = 8;

/// `struct opa_input` of `oracle/output_prepare_audio.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Input {
    video_start_ts: u64,
    last_video_ts: u64,
    timestamp: u64,
    sample_rate: u64,
    audio_size: u64,
    planes: u64,
    flags: u32,
    frames: u32,
}

impl Input {
    fn video(video_start_ts: u64, timestamp: u64) -> Self {
        Self {
            video_start_ts,
            last_video_ts: 0,
            timestamp,
            sample_rate: 48_000,
            audio_size: 4,
            planes: 2,
            flags: VIDEO,
            frames: 1024,
        }
    }
}

/// `struct opa_entry`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Entry {
    op: u32,
    depth: u32,
    video_start_ts: u64,
}

/// `struct opa_run`, compared field by field.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Run {
    kept: u8,
    written: u8,
    pad: [u8; 2],
    frames: u32,
    timestamp: u64,
    data: [u64; MAX_AV_PLANES],
    video_start_ts: u64,
    depth: u32,
    log_count: u32,
    log: [Entry; LOG_MAX],
}

unsafe extern "C" {
    fn oracle_output_prepare_audio_layout(out: *mut usize);
    fn oracle_output_prepare_audio_run(fun: Option<PrepareFn>, input: *const Input, run: *mut Run);
    fn oracle_output_prepare_audio_mutants() -> u32;
    fn oracle_output_prepare_audio_mutant_run(index: u32, input: *const Input, run: *mut Run);
}

fn run(fun: Option<PrepareFn>, input: &Input) -> Run {
    let mut out = Run::default();
    // SAFETY: the oracle builds the output and packets itself; the export
    // runs on this thread over its stand-ins.
    unsafe { oracle_output_prepare_audio_run(fun, input, &raw mut out) };
    out
}

fn original(input: &Input) -> Run {
    run(None, input)
}

fn rust(input: &Input) -> Run {
    run(Some(obs_output_prepare_audio), input)
}

fn mutant(index: u32, input: &Input) -> Run {
    let mut out = Run::default();
    // SAFETY: as for `run`; the index is below the oracle's count.
    unsafe { oracle_output_prepare_audio_mutant_run(index, input, &raw mut out) };
    out
}

#[test]
fn layout_matches_c() {
    let mut out = [0usize; 9];
    // SAFETY: nine slots.
    unsafe { oracle_output_prepare_audio_layout(out.as_mut_ptr()) };
    assert_eq!(
        out,
        [
            size_of::<AudioData>(),
            align_of::<AudioData>(),
            core::mem::offset_of!(AudioData, data),
            core::mem::offset_of!(AudioData, frames),
            core::mem::offset_of!(AudioData, timestamp),
            MAX_AV_PLANES,
            usize::try_from(VIDEO).unwrap(),
            size_of::<Input>(),
            size_of::<Run>(),
        ]
    );
}

fn named_cases() -> Vec<Input> {
    let mut cases = Vec::new();
    // Passthrough, with and without a video start.
    for flags in [0, 2, !VIDEO] {
        for video_start_ts in [0, 5_000] {
            cases.push(Input {
                flags,
                last_video_ts: 77,
                ..Input::video(video_start_ts, 1_000)
            });
        }
    }
    // Unset: filled from the pause data, or still unset and dropped.
    for last_video_ts in [0, 500, 2_000, 1_000 + 10_000_000, u64::MAX] {
        cases.push(Input {
            last_video_ts,
            ..Input::video(0, 1_000)
        });
    }
    // Set: the pause data is not read.
    cases.push(Input {
        last_video_ts: 900,
        ..Input::video(500, 1_000)
    });
    // Wholly before, ending exactly at the video start, straddling, at and
    // after it.
    let duration = 21_333_333u64;
    for (video_start_ts, timestamp) in [
        (1_000 + duration + 1, 1_000),
        (1_000 + duration, 1_000),
        (1_000 + duration - 1, 1_000),
        (1_000 + 10_000_000, 1_000),
        (1_001, 1_000),
        (5_000, 5_000),
        (5_000, 5_001),
        (u64::MAX, 1),
        (1, u64::MAX),
    ] {
        cases.push(Input::video(video_start_ts, timestamp));
    }
    // Every plane count, other rates and sample sizes on a straddling packet.
    for planes in 0..=u64::try_from(MAX_AV_PLANES).unwrap() {
        for (sample_rate, audio_size) in [(48_000, 4), (44_100, 8), (8_000, 1), (1, 2)] {
            cases.push(Input {
                planes,
                sample_rate,
                audio_size,
                ..Input::video(3_000_000, 2_000_000)
            });
        }
    }
    // An empty packet before the video, and one of u32::MAX frames.
    cases.push(Input {
        frames: 0,
        ..Input::video(5_000, 1_000)
    });
    cases.push(Input {
        frames: u32::MAX,
        ..Input::video(1_000_000_000, 1_000)
    });
    cases
}

#[test]
fn named_cases_match_c() {
    for input in named_cases() {
        assert_eq!(rust(&input), original(&input), "{input:?}");
    }
    // The fixture itself: a straddling cut moves the planes below `planes`
    // by 480 frames of 4 bytes, and the fill logs its write under the lock.
    let cut = original(&Input::video(1_000 + 10_000_000, 1_000));
    assert_eq!(cut.kept, 1);
    assert_eq!(cut.frames, 1024 - 480);
    assert_eq!(cut.data[1] - cut.data[0], 0x10_0000);
    assert_eq!(cut.data[2] - cut.data[1], 0x10_0000 - 480 * 4);
    let filled = original(&Input {
        last_video_ts: 500,
        ..Input::video(0, 1_000)
    });
    assert_eq!(filled.log_count, 2);
    assert_eq!(filled.log[1].video_start_ts, 500);
    assert_eq!(filled.depth, 0);
}

#[test]
fn every_mutant_is_caught() {
    // SAFETY: a count.
    let mutants = unsafe { oracle_output_prepare_audio_mutants() };
    assert!(mutants >= 10);
    let witnesses = named_cases();
    for index in 0..mutants {
        let caught = witnesses
            .iter()
            .any(|input| mutant(index, input) != original(input));
        assert!(caught, "mutant {index} survived");
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(512),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn any_output_and_packet_match_c(
        video_flag in any::<bool>(),
        other_flags in any::<u32>(),
        video_start_ts in prop_oneof![Just(0u64), 1u64..100_000_000, any::<u64>()],
        last_video_ts in prop_oneof![Just(0u64), 1u64..100_000_000, any::<u64>()],
        timestamp in prop_oneof![0u64..100_000_000, any::<u64>()],
        frames in prop_oneof![Just(0u32), 1u32..4096, any::<u32>()],
        sample_rate in prop_oneof![Just(48_000u64), Just(44_100u64), 1u64..400_000],
        planes in 0..=u64::try_from(MAX_AV_PLANES).unwrap(),
        audio_size in 1u64..=8,
    ) {
        let input = Input {
            video_start_ts,
            last_video_ts,
            timestamp,
            sample_rate,
            audio_size,
            planes,
            flags: (other_flags & !VIDEO) | u32::from(video_flag),
            frames,
        };
        prop_assert_eq!(rust(&input), original(&input), "{:?}", input);
    }
}
