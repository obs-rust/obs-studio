//! Tier 3: the original C binding removal
//! (rust/obs-c-oracle/oracle/hotkey_remove_bindings.c) against the Rust port,
//! on the same stand-in core through the production field adapter. No
//! intentional differences.
use obs_hotkey::ffi::remove_bindings as ffi;
use proptest::prelude::*;

const MAX: usize = 16;
const LOAD_MAX: usize = 4;
const ALL: usize = MAX + LOAD_MAX;

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
struct Script {
    count: usize,
    ids: [usize; MAX],
    pressed: [bool; MAX],
    load_count: usize,
    load_ids: [usize; LOAD_MAX],
    load_pressed: [bool; LOAD_MAX],
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Outcome {
    released_len: usize,
    released: [usize; ALL],
    count: usize,
    ids: [usize; ALL],
    tags: [usize; ALL],
    pressed: [bool; ALL],
}

unsafe extern "C" {
    fn oracle_hotkey_remove_bindings_begin(script: *const Script, out: *mut Outcome);
    fn oracle_hotkey_remove_bindings_end();
    fn oracle_obs_hotkey_seam_remove_bindings(id: usize) -> bool;
}

/// Remove each of `ids` in turn on one world; the results and what is left.
fn run(script: &Script, ids: &[usize], original: bool) -> (Vec<bool>, Outcome) {
    let mut out = Outcome::default();
    let mut removed = Vec::new();
    // SAFETY: begin builds a thread-local world from a bounded script; every
    // call below runs on this thread before end frees it.
    unsafe {
        oracle_hotkey_remove_bindings_begin(script, &mut out);
        for &id in ids {
            removed.push(if original {
                oracle_obs_hotkey_seam_remove_bindings(id)
            } else {
                ffi::remove_bindings(id)
            });
        }
        oracle_hotkey_remove_bindings_end();
    }
    (removed, out)
}

fn compare(script: &Script, ids: &[usize]) {
    let expected = run(script, ids, true);
    assert_eq!(run(script, ids, false), expected, "{script:?} {ids:?}");
}

fn script(bindings: &[(usize, bool)], load: &[(usize, bool)]) -> Script {
    let mut s = Script {
        count: bindings.len(),
        load_count: load.len(),
        ..Script::default()
    };
    for (i, &(id, pressed)) in bindings.iter().enumerate() {
        s.ids[i] = id;
        s.pressed[i] = pressed;
    }
    for (i, &(id, pressed)) in load.iter().enumerate() {
        s.load_ids[i] = id;
        s.load_pressed[i] = pressed;
    }
    s
}

#[test]
fn remove_bindings_matches_c_on_the_characterized_arrays() {
    let cases = [
        script(
            &[(1, false), (2, false), (1, false), (3, false), (1, false)],
            &[],
        ),
        script(&[(2, true), (3, false)], &[]),
        script(&[], &[]),
        script(&[(1, true), (2, true), (1, false), (1, true)], &[]),
        script(
            &[(5, false), (1, true), (1, true)],
            &[(1, true), (7, false)],
        ),
        script(&[(1, true)], &[(1, true), (1, true), (2, true), (1, false)]),
    ];
    for case in &cases {
        for ids in [&[1][..], &[0], &[1, 2], &[2, 1, 1]] {
            compare(case, ids);
        }
    }
}

#[test]
fn remove_bindings_reports_what_c_does() {
    let (removed, out) = run(
        &script(
            &[(5, false), (1, true), (1, true)],
            &[(1, true), (7, false)],
        ),
        &[1, 1],
        false,
    );
    assert_eq!(removed, vec![true, false]);
    // Tag 1 is released first and loads tags 16 (id 1, pressed) and 17 at
    // the front; the rescan releases 16, then 2.
    assert_eq!(&out.released[..out.released_len], &[1, 16, 2]);
    assert_eq!(out.count, 2);
    assert_eq!(&out.ids[..2], &[7, 5]);
    assert_eq!(&out.tags[..2], &[17, 0]);
}

fn arb_script() -> impl Strategy<Value = (Script, Vec<usize>)> {
    (
        prop::collection::vec((0usize..4, any::<bool>()), 0..=MAX),
        prop::collection::vec((0usize..4, any::<bool>()), 0..=LOAD_MAX),
        prop::collection::vec(0usize..5, 1..4),
    )
        .prop_map(|(bindings, load, ids)| (script(&bindings, &load), ids))
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    #[test]
    fn remove_bindings_matches_c((script, ids) in arb_script()) {
        compare(&script, &ids);
    }
}
