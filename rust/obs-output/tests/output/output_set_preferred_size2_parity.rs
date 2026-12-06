//! Tier 3 (#6218): the verbatim C `obs_output_set_preferred_size2()` against
//! the Rust export, on the same real-layout output and video encoders,
//! through the production adapter. The log lines (level and text), every
//! `obs_encoder_set_scaled_size()` call, the output's scaled size and its
//! slots after the call are compared. No intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::output_set_preferred_size2::obs_output_set_preferred_size2;
use proptest::prelude::*;

type SetFn = unsafe extern "C" fn(*mut c_void, u32, u32, usize);

const VIDEO: u32 = 1 << 0;
const AUDIO: u32 = 1 << 1;
const ENCODED: u32 = 1 << 2;
const MULTI_TRACK_VIDEO: u32 = 1 << 6;

/// The index the oracle turns into `SIZE_MAX`.
const INDEX_MAX: u8 = 255;

/// `struct ps_script` of `oracle/output_set_preferred_size2.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    null: u8,
    active: u8,
    idx: u8,
    spare: u8,
    slots: u16,
    spare2: u16,
    flags: u32,
    width: u32,
    height: u32,
}

unsafe extern "C" {
    fn oracle_output_set_preferred_size2_probe(actual: SetFn, script: *const Script) -> u32;
    fn oracle_output_set_preferred_size2_mutants() -> u32;
    fn oracle_output_set_preferred_size2_mutant_probe(index: u32, script: *const Script) -> u32;
}

// The probes swap the process-wide log handler, which a probe in any other
// module of this binary can swap back mid-call, so every test here runs
// alone in its own process (`super::isolated`).
fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout output and encoders it passes.
    unsafe { oracle_output_set_preferred_size2_probe(obs_output_set_preferred_size2, script) }
}

/// A NULL output; raw and encoded, with and without the video flag (and with
/// unrelated flags); active or not; every video slot, the first indexes past
/// them and `SIZE_MAX`; every slot empty, full, or all but the selected one;
/// sizes with a zero, a maximum and swapped axes.
fn grid() -> impl Iterator<Item = Script> {
    (0..2u8).flat_map(|null| {
        [
            0,
            AUDIO | ENCODED,
            VIDEO,
            VIDEO | ENCODED,
            VIDEO | ENCODED | AUDIO | MULTI_TRACK_VIDEO,
        ]
        .into_iter()
        .flat_map(move |flags| {
            (0..2u8).flat_map(move |active| {
                (0..12u8).chain([INDEX_MAX]).flat_map(move |idx| {
                    let all = 0x3ffu16;
                    let but = if idx < 10 { all & !(1 << idx) } else { all };
                    [0, all, but, 0x155].into_iter().flat_map(move |slots| {
                        [(1919, 1079), (0, 701), (u32::MAX, 3)].into_iter().map(
                            move |(width, height)| Script {
                                null,
                                active,
                                idx,
                                slots,
                                flags,
                                width,
                                height,
                                ..Script::default()
                            },
                        )
                    })
                })
            })
        })
    })
}

#[test]
fn every_call_matches_c() {
    if !super::isolated(concat!(module_path!(), "::every_call_matches_c")) {
        return;
    }
    for script in grid() {
        assert_eq!(probe(&script), 0, "{script:?}");
    }
}

/// Each planted mutant of the original differs from it on some call of the
/// grid.
#[test]
fn planted_mutants_are_caught() {
    if !super::isolated(concat!(module_path!(), "::planted_mutants_are_caught")) {
        return;
    }
    // SAFETY: reads a constant.
    let count = unsafe { oracle_output_set_preferred_size2_mutants() };
    assert_eq!(count, 8);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result =
                    unsafe { oracle_output_set_preferred_size2_mutant_probe(index, &script) };
                result & 1 != 0
            }),
            "mutant {index} survived"
        );
    }
}

#[test]
fn random_calls_match_c() {
    if !super::isolated(concat!(module_path!(), "::random_calls_match_c")) {
        return;
    }
    proptest!(ProptestConfig {
        cases: cases(256), failure_persistence: None,
        ..ProptestConfig::default()
    }, |(
        null in 0u8..2,
        active in 0u8..2,
        idx in prop_oneof![0u8..16, Just(INDEX_MAX)],
        slots in 0u16..0x400,
        flags in any::<u32>(),
        width in any::<u32>(),
        height in any::<u32>(),
    )| {
        let script = Script { null, active, idx, slots, flags, width, height, ..Script::default() };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    });
}
