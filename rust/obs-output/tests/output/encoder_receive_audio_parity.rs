//! Tier 3 (#6696): the verbatim C `receive_audio()` (with its static
//! helpers) against the Rust export, through the production adapter, over
//! the same real-layout encoder (planes, rate, frame size, flags, start
//! times, pts, real input deques with audio already buffered or none,
//! output buffers, a paired encoder behind a weak reference) and packet.
//! The oracle records both profiler scopes, every atomic load and store
//! (which flag), the paired reference taken and released, the pause check
//! (which record, whether it got the call's copy, the copy's frames and
//! time, the rate and sample size; it can drop the packet or cut its front)
//! and what `do_encode()` gets (the encode frame field by field with each
//! plane's bytes, the timestamp pointer, start time and pts then), then the
//! encoder's start time, first raw time, flag, pts, the references still
//! held, each input deque's size, capacity and bytes, and the packet. The
//! deques, `bfree()` and the audio start decisions are the C originals.
//!
//! Intentional difference (#7094): the Rust loads the paired encoder's
//! `start_ts_set` again after reading its `start_ts`. Every script is
//! compared with the oracle's fixed copy (the original with only that
//! load added); the verbatim original on every script but the
//! [`intentional`] ones, where the two C bodies must differ.
use core::ffi::c_void;
use obs_output::ffi::encoder_receive_audio::{AudioData, EncoderFrame, receive_audio};
use proptest::prelude::*;

type ReceiveAudioFn = unsafe extern "C" fn(*mut c_void, usize, *mut AudioData);

/// `struct ra_script` of `oracle/encoder_receive_audio.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    timestamp: u64,
    start_ts: u64,
    first_raw_ts: u64,
    paired_start_ts: u64,
    cur_pts: i64,
    frames: u32,
    samplerate: u32,
    framesize: u32,
    buffered: u32,
    pause_cut: u32,
    fail_at: u32,
    planes: u8,
    first_received: u8,
    paired: u8,
    paired_start_ts_set: u8,
    pause: u8,
    pad: [u8; 3],
}

const LOG_MAX: usize = 96;
const OP_PROFILE_START: i64 = 1;
const OP_PROFILE_END: i64 = 2;
const OP_LOAD: i64 = 3;
const OP_STORE: i64 = 4;
const OP_GET: i64 = 5;
const OP_RELEASE: i64 = 6;
const OP_PAUSE: i64 = 7;
const OP_ENCODE: i64 = 8;
const OP_RESULT: i64 = 9;
const OP_DEQUE: i64 = 10;

unsafe extern "C" {
    fn oracle_encoder_receive_audio_probe(actual: ReceiveAudioFn, script: *const Script) -> u32;
    fn oracle_encoder_receive_audio_fixed_probe(
        actual: ReceiveAudioFn,
        script: *const Script,
    ) -> u32;
    fn oracle_encoder_receive_audio_fixed_differs(script: *const Script) -> u32;
    fn oracle_encoder_receive_audio_mutants() -> u32;
    fn oracle_encoder_receive_audio_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_encoder_receive_audio_script_size() -> usize;
    fn oracle_encoder_receive_audio_layout(which: u32) -> usize;
    fn oracle_encoder_receive_audio_log(
        actual: Option<ReceiveAudioFn>,
        script: *const Script,
        out: *mut [[i64; 5]; LOG_MAX],
    ) -> u32;
}

fn export() -> ReceiveAudioFn {
    receive_audio
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle builds the encoder and packet itself; the export
    // runs through the adapter on this thread.
    unsafe { oracle_encoder_receive_audio_probe(export(), script) }
}

/// The scripts where the second load happens (#7094): the packet is not
/// dropped by the pause, the paired encoder is alive with `start_ts_set`,
/// and the audio has not started.
fn intentional(s: &Script) -> bool {
    s.pause != 1 && s.paired == 2 && s.paired_start_ts_set != 0 && s.start_ts == 0
}

/// One script: the Rust matches the fixed copy; outside [`intentional`]
/// the verbatim original too; the two C bodies differ exactly there.
fn check(script: &Script) -> Result<(), String> {
    // SAFETY: as for `probe`.
    let fixed = unsafe { oracle_encoder_receive_audio_fixed_probe(export(), script) };
    if fixed != 0 {
        return Err(format!("fixed copy: {fixed} {script:?}"));
    }
    // SAFETY: the oracle runs both C bodies itself.
    let differs = unsafe { oracle_encoder_receive_audio_fixed_differs(script) };
    if (differs & 1 != 0) != intentional(script) || differs & 2 != 0 {
        return Err(format!("intentional scripts: {differs} {script:?}"));
    }
    if !intentional(script) && probe(script) != 0 {
        return Err(format!("original: {script:?}"));
    }
    Ok(())
}

fn log(actual: Option<ReceiveAudioFn>, script: &Script) -> Vec<[i64; 5]> {
    let mut out = [[0i64; 5]; LOG_MAX];
    // SAFETY: as for `probe`; `out` holds LOG_MAX entries.
    let count = unsafe { oracle_encoder_receive_audio_log(actual, script, &raw mut out) };
    let count = usize::try_from(count).expect("count");
    assert!(count <= LOG_MAX, "log overflowed");
    out[..count].to_vec()
}

/// 1000 Hz: a frame is a millisecond.
const MS: u64 = 1_000_000;
/// The packet starts at 100 ms.
const PACKET_MS: u64 = 100;

/// Where the paired video starts, against a packet of 8 frames at 100 ms:
/// none, before the buffer, inside the buffer, at the packet, inside the
/// packet, at its end, after it.
const VIDEO_MS: [u64; 7] = [0, 50, 97, 100, 103, 108, 120];

/// Paired (none, gone, alive without start_ts_set, alive), the video's
/// start, first received, started, buffered frames, pause (pass, drop, cut
/// 3), the encode that fails, planes.
fn grid() -> impl Iterator<Item = Script> {
    (0..4u8).flat_map(|paired| {
        VIDEO_MS.into_iter().flat_map(move |video_ms| {
            (0..4u8).flat_map(move |bits| {
                [0u32, 5, 9].into_iter().flat_map(move |buffered| {
                    (0..3u8).flat_map(move |pause| {
                        [0u32, 2].into_iter().flat_map(move |fail_at| {
                            [1u8, 2].into_iter().map(move |planes| Script {
                                timestamp: PACKET_MS * MS,
                                start_ts: if bits & 2 != 0 { 90 * MS } else { 0 },
                                first_raw_ts: (PACKET_MS - u64::from(buffered)) * MS,
                                paired_start_ts: video_ms * MS,
                                cur_pts: 40,
                                frames: 8,
                                samplerate: 1_000,
                                framesize: 4,
                                buffered,
                                pause_cut: 3,
                                fail_at,
                                planes,
                                first_received: bits & 1,
                                paired: paired.min(2),
                                paired_start_ts_set: u8::from(paired != 2),
                                pause,
                                pad: [0; 3],
                            })
                        })
                    })
                })
            })
        })
    })
}

fn grid_len() -> usize {
    4 * VIDEO_MS.len() * 4 * 3 * 3 * 2 * 2
}

#[test]
fn layouts_match() {
    // SAFETY: size and offset queries.
    let (script, audio, frames, timestamp, frame) = unsafe {
        (
            oracle_encoder_receive_audio_script_size(),
            oracle_encoder_receive_audio_layout(0),
            oracle_encoder_receive_audio_layout(1),
            oracle_encoder_receive_audio_layout(2),
            oracle_encoder_receive_audio_layout(3),
        )
    };
    assert_eq!(script, core::mem::size_of::<Script>());
    assert_eq!(audio, core::mem::size_of::<AudioData>());
    assert_eq!(frames, core::mem::offset_of!(AudioData, frames));
    assert_eq!(timestamp, core::mem::offset_of!(AudioData, timestamp));
    assert_eq!(frame, core::mem::size_of::<EncoderFrame>());
}

#[test]
fn export_matches_the_original_on_every_grid_case() {
    let mut cases = 0usize;
    let mut excluded = 0usize;
    for script in grid() {
        if let Err(e) = check(&script) {
            panic!("{e}");
        }
        excluded += usize::from(intentional(&script));
        cases += 1;
    }
    assert!(excluded > 0 && excluded < cases, "{excluded}");
    assert_eq!(cases, grid_len());
}

fn ops(entries: &[[i64; 5]]) -> Vec<i64> {
    entries.iter().map(|e| e[0]).collect()
}

/// A packet after the video's start replays the buffered audio from it, as
/// the probe sees it.
#[test]
fn replay_from_the_buffer_is_what_the_probe_sees() {
    let script = Script {
        timestamp: PACKET_MS * MS,
        first_raw_ts: 95 * MS,
        paired_start_ts: 97 * MS,
        frames: 8,
        samplerate: 1_000,
        framesize: 4,
        buffered: 5,
        planes: 1,
        first_received: 1,
        paired: 2,
        paired_start_ts_set: 1,
        ..Script::default()
    };
    let rust = log(Some(export()), &script);
    // The original, with the second load of the flag after the read
    // (#7094).
    let mut original = log(None, &script);
    original.insert(6, original[5]);
    assert_eq!(rust, original);
    let deques = 8;
    let mut expected = vec![
        OP_PROFILE_START,
        OP_LOAD,
        OP_PAUSE,
        OP_PROFILE_START,
        OP_GET,
        OP_LOAD,
        OP_LOAD,
        OP_RELEASE,
        OP_PROFILE_END,
        // 3 buffered frames from 97 ms and the packet's 8: two sends.
        OP_ENCODE,
        OP_ENCODE,
        OP_PROFILE_END,
        OP_RESULT,
    ];
    expected.extend(std::iter::repeat_n(OP_DEQUE, deques));
    expected.push(OP_RESULT);
    assert_eq!(ops(&rust), expected);
    // The pause check gets the copy, at 1000 Hz with 4-byte samples.
    assert_eq!(rust[2][1], 0b111);
    assert_eq!(rust[2][4], 1_000 * 16 + 4);
    // The paired encoder's start_ts_set, twice; the release of the one
    // held.
    assert_eq!((rust[5][1], rust[6][1]), (12, 12));
    assert_eq!(rust[7][1], 1);
    // The encodes get no timestamp, the start time is the video's, the pts
    // steps by 4.
    assert_eq!(rust[9][1], 0);
    assert_eq!(rust[9][3], i64::try_from(97 * MS).expect("ts"));
    assert_eq!((rust[9][4], rust[10][4]), (0, 4));
    // Three frames left in the deque, the pts at 8, nothing held.
    assert_eq!(rust[12][4], 8);
    assert_eq!(rust[12][3] >> 8, 0);
    assert_eq!(rust[13][2], 3 * 4);
}

#[test]
fn first_packet_resets_before_the_pause_drop() {
    let script = Script {
        timestamp: PACKET_MS * MS,
        frames: 8,
        samplerate: 1_000,
        framesize: 4,
        buffered: 5,
        planes: 2,
        pause: 1,
        ..Script::default()
    };
    let rust = log(Some(export()), &script);
    assert_eq!(rust, log(None, &script));
    assert_eq!(
        ops(&rust)[..6],
        [
            OP_PROFILE_START,
            OP_LOAD,
            OP_STORE,
            OP_PAUSE,
            OP_PROFILE_END,
            OP_RESULT
        ]
    );
    // first_raw_ts stored before the flag, the deque still full; the deques
    // freed after.
    assert_eq!(rust[2][1], 1);
    assert_eq!(rust[2][3], i64::try_from(PACKET_MS * MS).expect("ts"));
    assert_eq!(rust[2][4], 5 * 4);
    assert_eq!(&rust[6][2..4], &[0, 0]);
}

#[test]
fn planted_mutants_are_caught() {
    // SAFETY: a count.
    let mutants = unsafe { oracle_encoder_receive_audio_mutants() };
    assert!(mutants >= 17);
    for index in 0..mutants {
        let caught = grid().any(|script| {
            // SAFETY: the oracle runs the original and the mutant itself.
            unsafe { oracle_encoder_receive_audio_mutant_probe(index, &script) & 1 != 0 }
        });
        assert!(caught, "mutant {index} not caught");
    }
}

proptest! {
    #[test]
    fn export_matches_the_original(
        timestamp in 1u64..1u64 << 50,
        start_ts in prop_oneof![Just(0u64), any::<u64>()],
        first_back_ns in 0u64..1_000_000_000,
        video_shift in -2_000_000_000i64..2_000_000_000,
        cur_pts in any::<i64>(),
        frames in 0u32..2_048,
        samplerate in prop_oneof![Just(48_000u32), Just(44_100), Just(1_000), 1u32..200_000],
        framesize in 128u32..1_100,
        buffered in 0u32..2_048,
        pause_cut in 0u32..64,
        fail_at in 0u32..4,
        planes in 1u8..=3,
        bits in any::<u8>(),
    ) {
        let script = Script {
            timestamp,
            start_ts,
            first_raw_ts: timestamp.saturating_sub(first_back_ns),
            paired_start_ts: if bits & 0x40 != 0 {
                0
            } else {
                timestamp.saturating_add_signed(video_shift)
            },
            cur_pts,
            frames,
            samplerate,
            framesize,
            buffered,
            pause_cut,
            fail_at,
            planes,
            first_received: bits & 1,
            paired: (bits >> 1) % 3,
            paired_start_ts_set: (bits >> 3) & 1,
            pause: (bits >> 4) % 3,
            pad: [0; 3],
        };
        prop_assert_eq!(check(&script), Ok(()));
    }
}
