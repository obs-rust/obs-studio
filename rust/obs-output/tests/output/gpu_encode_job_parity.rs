//! Tier 3 (#7706): the C of one GPU encode job (`obs_gpu_encode_run_job()` and
//! `obs_gpu_encode_send_off()`) against the Rust exports, through the production
//! adapter, over the same real-layout encoder, frame, packet and job state. The oracle
//! records every call with its arguments and the encoder's pts and packet times then,
//! and afterwards the job state and the fields. No intentional differences.
use core::ffi::c_void;
use obs_core::gpu_encode_dispatch::JobState;
use obs_output::ffi::gpu_encode_job::{obs_gpu_encode_run_job, obs_gpu_encode_send_off};
use obs_output::ffi::output_delay::encoder_packet;
use proptest::prelude::*;

type RunJobFn = unsafe extern "C" fn(
    *mut c_void,
    *const c_void,
    *mut encoder_packet,
    *mut JobState,
    *mut c_void,
    usize,
);
type SendOffFn = unsafe extern "C" fn(*mut c_void, *mut encoder_packet, *const JobState);

/// `struct gj_script` of `oracle/gpu_encode_job.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    timestamp: u64,
    lock_key: u64,
    expected_next_key: u64,
    next_key: u64,
    cur_pts: i64,
    timebase_num: u32,
    divisor: u32,
    job_index: u32,
    writes_key: u8,
    success: u8,
    received: u8,
    texture2: u8,
    synced: u8,
    has_successor: u8,
    shares: u8,
    shares_non_interleaved: u8,
    send_off_only: u8,
    pad: [u8; 3],
}

const LOG_MAX: usize = 32;

unsafe extern "C" {
    fn oracle_gpu_encode_job_script_size() -> usize;
    fn oracle_gpu_encode_job_probe(run: RunJobFn, off: SendOffFn, script: *const Script) -> u32;
    fn oracle_gpu_encode_job_ops(
        run: RunJobFn,
        off: SendOffFn,
        script: *const Script,
        out: *mut [u32; LOG_MAX],
    ) -> u32;
    fn oracle_gpu_encode_job_mutants() -> u32;
    fn oracle_gpu_encode_job_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle builds the job itself; the exports run on this thread.
    unsafe { oracle_gpu_encode_job_probe(obs_gpu_encode_run_job, obs_gpu_encode_send_off, script) }
}

/// Every combination of the flags, the key the plugin hands on (none, the expected one,
/// the one it locked, another) and a frame with and without a timestamp.
fn grid() -> impl Iterator<Item = Script> {
    (0..512u16).flat_map(|bits| {
        [None, Some(8), Some(7), Some(20)]
            .into_iter()
            .flat_map(move |key| {
                [0, 9_000].map(|timestamp| {
                    let bit = |index: u16| u8::from(bits >> index & 1 != 0);
                    Script {
                        timestamp,
                        lock_key: 7,
                        expected_next_key: 8,
                        next_key: key.unwrap_or(0),
                        writes_key: u8::from(key.is_some()),
                        cur_pts: 40,
                        timebase_num: 1001,
                        divisor: 2,
                        job_index: 3,
                        success: bit(0),
                        received: bit(1),
                        texture2: bit(2),
                        synced: bit(3),
                        has_successor: bit(4),
                        shares: bit(5),
                        shares_non_interleaved: bit(6),
                        send_off_only: bit(7) & bit(8),
                        pad: [0; 3],
                    }
                })
            })
    })
}

#[test]
fn script_layout_matches() {
    // SAFETY: a size.
    assert_eq!(
        unsafe { oracle_gpu_encode_job_script_size() },
        size_of::<Script>()
    );
}

#[test]
fn every_job_matches_the_original() {
    for script in grid() {
        assert_eq!(probe(&script), 0, "{script:?}");
    }
}

/// The comparison alone would also hold if both sides logged nothing.
#[test]
fn a_job_that_advances_the_key_logs_every_step() {
    let script = Script {
        timestamp: 9_000,
        lock_key: 7,
        expected_next_key: 8,
        next_key: 7,
        writes_key: 1,
        synced: 1,
        has_successor: 1,
        timebase_num: 1,
        divisor: 1,
        ..Script::default()
    };
    let mut ops = [0; LOG_MAX];
    // SAFETY: as for `probe`; `ops` holds LOG_MAX entries.
    let count = unsafe {
        oracle_gpu_encode_job_ops(
            obs_gpu_encode_run_job,
            obs_gpu_encode_send_off,
            &raw const script,
            &raw mut ops,
        )
    };
    // The clock, both profilers around the encode and its two key entries, the wait, the
    // graphics lock around the keyed mutex, done, the packet, then the results.
    let expected = [
        1, 2, 4, 6, 8, 8, 5, 3, 12, 9, 10, 11, 9, 13, 14, 15, 15, 16, 17, 17, 17,
    ];
    assert_eq!(ops[..usize::try_from(count).expect("count")], expected);
}

#[test]
fn planted_mutants_are_caught() {
    // SAFETY: a count.
    let mutants = unsafe { oracle_gpu_encode_job_mutants() };
    assert_eq!(mutants, 18);
    for index in 0..mutants {
        let caught = grid().any(|script| {
            // SAFETY: the oracle runs the original and the mutant itself.
            unsafe { oracle_gpu_encode_job_mutant_probe(index, &script) & 1 != 0 }
        });
        assert!(caught, "mutant {index} not caught");
    }
}

proptest! {
    #[test]
    fn exports_match_the_originals(
        (timestamp, lock_key, expected_next_key) in any::<(u64, u64, u64)>(),
        next_key in prop_oneof![Just(None), any::<u64>().prop_map(Some)],
        cur_pts in any::<i64>(),
        (timebase_num, divisor, job_index) in any::<(u32, u32, u32)>(),
        bits in any::<u16>(),
    ) {
        let bit = |index: u16| u8::from(bits >> index & 1 != 0);
        let script = Script {
            timestamp,
            lock_key,
            // Also the last job's key, and an encoder that keeps the locked one.
            expected_next_key: if bit(8) != 0 { 0 } else { expected_next_key },
            next_key: if bit(9) != 0 { lock_key } else { next_key.unwrap_or(0) },
            writes_key: u8::from(next_key.is_some()),
            cur_pts,
            timebase_num,
            divisor,
            job_index,
            success: bit(0),
            received: bit(1),
            texture2: bit(2),
            synced: bit(3),
            has_successor: bit(4),
            shares: bit(5),
            shares_non_interleaved: bit(6),
            send_off_only: bit(7) & bit(10),
            pad: [0; 3],
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
