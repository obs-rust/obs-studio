//! Tier 3: the original C shortcut clearing
//! (rust/obs-c-oracle/oracle/hotkey_background_clear_shortcuts.c) against the
//! Rust port, on the same real background struct through the production
//! field adapter. No intentional differences.
use core::ffi::{c_char, c_void};
use obs_hotkey::ffi::background_clear_shortcuts::{
    Background, obs_hotkeys_background_clear_shortcuts,
};
use proptest::prelude::*;
use std::ffi::CString;

const MAX: usize = 16;

#[repr(C)]
struct Script {
    count: usize,
    triggers: [*const c_char; MAX],
    reserve: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Outcome {
    num: usize,
    capacity: usize,
    same_array: bool,
    state: u32,
    flags: u32,
    app_id_kept: bool,
    probe: bool,
    retry: bool,
    configure: bool,
}

unsafe extern "C" {
    fn oracle_hotkey_background_clear_shortcuts_begin(script: *const Script) -> *mut c_void;
    fn oracle_hotkey_background_clear_shortcuts_background(world: *mut c_void) -> *mut Background;
    fn oracle_hotkey_background_clear_shortcuts_end(world: *mut c_void, out: *mut Outcome);
    fn oracle_obs_hotkeys_background_clear_shortcuts(background: *mut Background);
}

/// Clear `clears` times on a fresh background; what is left.
fn run(triggers: &[Option<&str>], reserve: usize, clears: usize, original: bool) -> Outcome {
    let owned: Vec<Option<CString>> = triggers
        .iter()
        .map(|t| t.map(|t| CString::new(t).unwrap()))
        .collect();
    let mut script = Script {
        count: owned.len(),
        triggers: [core::ptr::null(); MAX],
        reserve,
    };
    for (slot, t) in script.triggers.iter_mut().zip(&owned) {
        *slot = t.as_ref().map_or(core::ptr::null(), |t| t.as_ptr());
    }
    let mut out = Outcome::default();
    // SAFETY: begin builds a private background from a bounded script and
    // copies every trigger; both clears free only those copies; end frees the
    // rest and the world once.
    unsafe {
        let world = oracle_hotkey_background_clear_shortcuts_begin(&script);
        let background = oracle_hotkey_background_clear_shortcuts_background(world);
        for _ in 0..clears {
            if original {
                oracle_obs_hotkeys_background_clear_shortcuts(background);
            } else {
                obs_hotkeys_background_clear_shortcuts(background);
            }
        }
        oracle_hotkey_background_clear_shortcuts_end(world, &mut out);
    }
    out
}

fn compare(triggers: &[Option<&str>], reserve: usize, clears: usize) {
    let expected = run(triggers, reserve, clears, true);
    assert_eq!(
        run(triggers, reserve, clears, false),
        expected,
        "{triggers:?} reserve {reserve} clears {clears}"
    );
}

#[test]
fn clear_shortcuts_matches_c_on_the_characterized_arrays() {
    let cases: [&[Option<&str>]; 4] = [
        &[Some("CTRL+a"), None, Some(""), Some("ALT+SHIFT+d")],
        &[],
        &[None, None],
        &[Some("e")],
    ];
    for case in cases {
        for reserve in [0, 8] {
            for clears in [1, 2] {
                compare(case, reserve, clears);
            }
        }
    }
}

#[test]
fn clear_shortcuts_empties_and_keeps_storage_as_c_does() {
    let out = run(&[Some("CTRL+a"), None, Some("b")], 0, 1, false);
    assert_eq!(out.num, 0);
    assert!(out.capacity >= 3);
    assert!(out.same_array);
    assert_eq!(out.flags, 0xa5a5);
    assert!(out.app_id_kept && out.probe && out.configure && !out.retry);
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    #[test]
    fn clear_shortcuts_matches_c(
        triggers in prop::collection::vec(prop::option::of("[A-Za-z+]{0,12}"), 0..=MAX),
        reserve in 0usize..20,
        clears in 1usize..3,
    ) {
        let triggers: Vec<Option<&str>> = triggers.iter().map(|t| t.as_deref()).collect();
        compare(&triggers, reserve, clears);
    }
}
