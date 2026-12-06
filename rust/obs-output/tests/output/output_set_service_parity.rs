//! Tier 3 (#6210): the verbatim C `obs_output_set_service()` against the
//! Rust export, on the same real-layout outputs and services, through the
//! production adapter. The log lines (level and text) and every output and
//! service link after the call are compared. No intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::output_set_service::obs_output_set_service;
use proptest::prelude::*;

type SetFn = unsafe extern "C" fn(*mut c_void, *mut c_void);

const SERVICE: u32 = 1 << 3;
const VIDEO: u32 = 1 << 0;
const ENCODED: u32 = 1 << 2;

/// `struct ss_script` of `oracle/output_set_service.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    null: u8,
    active: u8,
    service: u8,
    service_active: u8,
    output_service: [u8; 3],
    service_output: [u8; 2],
    flags: u32,
}

unsafe extern "C" {
    fn oracle_output_set_service_probe(actual: SetFn, script: *const Script) -> u32;
    fn oracle_output_set_service_mutants() -> u32;
    fn oracle_output_set_service_mutant_probe(index: u32, script: *const Script) -> u32;
}

// The probes swap the process-wide log handler, which a probe in any other
// module of this binary can swap back mid-call, so every test here runs
// alone in its own process (`super::isolated`).
fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout outputs and services it passes.
    unsafe { oracle_output_set_service_probe(obs_output_set_service, script) }
}

/// A NULL output; with and without the service flag (and with unrelated
/// flags); active or not; a NULL service or either one, active or not;
/// every service link on the target and one other output, and every output
/// link on each service.
fn grid() -> impl Iterator<Item = Script> {
    (0..2u8).flat_map(|null| {
        [VIDEO, SERVICE, SERVICE | VIDEO | ENCODED]
            .into_iter()
            .flat_map(move |flags| {
                (0..2u8).flat_map(move |active| {
                    (0..3u8).flat_map(move |service| {
                        (0..4u8).flat_map(move |service_active| {
                            (0..3u8).flat_map(move |target_link| {
                                (0..3u8).flat_map(move |other_link| {
                                    (0..4u8).flat_map(move |first| {
                                        (0..4u8).map(move |second| Script {
                                            null,
                                            active,
                                            service,
                                            service_active,
                                            output_service: [target_link, other_link, 0],
                                            service_output: [first, second],
                                            flags,
                                        })
                                    })
                                })
                            })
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
    let count = unsafe { oracle_output_set_service_mutants() };
    assert_eq!(count, 7);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_output_set_service_mutant_probe(index, &script) };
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
        service in 0u8..3,
        service_active in 0u8..4,
        output_service in prop::array::uniform3(0u8..3),
        service_output in prop::array::uniform2(0u8..4),
        flags in any::<u32>(),
    )| {
        let script = Script { null, active, service, service_active, output_service, service_output, flags };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    });
}
