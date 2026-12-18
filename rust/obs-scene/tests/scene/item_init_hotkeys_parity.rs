//! Tier 3: the verbatim C `init_hotkeys()` against the Rust export
//! `obs_sceneitem_init_hotkeys_run()`, on the same real-layout core, scene
//! source, scene and item and through the production adapter and the same
//! recording stand-ins for `obs_data_get_array()`, `obs_data_set_array()`,
//! `obs_data_array_release()` and `obs_hotkey_pair_register_source()`. The
//! call logs (each call with its arguments; then the item's pair, the hotkey
//! data's keys and every array's references) are compared, over ids at both
//! ends, names (NULL, empty, holding `%1`), templates (NULL, empty, with and
//! without `%1`), every legacy and id-based binding combination and missing
//! hotkey data, and a proptest. No intentional differences.
use core::ffi::{c_char, c_void};
use obs_scene::ffi::item_init_hotkeys::obs_sceneitem_init_hotkeys_run;
use proptest::prelude::*;
use std::ffi::CString;
use std::ptr;

type InitFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_char);

/// `struct sihk_script` of `oracle/sceneitem_init_hotkeys.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Script {
    id: i64,
    bindings: u8,
    pad: [u8; 7],
}

unsafe extern "C" {
    fn oracle_sceneitem_init_hotkeys_probe(
        actual: InitFn,
        script: *const Script,
        name: *const c_char,
        show_template: *const c_char,
        hide_template: *const c_char,
    ) -> u32;
    fn oracle_sceneitem_init_hotkeys_mutants() -> u32;
    fn oracle_sceneitem_init_hotkeys_mutant_probe(
        index: u32,
        script: *const Script,
        name: *const c_char,
        show_template: *const c_char,
        hide_template: *const c_char,
    ) -> u32;
}

#[derive(Clone, Debug)]
struct Case {
    script: Script,
    name: Option<CString>,
    show: Option<CString>,
    hide: Option<CString>,
}

fn ptr_of(s: &Option<CString>) -> *const c_char {
    s.as_ref().map_or(ptr::null(), |s| s.as_ptr())
}

fn probe(case: &Case) -> u32 {
    // SAFETY: the oracle owns the real-layout core, scene, source and item
    // it passes, live for the call; the strings are C strings or NULL.
    unsafe {
        oracle_sceneitem_init_hotkeys_probe(
            obs_sceneitem_init_hotkeys_run,
            &case.script,
            ptr_of(&case.name),
            ptr_of(&case.show),
            ptr_of(&case.hide),
        )
    }
}

fn mutant_probe(index: u32, case: &Case) -> u32 {
    // SAFETY: as `probe`, with the oracle's own mutant on both sides.
    unsafe {
        oracle_sceneitem_init_hotkeys_mutant_probe(
            index,
            &case.script,
            ptr_of(&case.name),
            ptr_of(&case.show),
            ptr_of(&case.hide),
        )
    }
}

fn c(s: Option<&str>) -> Option<CString> {
    s.map(|s| CString::new(s).expect("no NUL"))
}

const IDS: [i64; 6] = [0, 1, 7, -5, i64::MAX, i64::MIN];
const NAMES: [Option<&str>; 6] = [
    None,
    Some(""),
    Some("source"),
    Some("a%1b"),
    Some("%1"),
    Some("7"),
];
const TEMPLATES: [Option<&str>; 5] = [None, Some(""), Some("Show %1"), Some("%1%1"), Some("x%")];

/// Every id, name, pair of templates and binding combination.
fn grid() -> Vec<Case> {
    let mut out = Vec::new();
    for id in IDS {
        for name in NAMES {
            for show in TEMPLATES {
                for hide in TEMPLATES {
                    for bindings in 0..32u8 {
                        out.push(Case {
                            script: Script {
                                id,
                                bindings,
                                pad: [0; 7],
                            },
                            name: c(name),
                            show: c(show),
                            hide: c(hide),
                        });
                    }
                }
            }
        }
    }
    out
}

#[test]
fn grid_matches_the_original() {
    let cases = grid();
    // 6 ids, 6 names, 5 x 5 templates, 32 binding combinations.
    assert_eq!(cases.len(), 28_800);
    for case in &cases {
        assert_eq!(probe(case), 0, "{case:?}");
    }
}

/// Every planted mutant of the original differs from it on some case of
/// the grid, so the probe would catch the same change in the port.
#[test]
fn grid_catches_every_mutant() {
    // SAFETY: no arguments.
    let mutants = unsafe { oracle_sceneitem_init_hotkeys_mutants() };
    assert!(mutants >= 16);
    let cases = grid();
    for index in 0..mutants {
        assert!(
            cases.iter().any(|case| mutant_probe(index, case) & 1 != 0),
            "mutant {index} is not caught"
        );
    }
}

fn text() -> impl Strategy<Value = Option<CString>> {
    prop::option::weighted(
        0.9,
        prop::collection::vec(
            prop_oneof![Just(b'%'), Just(b'1'), Just(b'a'), Just(b'.'), 1u8..=255],
            0..12,
        )
        .prop_map(|bytes| Some(CString::new(bytes).expect("no NUL"))),
    )
    .prop_map(Option::flatten)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]
    #[test]
    fn random_cases_match_the_original(
        id in any::<i64>(),
        bindings in 0u8..32,
        name in text(),
        show in text(),
        hide in text(),
    ) {
        let case = Case { script: Script { id, bindings, pad: [0; 7] }, name, show, hide };
        prop_assert_eq!(probe(&case), 0, "{:?}", case);
    }
}
