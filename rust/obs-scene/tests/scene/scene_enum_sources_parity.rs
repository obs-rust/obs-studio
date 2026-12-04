//! Tier 3: the verbatim C `scene_enum_sources` (through its wrappers
//! `scene_enum_active_sources` and `scene_enum_all_sources`) against the Rust
//! exports, on the same real-layout scene, items and sources, with the same
//! scripted callback, through the production adapter and the same recording
//! stand-ins for the scene's full lock, the running check and the item
//! references. The call logs (each lock, running check, reference and
//! callback with its arguments, the lock depth and every item's references)
//! and the scene and items after the call are compared. No intentional
//! differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_scene::ffi::scene_enum_sources::{
    EnumProc, scene_enum_active_sources as active_export, scene_enum_all_sources as all_export,
};
use proptest::prelude::*;

type EnumFn = unsafe extern "C" fn(*mut c_void, EnumProc, *mut c_void);

const ITEMS: usize = 5;
const ACTIONS: usize = 4;
/// `enum ses_action` of `oracle/scene_enum_sources.c`: none, remove,
/// deactivate, activate, clear the transitions, run a hide transition, stop
/// every transition, append, NULL source.
const KINDS: u8 = 9;

/// `struct ses_script` of `oracle/scene_enum_sources.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    active: bool,
    count: u8,
    active_mask: u8,
    running: u8,
    show: [u8; ITEMS],
    hide: [u8; ITEMS],
    action: [u8; ACTIONS],
    target: [u8; ACTIONS],
}

unsafe extern "C" {
    fn oracle_scene_enum_sources_probe(active: EnumFn, all: EnumFn, script: *const Script) -> u32;
    fn oracle_scene_enum_sources_mutants() -> u32;
    fn oracle_scene_enum_sources_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout scene, items and sources it
    // passes; the stand-ins never touch a real mutex or reference.
    unsafe { oracle_scene_enum_sources_probe(active_export, all_export, script) }
}

/// Both walks; up to four items, some inactive; item 0 with each pair of
/// transitions, item 1 with a hide transition; every running state of the
/// two transitions; one action on the first or second call on any item.
fn grid() -> impl Iterator<Item = Script> {
    [true, false].into_iter().flat_map(|active| {
        (0..=4u8).flat_map(move |count| {
            let all = (1u8 << count) - 1;
            [all, 0b10 & all, 0]
                .into_iter()
                .flat_map(move |active_mask| {
                    [(0, 0), (1, 2), (2, 0), (0, 1)]
                        .into_iter()
                        .flat_map(move |(show, hide)| {
                            [0u8, 0b0001, 0b0010, 0b0100, 0b1000, 0b0101, 0b1111]
                                .into_iter()
                                .flat_map(move |running| {
                                    let mut base = Script {
                                        active,
                                        count,
                                        active_mask,
                                        running,
                                        ..Script::default()
                                    };
                                    base.show[0] = show;
                                    base.hide[0] = hide;
                                    base.hide[1] = 2;
                                    let acted = (0..2).flat_map(move |call| {
                                        (1..KINDS).flat_map(move |kind| {
                                            (0..3).map(move |target| {
                                                let mut script = base;
                                                script.action[call] = kind;
                                                script.target[call] = target;
                                                script
                                            })
                                        })
                                    });
                                    core::iter::once(base).chain(acted)
                                })
                        })
                })
        })
    })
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
    let count = unsafe { oracle_scene_enum_sources_mutants() };
    assert_eq!(count, 10);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_scene_enum_sources_mutant_probe(index, &script) };
                result & 1 != 0
            }),
            "mutant {index} survived"
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: cases(256), failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn random_walks_match_c(
        active in any::<bool>(),
        count in 0u8..=6,
        active_mask in any::<u8>(),
        running in 0u8..16,
        show in prop::array::uniform5(0u8..4),
        hide in prop::array::uniform5(0u8..4),
        action in prop::array::uniform4(0..KINDS + 1),
        target in prop::array::uniform4(0u8..6),
    ) {
        let script = Script {
            active,
            count,
            active_mask,
            running,
            show,
            hide,
            action,
            target,
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
