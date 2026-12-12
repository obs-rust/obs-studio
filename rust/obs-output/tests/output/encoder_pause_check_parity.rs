//! Tier 3: the Rust `pause_reset`, `video_pause_check` and
//! `audio_pause_check` against the original C of
//! libobs/obs-encoder-pause-check.c.h (rust/obs-c-oracle/oracle/
//! encoder_pause_check.c), each on a real `struct pause_data` and
//! `struct audio_data` through the production adapter: the same result, the
//! same record and buffer at the unlock, the same buffer after the call
//! (each plane's move included), one lock and one unlock on the record's
//! mutex, and nothing read before the lock or touched after the unlock (the
//! oracle scrambles the record outside the lock).
//!
//! The original asks the decisions under their real names, the Rust exports
//! of `encoder_pause`, as hybrid libobs did before this port, so no input is
//! excluded: the decisions' own intentional differences are compared in
//! encoder_pause_parity.rs. A zero sample rate with a pause on traps on both
//! sides and is not run.
use core::ffi::c_void;
use obs_output::encoder_pause_check::MAX_AV_PLANES;
use obs_output::ffi::encoder_pause_check::{audio_pause_check, pause_reset, video_pause_check};
use proptest::prelude::*;

type ResetFn = unsafe extern "C" fn(*mut c_void);
type VideoFn = unsafe extern "C" fn(*mut c_void, u64) -> bool;
type AudioFn = unsafe extern "C" fn(*mut c_void, *mut c_void, usize, usize) -> bool;

/// `struct epc_probe` of the oracle: every field 64 bits.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Probe {
    last_video_ts: u64,
    ts_start: u64,
    ts_end: u64,
    ts_offset: u64,
    frames: u64,
    timestamp: u64,
    planes: u64,
    moved: [u64; MAX_AV_PLANES],
    final_frames: u64,
    final_timestamp: u64,
    final_planes: u64,
    final_moved: [u64; MAX_AV_PLANES],
    locks: u64,
    unlocks: u64,
    misuse: u64,
    result: u64,
}

unsafe extern "C" {
    fn oracle_encoder_pause_check_probe(
        op: u32,
        probe: *mut Probe,
        ts: u64,
        sample_rate: u64,
        sample_bytes: u64,
        reset: ResetFn,
        video: VideoFn,
        audio: AudioFn,
    );
    fn oracle_encoder_pause_check_max_planes() -> usize;
    fn oracle_pause_reset(pause: *mut c_void);
    fn oracle_video_pause_check(pause: *mut c_void, timestamp: u64) -> bool;
    fn oracle_audio_pause_check(
        pause: *mut c_void,
        data: *mut c_void,
        sample_rate: usize,
        sample_bytes: usize,
    ) -> bool;
}

#[derive(Clone, Copy, Debug)]
enum Op {
    Reset,
    Video(u64),
    Audio { rate: u64, bytes: u64 },
}

#[derive(Clone, Copy, Debug)]
struct Case {
    op: Op,
    times: [u64; 4],
    frames: u32,
    timestamp: u64,
    planes: u8,
}

fn run(case: Case, rust: bool) -> Probe {
    let mut probe = Probe {
        last_video_ts: case.times[0],
        ts_start: case.times[1],
        ts_end: case.times[2],
        ts_offset: case.times[3],
        frames: u64::from(case.frames),
        timestamp: case.timestamp,
        planes: u64::from(case.planes),
        ..Probe::default()
    };
    let (op, ts, rate, bytes) = match case.op {
        Op::Reset => (0, 0, 0, 0),
        Op::Video(ts) => (1, ts, 0, 0),
        Op::Audio { rate, bytes } => (2, 0, rate, bytes),
    };
    let (reset, video, audio): (ResetFn, VideoFn, AudioFn) = if rust {
        (pause_reset, video_pause_check, audio_pause_check)
    } else {
        (
            oracle_pause_reset,
            oracle_video_pause_check,
            oracle_audio_pause_check,
        )
    };
    // SAFETY: the oracle builds the record and buffer on its own stack and
    // passes them to one of the functions; the rate is not 0 where a pause
    // is on (the caller's cases keep to that).
    unsafe {
        oracle_encoder_pause_check_probe(op, &mut probe, ts, rate, bytes, reset, video, audio);
    }
    probe
}

/// Runs `case` on both sides and checks they agree; returns the probe.
fn compare(case: Case) -> Probe {
    let rust = run(case, true);
    let c = run(case, false);
    assert_eq!(rust, c, "{case:?}");
    assert_eq!((c.locks, c.unlocks, c.misuse), (1, 1, 0), "{case:?}");
    rust
}

const SEC: u64 = 1_000_000_000;
const DURATION: u64 = 21_333_333;
const CUT_NS: u64 = 10_000_000;

fn audio(times: [u64; 4], planes: u8, frames: u32, rate: u64) -> Case {
    Case {
        op: Op::Audio { rate, bytes: 4 },
        times,
        frames,
        timestamp: SEC,
        planes,
    }
}

fn video(times: [u64; 4], ts: u64) -> Case {
    Case {
        op: Op::Video(ts),
        times,
        frames: 0,
        timestamp: 0,
        planes: 0,
    }
}

#[test]
fn plane_count_matches_c() {
    // SAFETY: returns a constant.
    assert_eq!(
        unsafe { oracle_encoder_pause_check_max_planes() },
        MAX_AV_PLANES
    );
}

#[test]
fn reset_matches_c() {
    let probe = compare(Case {
        op: Op::Reset,
        times: [4, 5, 6, 7],
        frames: 0,
        timestamp: 0,
        planes: 0,
    });
    assert_eq!(
        [
            probe.last_video_ts,
            probe.ts_start,
            probe.ts_end,
            probe.ts_offset
        ],
        [0; 4]
    );
}

#[test]
fn characterized_video_matches_c() {
    let cases = [
        ([0, 0, 0, 0], 42),
        ([0, 0, 0, 0], 0),
        ([7, SEC, 0, 0], SEC - 1),
        ([0, SEC, 0, 9], SEC),
        ([0, SEC, 0, 9], SEC + 1),
        ([0, SEC, 0, 9], 3 * SEC),
        ([0, SEC, 2 * SEC, 0], 2 * SEC - 1),
        ([0, SEC, 2 * SEC, 5], 2 * SEC),
        ([0, SEC, 2 * SEC, 0], 2 * SEC + 1),
        ([0, SEC, SEC, 0], SEC),
        ([0, 1, 0, 0], 0),
        ([0, u64::MAX, 0, 0], u64::MAX),
    ];
    for (times, ts) in cases {
        compare(video(times, ts));
    }
    assert_eq!(compare(video([0, SEC, 0, 0], SEC)).result, 1);
    assert_eq!(compare(video([0, SEC, 2 * SEC, 0], 2 * SEC)).result, 0);
}

#[test]
fn characterized_audio_matches_c() {
    let cases = [
        // No pause, the offset taken off; and a zero rate never divided by.
        audio([0, 0, 0, 100], 0b11, 1024, 48_000),
        audio([0, 0, 0, 0], 0b1, 1024, 0),
        // After the buffer.
        audio([0, SEC + DURATION + 1, 0, 0], 0b1, 1024, 48_000),
        // Cut at the start, on the first frame and on the end.
        audio([0, SEC + CUT_NS, 0, 7], 0b11, 1024, 48_000),
        audio([0, SEC, 0, 0], 0b1, 1024, 48_000),
        audio([0, SEC + DURATION, 0, 0], 0b1, 1024, 48_000),
        // Inside the pause, the end unset or after the buffer.
        audio([0, SEC / 2, 0, 3], 0b11, 1024, 48_000),
        audio([0, SEC / 2, 2 * SEC, 0], 0b1, 1024, 48_000),
        // Cut at the end: three planes, every plane, a NULL third plane,
        // none.
        audio([0, SEC / 2, SEC + CUT_NS, 11], 0b111, 1024, 48_000),
        audio([0, SEC / 2, SEC + CUT_NS, 0], 0xff, 1024, 48_000),
        audio([0, SEC / 2, SEC + CUT_NS, 0], 0xfb, 1024, 48_000),
        audio([0, SEC / 2, SEC + CUT_NS, 0], 0, 1024, 48_000),
        // The end on either end of the buffer; one frame cut to nothing.
        audio([0, SEC / 2, SEC + DURATION, 0], 0b1, 1024, 48_000),
        audio([0, SEC / 2, SEC, 0], 0b1, 1024, 48_000),
        audio([0, SEC / 2, SEC + 20_000, 0], 0b1, 1, 50_000),
        // After an ended pause (the Rust decision resumes).
        audio([0, SEC / 2, SEC - 1, 13], 0b11, 1024, 48_000),
        audio([0, SEC / 2, SEC - 1, 0], 0b1, 0, 48_000),
        // The offset wraps.
        audio([0, SEC / 2, SEC + CUT_NS, SEC + 5], 0b1, 1024, 48_000),
        // 44.1 kHz truncation.
        audio([0, SEC + 1_000_000, 0, 0], 0b1, 1024, 44_100),
        audio([0, SEC + 23_219_955, 0, 0], 0b1, 1024, 44_100),
        audio([0, SEC + 23_219_954, 0, 0], 0b1, 1024, 44_100),
        // A buffer whose end wraps past 2^64.
        Case {
            timestamp: u64::MAX - 10,
            ..audio([0, u64::MAX - 5, 0, 0], 0b1, 1024, 48_000)
        },
    ];
    for case in cases {
        compare(case);
    }
    let cut = compare(audio([0, SEC / 2, SEC + CUT_NS, 11], 0b111, 1024, 48_000));
    assert_eq!(cut.final_moved[..3], [480 * 4; 3]);
    assert_eq!(cut.final_timestamp, SEC / 2 - 11);
}

/// A time around a buffer from `timestamp` lasting `duration` ns: 0, at
/// or next to either end, inside, well before or after, or anything.
fn around(timestamp: u64, duration: u64) -> impl Strategy<Value = u64> {
    let end = timestamp.wrapping_add(duration);
    prop_oneof![
        Just(0),
        Just(timestamp),
        Just(timestamp.wrapping_sub(1)),
        Just(timestamp.wrapping_add(1)),
        Just(end),
        Just(end.wrapping_sub(1)),
        Just(end.wrapping_add(1)),
        (0..=duration).prop_map(move |d| timestamp.wrapping_add(d)),
        (1..=SEC).prop_map(move |d| timestamp.wrapping_sub(d)),
        (1..=SEC).prop_map(move |d| end.wrapping_add(d)),
        any::<u64>(),
    ]
}

fn audio_case() -> impl Strategy<Value = Case> {
    (
        prop_oneof![
            Just(48_000u64),
            Just(44_100),
            Just(50_000),
            Just(8_000),
            Just(1),
            1u64..=384_000
        ],
        prop_oneof![Just(1024u32), Just(0), Just(1), 0u32..=8192, any::<u32>()],
        prop_oneof![Just(SEC), 0u64..=u64::MAX / 2, any::<u64>()],
        prop_oneof![Just(4u64), Just(1), Just(8), 0u64..=64, any::<u64>()],
        any::<u8>(),
        any::<u64>(),
        any::<u64>(),
    )
        .prop_flat_map(|(rate, frames, timestamp, bytes, planes, offset, last)| {
            let duration = u64::from(frames) * SEC / rate;
            (
                around(timestamp, duration),
                around(timestamp, duration),
                Just((rate, frames, timestamp, bytes, planes, offset, last)),
            )
        })
        .prop_map(
            |(ts_start, ts_end, (rate, frames, timestamp, bytes, planes, offset, last))| Case {
                op: Op::Audio { rate, bytes },
                times: [last, ts_start, ts_end, offset],
                frames,
                timestamp,
                planes,
            },
        )
}

fn video_case() -> impl Strategy<Value = Case> {
    (
        prop_oneof![Just(SEC), any::<u64>()],
        any::<u64>(),
        any::<u64>(),
    )
        .prop_flat_map(|(ts, offset, last)| {
            (
                around(ts, SEC / 30),
                around(ts, SEC / 30),
                Just((ts, offset, last)),
            )
        })
        .prop_map(|(ts_start, ts_end, (ts, offset, last))| Case {
            op: Op::Video(ts),
            times: [last, ts_start, ts_end, offset],
            frames: 0,
            timestamp: 0,
            planes: 0,
        })
}

fn reset_case() -> impl Strategy<Value = Case> {
    any::<[u64; 4]>().prop_map(|times| Case {
        op: Op::Reset,
        times,
        frames: 0,
        timestamp: 0,
        planes: 0,
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(1024)))]
    #[test]
    fn random_pause_windows_match_c(
        case in prop_oneof![4 => audio_case(), 2 => video_case(), 1 => reset_case()],
    ) {
        compare(case);
    }
}
