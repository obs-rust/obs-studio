//! Tier 3 (#6274): the verbatim C `obs_encoder_shutdown()` against the Rust
//! export, on the same real-layout encoder and fixture core, through the
//! production adapter. Every call that leaves the unit is recorded in order
//! with what it was given: the init and mixes mutexes' lock and unlock, the
//! plugin's destroy (with its data and the timing, paired, error, media and
//! mix state), `encoder_set_video()`, each mix freed (with the list's
//! length), each paired encoder's weak release, the paired list's free and
//! the last error change; then the data, timing fields, media, mixes left
//! with their references, paired list and lock state. No intentional
//! differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_encoder::ffi::shutdown::obs_encoder_shutdown;
use proptest::prelude::*;

type ShutdownFn = unsafe extern "C" fn(*mut c_void);

/// `struct sd_script` of `oracle/encoder_shutdown.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    data: u8,
    error: u8,
    timing: u8,
    paired: u8,
    shrink: u8,
    mixes: u8,
    mix: [u8; 3],
}

unsafe extern "C" {
    fn oracle_encoder_shutdown_probe(actual: ShutdownFn, script: *const Script) -> u32;
    fn oracle_encoder_shutdown_mutants() -> u32;
    fn oracle_encoder_shutdown_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_encoder_shutdown_script_size() -> usize;
}

/// The mix kinds: video (another one, the media, the original video),
/// encoder-only or not, one or two references.
const KINDS: [u8; 12] = [0, 1, 2, 4, 5, 6, 8, 9, 10, 12, 13, 14];

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout encoder and core it passes;
    // its stand-ins record instead of freeing.
    unsafe { oracle_encoder_shutdown_probe(obs_encoder_shutdown, script) }
}

/// With and without data, last error, timing and a shrinking paired list,
/// zero to two paired encoders, and zero to two mixes of every kind.
fn grid() -> impl Iterator<Item = Script> {
    let mixes = std::iter::once((0u8, [0u8; 3]))
        .chain(KINDS.iter().map(|&a| (1, [a, 0, 0])))
        .chain(
            KINDS
                .iter()
                .flat_map(|&a| KINDS.iter().map(move |&b| (2, [a, b, 0]))),
        );
    mixes.flat_map(|(count, mix)| {
        (0..32u8).map(move |bits| Script {
            data: bits & 1,
            error: (bits >> 1) & 1,
            timing: (bits >> 2) & 1,
            shrink: (bits >> 3) & 1,
            paired: if bits >> 4 & 1 == 0 { 0 } else { 2 },
            mixes: count,
            mix,
        })
    })
}

#[test]
fn script_layout_matches_c() {
    // SAFETY: reads a constant.
    let size = unsafe { oracle_encoder_shutdown_script_size() };
    assert_eq!(size, size_of::<Script>());
}

#[test]
fn every_call_matches_c() {
    for script in grid() {
        assert_eq!(probe(&script), 0, "{script:?}");
    }
}

/// Each planted mutant of the original differs from it on some call of the
/// grid.
#[test]
fn planted_mutants_are_caught() {
    // SAFETY: reads a constant.
    let count = unsafe { oracle_encoder_shutdown_mutants() };
    assert_eq!(count, 17);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_encoder_shutdown_mutant_probe(index, &script) };
                result & 1 != 0
            }),
            "mutant {index} survived"
        );
    }
}

#[test]
fn random_calls_match_c() {
    proptest!(ProptestConfig {
        cases: cases(256), failure_persistence: None,
        ..ProptestConfig::default()
    }, |(bits in 0u8..32, paired in 0u8..=3, mixes in 0u8..=3,
         a in 0usize..12, b in 0usize..12, c in 0usize..12)| {
        let script = Script {
            data: bits & 1,
            error: (bits >> 1) & 1,
            timing: (bits >> 2) & 1,
            shrink: (bits >> 3) & 1,
            paired,
            mixes,
            mix: [KINDS[a], KINDS[b], KINDS[c]],
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    });
}
