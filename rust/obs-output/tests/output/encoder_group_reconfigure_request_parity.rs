//! Tier 3 (#6704): the verbatim C `handle_encoder_group_reconfigure_request()`,
//! on the C decision, against the Rust export, through the production
//! adapter, over the same real-layout encoder and group (or none). The
//! oracle records the group lock and unlock, both group reconfigure copies
//! (what `group_reconfig_set()` gets) and, at the unlock and after the
//! call, the group's reconfigure fields, the encoder's request fields and
//! `reconfigure_requested`. Every field read or written under the mutex
//! holds a decoy outside it, so a read before the lock or a write after the
//! unlock shows. No intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::encoder_group_reconfigure_request::handle_encoder_group_reconfigure_request;
use proptest::prelude::*;

type HandleFn = unsafe extern "C" fn(*mut c_void);

/// `struct gr_script` of `oracle/encoder_group_reconfigure_request.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    request: u64,
    next_pts: i64,
    last: u64,
    last_handled: u64,
    cur_pts: i64,
    encoders: u64,
    updated: u32,
    reconfigured: u32,
    started: u32,
    lcm: u32,
    timebase_num: u32,
    divisor: u32,
    again: u8,
    has_group: u8,
    requested: u8,
    pad: [u8; 5],
}

const LOG_MAX: usize = 16;
const OP_LOCK: i64 = 1;
const OP_UNLOCK: i64 = 2;
const OP_GET: i64 = 3;
const OP_SET: i64 = 4;
const OP_RESULT: i64 = 5;

unsafe extern "C" {
    fn oracle_encoder_group_reconfigure_request_probe(
        actual: HandleFn,
        script: *const Script,
    ) -> u32;
    fn oracle_encoder_group_reconfigure_request_mutants() -> u32;
    fn oracle_encoder_group_reconfigure_request_mutant_probe(
        index: u32,
        script: *const Script,
    ) -> u32;
    fn oracle_encoder_group_reconfigure_request_script_size() -> usize;
    fn oracle_encoder_group_reconfigure_request_log(
        actual: Option<HandleFn>,
        script: *const Script,
        out: *mut [[i64; 7]; LOG_MAX],
    ) -> u32;
}

fn export() -> HandleFn {
    handle_encoder_group_reconfigure_request
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle builds the encoder and group itself; the export
    // runs through the adapter on this thread, on stand-in locks.
    unsafe { oracle_encoder_group_reconfigure_request_probe(export(), script) }
}

fn log(actual: Option<HandleFn>, script: &Script) -> Vec<[i64; 7]> {
    let mut out = [[0i64; 7]; LOG_MAX];
    // SAFETY: as for `probe`; `out` holds LOG_MAX entries.
    let count =
        unsafe { oracle_encoder_group_reconfigure_request_log(actual, script, &raw mut out) };
    let count = usize::try_from(count).expect("count");
    assert!(count <= LOG_MAX, "log overflowed");
    out[..count].to_vec()
}

/// (request, last, last_handled, updated, reconfigured, again, next_pts):
/// no request yet; a new request; the shared frame pending; not every
/// encoder took it; the last apply with a held request; all applied; a new
/// request for this encoder with a shared frame set.
const STATES: [(u64, u64, u64, u32, u32, bool, i64); 7] = [
    (0, 0, 0, 0, 0, false, 0),
    (1, 0, 0, 0, 0, false, 0),
    (4, 4, 3, 2, 0, false, 10),
    (4, 4, 3, 1, 0, false, 10),
    (4, 4, 3, 2, 1, true, 10),
    (4, 4, 4, 2, 2, false, 10),
    (4, 3, 3, 1, 0, false, 10),
];

/// Each state at pts 8, 10 and 12, with 2 or 3 encoders (2 started), two
/// timebases, divisors and LCMs, with or without a group, and
/// `reconfigure_requested` already set or not.
fn grid() -> impl Iterator<Item = Script> {
    STATES.into_iter().flat_map(
        |(request, last, last_handled, updated, reconfigured, again, next_pts)| {
            [8i64, 10, 12].into_iter().flat_map(move |cur_pts| {
                (0..16u8).map(move |bits| {
                    let wide = bits & 2 != 0;
                    Script {
                        request,
                        next_pts,
                        last,
                        last_handled,
                        cur_pts,
                        encoders: if bits & 1 != 0 { 3 } else { 2 },
                        updated,
                        reconfigured,
                        started: 2,
                        lcm: if wide { 6 } else { 1 },
                        timebase_num: if wide { 1001 } else { 1 },
                        divisor: if wide { 2 } else { 1 },
                        again: u8::from(again),
                        has_group: (bits >> 2) & 1,
                        requested: (bits >> 3) & 1,
                        pad: [0; 5],
                    }
                })
            })
        },
    )
}

#[test]
fn script_layout_matches_c() {
    // SAFETY: a size query.
    let size = unsafe { oracle_encoder_group_reconfigure_request_script_size() };
    assert_eq!(size, size_of::<Script>());
}

#[test]
fn export_matches_the_original_on_every_grid_case() {
    let mut cases = 0usize;
    for script in grid() {
        assert_eq!(probe(&script), 0, "{script:?}");
        cases += 1;
    }
    assert_eq!(cases, 7 * 3 * 16);
}

/// The apply on the shared frame, as the probe sees it.
#[test]
fn apply_is_what_the_probe_sees() {
    let script = Script {
        request: 4,
        next_pts: 10,
        last: 4,
        last_handled: 3,
        cur_pts: 10,
        encoders: 2,
        updated: 2,
        started: 2,
        lcm: 1,
        timebase_num: 1,
        divisor: 1,
        has_group: 1,
        ..Script::default()
    };
    let rust = log(Some(export()), &script);
    assert_eq!(rust, log(None, &script));
    let ops: Vec<i64> = rust.iter().map(|e| e[0]).collect();
    assert_eq!(
        ops,
        [OP_LOCK, OP_GET, OP_SET, OP_UNLOCK, OP_UNLOCK, OP_RESULT]
    );
    // The group's mutex, taken once; the copies under it.
    assert_eq!(&rust[0][1..3], &[1, 0]);
    assert_eq!(&rust[1][1..3], &[1, 1]);
    // group_reconfig_set() gets one more encoder reconfigured.
    assert_eq!(&rust[2][1..7], &[1, 1, 4, 10, (2 << 32) | 1, 0]);
    // At the unlock: reconfigure_requested set, the request handled.
    assert_eq!(rust[3][4], 0b10);
    assert_eq!(&rust[3][5..7], &[4, 4]);
    // The decoys are back after the unlock.
    assert_ne!(rust[5][1], 4);
}

#[test]
fn encoder_without_group_locks_nothing() {
    let script = Script {
        request: 1,
        timebase_num: 1,
        divisor: 1,
        lcm: 1,
        encoders: 2,
        started: 2,
        ..Script::default()
    };
    let rust = log(Some(export()), &script);
    assert_eq!(rust, log(None, &script));
    let ops: Vec<i64> = rust.iter().map(|e| e[0]).collect();
    assert_eq!(ops, [OP_RESULT]);
}

#[test]
fn planted_mutants_are_caught() {
    // SAFETY: a count.
    let mutants = unsafe { oracle_encoder_group_reconfigure_request_mutants() };
    assert_eq!(mutants, 12);
    for index in 0..mutants {
        let caught = grid().any(|script| {
            // SAFETY: the oracle runs the original and the mutant itself.
            unsafe {
                oracle_encoder_group_reconfigure_request_mutant_probe(index, &script) & 1 != 0
            }
        });
        assert!(caught, "mutant {index} not caught");
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: cases(256), failure_persistence: None,
        ..ProptestConfig::default()
    })]
    /// Small counters, so the branches meet, over wide pts, timebases,
    /// divisors and LCMs (no timestep of 0 and no pts beyond `i64`, where C
    /// is undefined).
    #[test]
    fn export_matches_the_original(
        request in 0u64..4,
        next_pts in -1_000_000_000_000i64..1_000_000_000_000,
        pts_same in any::<bool>(),
        last in 0u64..4,
        last_handled in 0u64..4,
        cur_pts in -1_000_000_000_000i64..1_000_000_000_000,
        encoders in 0u64..4,
        updated in 0u32..4,
        reconfigured in 0u32..4,
        started in 0u32..4,
        lcm in 1u32..=60,
        timebase_num in 1u32..=100_000,
        divisor in 1u32..=60,
        bits in 0u8..8,
    ) {
        let script = Script {
            request,
            next_pts: if pts_same { cur_pts } else { next_pts },
            last,
            last_handled,
            cur_pts,
            encoders,
            updated,
            reconfigured,
            started,
            lcm,
            timebase_num,
            divisor,
            again: bits & 1,
            has_group: (bits >> 1) & 1,
            requested: (bits >> 2) & 1,
            pad: [0; 5],
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
