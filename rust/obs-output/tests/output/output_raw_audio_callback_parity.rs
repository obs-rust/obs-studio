//! Tier 3 (#6757): the verbatim C `default_raw_audio_callback()` against
//! the Rust export `obs_output_raw_audio_callback()`, over the same
//! real-layout output (real per-mix plane deques, block scratch and pause
//! mutex) and packet. The export runs the production adapter; recording
//! stand-ins for `data_active()`, `prepare_audio()`, the pause check, the
//! profiler and the plugin's `raw_audio` and `raw_audio2` log each step,
//! whether it got the output's own records, and for each delivery the mix,
//! frames, timestamp, frame count, whether every plane points at the
//! scratch with the pause mutex free inside the profiler bracket, and a
//! hash of the delivered bytes. The log, the audio start, the frame count
//! and the bytes left in the mix's planes must match. Planted mutants of
//! the original run through the same fixture and must be caught. No
//! intentional differences.
use core::ffi::c_void;
use obs_output::ffi::output_raw_audio_callback::obs_output_raw_audio_callback;
use obs_output::output_raw_audio_callback::{AudioData, MAX_AV_PLANES};
use proptest::prelude::*;

type CallbackFn = unsafe extern "C" fn(*mut c_void, usize, *mut AudioData);

const LOG_MAX: usize = 40;
const BLOCK: u32 = 1024;

/// `struct oac_input` of `oracle/output_raw_audio_callback.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Input {
    packet_ts: u64,
    prep_shift: u64,
    audio_start_ts: u64,
    total_audio_frames: u64,
    ts_offset: u64,
    sample_rate: u64,
    start: u64,
    mix_idx: u32,
    planes: u32,
    audio_size: u32,
    frames: u32,
    prebuffered: u32,
    pause_cut: u32,
    active: u8,
    prepare_ok: u8,
    paused: u8,
    raw2: u8,
    pad: [u8; 4],
}

/// `struct oac_entry`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Entry {
    op: u32,
    ok: u32,
    arg: u64,
    ts: u64,
    total: u64,
    hash: u64,
    mix: u64,
    frames: u32,
    pad: u32,
}

/// `struct oac_run`, compared field by field.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Run {
    audio_start_ts: u64,
    total_audio_frames: u64,
    left: [u64; MAX_AV_PLANES],
    left_hash: u64,
    log_count: u32,
    pad: u32,
    log: [Entry; LOG_MAX],
}

impl Default for Run {
    fn default() -> Self {
        Self {
            audio_start_ts: 0,
            total_audio_frames: 0,
            left: [0; MAX_AV_PLANES],
            left_hash: 0,
            log_count: 0,
            pad: 0,
            log: [Entry::default(); LOG_MAX],
        }
    }
}

impl Run {
    fn entries(&self) -> &[Entry] {
        let n = usize::try_from(self.log_count).unwrap().min(LOG_MAX);
        &self.log[..n]
    }
}

unsafe extern "C" {
    fn oracle_output_raw_audio_callback_layout(out: *mut usize);
    fn oracle_output_raw_audio_callback_run(
        fun: Option<CallbackFn>,
        input: *const Input,
        run: *mut Run,
    );
    fn oracle_output_raw_audio_callback_mutants() -> u32;
    fn oracle_output_raw_audio_callback_mutant_run(index: u32, input: *const Input, run: *mut Run);
}

fn run(fun: Option<CallbackFn>, input: &Input) -> Run {
    let mut out = Run::default();
    // SAFETY: the oracle builds the output and packet itself; the callback
    // runs on this thread over its stand-ins.
    unsafe { oracle_output_raw_audio_callback_run(fun, input, &raw mut out) };
    out
}

fn original(input: &Input) -> Run {
    run(None, input)
}

fn rust(input: &Input) -> Run {
    run(Some(obs_output_raw_audio_callback), input)
}

fn mutant(index: u32, input: &Input) -> Run {
    let mut out = Run::default();
    // SAFETY: as for `run`; the index is below the oracle's count.
    unsafe { oracle_output_raw_audio_callback_mutant_run(index, input, &raw mut out) };
    out
}

fn base() -> Input {
    Input {
        packet_ts: 1_000_000,
        prep_shift: 250,
        audio_start_ts: 0,
        total_audio_frames: 0,
        ts_offset: 0,
        sample_rate: 48_000,
        start: 9,
        mix_idx: 0,
        planes: 2,
        audio_size: 4,
        frames: 1024,
        prebuffered: 0,
        pause_cut: 0,
        active: 1,
        prepare_ok: 1,
        paused: 0,
        raw2: 0,
        pad: [0; 4],
    }
}

/// Answers, sizes, starts, offsets and buffer fills around the block edges.
fn grid() -> Vec<Input> {
    let mut out = Vec::new();
    // Place the active, prepared, unpaused delivery path first so mutant checks
    // find delivery-path counterexamples immediately while keeping the exact
    // same 1,152-case grid (#8228).
    for (active, prepare_ok, paused) in [(1, 1, 0), (0, 1, 0), (1, 0, 0), (1, 1, 1)] {
        for raw2 in [0, 1] {
            for (planes, audio_size) in [(1, 4), (2, 4), (8, 2), (6, 1)] {
                for frames in [0, 480, 1024, 2048] {
                    for prebuffered_blocks in [0u32, 1, 3] {
                        for (audio_start_ts, ts_offset, pause_cut) in
                            [(0, 0, 0), (777, 33, 10), (u64::MAX - 5, u64::MAX, 1)]
                        {
                            out.push(Input {
                                active,
                                prepare_ok,
                                paused,
                                raw2,
                                planes,
                                audio_size,
                                frames,
                                prebuffered: (prebuffered_blocks * BLOCK * audio_size)
                                    .saturating_sub(audio_size)
                                    .min(2048 * audio_size),
                                audio_start_ts,
                                ts_offset,
                                pause_cut,
                                mix_idx: (planes + frames) % 6,
                                total_audio_frames: u64::from(frames) * 3,
                                ..base()
                            });
                        }
                    }
                }
            }
        }
    }
    out
}

#[test]
fn layout_matches_c() {
    let mut out = [0usize; 3];
    // SAFETY: three slots.
    unsafe { oracle_output_raw_audio_callback_layout(out.as_mut_ptr()) };
    assert_eq!(out[0], size_of::<Input>());
    assert_eq!(out[1], size_of::<Run>());
    assert_eq!(out[2], size_of::<AudioData>());
}

#[test]
fn rust_matches_the_original_over_the_grid() {
    let cases = grid();
    let mut delivered = 0;
    for case in &cases {
        let c = original(case);
        assert!(usize::try_from(c.log_count).unwrap() <= LOG_MAX, "{case:?}");
        assert!(c.entries().iter().all(|e| e.ok == 1), "{case:?}: {c:?}");
        delivered += c
            .entries()
            .iter()
            .filter(|e| e.op == 5 || e.op == 6)
            .count();
        assert_eq!(rust(case), c, "{case:?}");
    }
    assert!(
        delivered > 100,
        "the grid delivers too few blocks: {delivered}"
    );
}

#[test]
fn the_original_steps_are_what_tier_1_expects() {
    // Half a block buffered plus one block: one block out,
    // with the audio start from the prepared packet.
    let case = Input {
        prebuffered: BLOCK * 4 / 2,
        raw2: 1,
        mix_idx: 3,
        ts_offset: 5,
        ..base()
    };
    let c = original(&case);
    let ops: Vec<u32> = c.entries().iter().map(|e| e.op).collect();
    assert_eq!(ops, [1, 2, 3, 4, 6, 7]);
    assert_eq!(c.audio_start_ts, 1_000_250);
    let d = c.log[4];
    assert_eq!(
        (d.mix, d.frames, d.ts, d.total),
        (3, BLOCK, 1_000_255, 1024)
    );
    assert_eq!(c.log[5].arg, 9);
    assert_eq!(c.total_audio_frames, 1024);
    assert_eq!(c.left[0], u64::from(BLOCK * 4 / 2));
    // Inactive: nothing after the check.
    let c = original(&Input {
        active: 0,
        ..base()
    });
    assert_eq!(c.log_count, 1);
}

#[test]
fn every_planted_mutant_is_caught() {
    // SAFETY: no arguments.
    let count = unsafe { oracle_output_raw_audio_callback_mutants() };
    assert_eq!(count, 12);
    let cases = grid();
    let mut originals: Vec<Option<Run>> = vec![None; cases.len()];
    for index in 0..count {
        assert!(
            cases.iter().enumerate().any(|(i, case)| {
                let expected = *originals[i].get_or_insert_with(|| original(case));
                mutant(index, case) != expected
            }),
            "mutant {index} not caught"
        );
    }
}

proptest! {
    #[test]
    fn rust_matches_the_original_on_any_input(
        packet_ts in any::<u64>(),
        prep_shift in any::<u64>(),
        audio_start_ts in any::<u64>(),
        total_audio_frames in 0u64..(1 << 40),
        ts_offset in any::<u64>(),
        sample_rate in prop::sample::select(vec![8_000u64, 44_100, 48_000, 96_000]),
        start in any::<u64>(),
        mix_idx in 0u32..6,
        planes in 1u32..=8,
        audio_size in prop::sample::select(vec![1u32, 2, 4]),
        frames in 0u32..=2048,
        prebuffered_frames in 0u32..=2048,
        pause_cut in 0u32..64,
        active in any::<bool>(),
        prepare_ok in any::<bool>(),
        paused in any::<bool>(),
        raw2 in any::<bool>(),
    ) {
        let case = Input {
            packet_ts,
            prep_shift,
            audio_start_ts,
            total_audio_frames,
            ts_offset,
            sample_rate,
            start,
            mix_idx,
            planes,
            audio_size,
            frames,
            prebuffered: prebuffered_frames * audio_size,
            pause_cut,
            active: u8::from(active),
            prepare_ok: u8::from(prepare_ok),
            paused: u8::from(paused),
            raw2: u8::from(raw2),
            pad: [0; 4],
        };
        prop_assert_eq!(rust(&case), original(&case));
    }
}
