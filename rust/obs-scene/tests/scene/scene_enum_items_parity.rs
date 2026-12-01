//! Tier 3: the verbatim C `obs_scene_enum_items` against the Rust export, on
//! the same real-layout scenes and items, with the same scripted callback,
//! through the production adapter and the same recording stand-ins for the
//! scene's full lock and the item references. The call logs (each lock,
//! reference and callback with its arguments, the lock depths and every
//! item's references) and the scenes and items after the call are compared.
//! No intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_scene::ffi::group_enum::SceneCallback;
use obs_scene::ffi::scene_enum_items::obs_scene_enum_items as export;
use proptest::prelude::*;

type EnumFn = unsafe extern "C" fn(*mut c_void, Option<SceneCallback>, *mut c_void);

const ACTIONS: usize = 4;
/// `enum sei_action` of `oracle/scene_enum_items.c`: none, remove, mark
/// removed, move into the group's scene, append.
const KINDS: u8 = 5;
/// Past every visit: the callback never returns false.
const NEVER: u8 = 9;

/// `struct sei_script` of `oracle/scene_enum_items.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    null_scene: bool,
    null_callback: bool,
    count: u8,
    marked: u8,
    stop: u8,
    action: [u8; ACTIONS],
    target: [u8; ACTIONS],
}

unsafe extern "C" {
    fn oracle_scene_enum_items_probe(actual: EnumFn, script: *const Script) -> u32;
    fn oracle_scene_enum_items_mutants() -> u32;
    fn oracle_scene_enum_items_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout scenes and items it passes;
    // the stand-ins never touch a real mutex or reference.
    unsafe { oracle_scene_enum_items_probe(export, script) }
}

/// NULL scene or callback; up to four items, some marked removed; the
/// callback stopping on a visit or never; one action on the first or second
/// visit on any item.
fn grid() -> impl Iterator<Item = Script> {
    let nulls =
        [(true, false), (false, true), (true, true)].map(|(null_scene, null_callback)| Script {
            null_scene,
            null_callback,
            count: 2,
            stop: NEVER,
            ..Script::default()
        });
    let walks = (0..=4u8).flat_map(|count| {
        let all = (1u8 << count) - 1;
        [0, 0b10 & all, all].into_iter().flat_map(move |marked| {
            [0, 1, 2, NEVER].into_iter().flat_map(move |stop| {
                let base = Script {
                    count,
                    marked,
                    stop,
                    ..Script::default()
                };
                let acted = (0..2).flat_map(move |visit| {
                    (1..KINDS).flat_map(move |kind| {
                        (0..6).map(move |target| {
                            let mut script = base;
                            script.action[visit] = kind;
                            script.target[visit] = target;
                            script
                        })
                    })
                });
                core::iter::once(base).chain(acted)
            })
        })
    });
    nulls.into_iter().chain(walks)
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
    let count = unsafe { oracle_scene_enum_items_mutants() };
    assert_eq!(count, 10);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_scene_enum_items_mutant_probe(index, &script) };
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
        nulls in 0u8..8,
        count in 0u8..=6,
        marked in any::<u8>(),
        stop in 0u8..=NEVER,
        action in prop::array::uniform4(0..KINDS),
        target in prop::array::uniform4(0u8..6),
    ) {
        let script = Script {
            null_scene: nulls == 0,
            null_callback: nulls == 1,
            count,
            marked,
            stop,
            action,
            target,
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
