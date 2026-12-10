//! Tier 3 for `obs_load_effect()` (#6414): the original C
//! (`oracle_obs_load_effect`) and the Rust shim's body
//! (`obs_load_effect_with`) over the same recording stand-ins for the file
//! lookup, the effect creation and the free (`oracle/load_effect.c`).
//! Compared: every call with its arguments and the slot at that moment, the
//! slot after, and the result. No exclusions.
use core::ffi::{c_char, c_void};
use core::ptr;
use std::sync::Mutex;

use obs_core::ffi::load_effect::{EffectCalls, obs_load_effect_with};
use proptest::prelude::*;

unsafe extern "C" {
    fn oracle_load_effect_reset(slot: *mut *mut c_void, found: *mut c_char, created: *mut c_void);
    fn oracle_load_effect_find(file: *const c_char) -> *mut c_char;
    fn oracle_load_effect_create(file: *const c_char, error: *mut *mut c_char) -> *mut c_void;
    fn oracle_load_effect_free(ptr: *mut c_void);
    fn oracle_load_effect_log(out: *mut usize, max: usize) -> usize;
    fn oracle_obs_load_effect(effect: *mut *mut c_void, file: *const c_char) -> *mut c_void;
}

/// The stand-ins keep one log; one probe at a time.
static PROBE: Mutex<()> = Mutex::new(());

/// The shim's calls, routed to the C stand-ins.
struct Recording;

impl EffectCalls for Recording {
    unsafe fn find(&mut self, file: *const c_char) -> *mut c_char {
        // SAFETY: the stand-in only records the pointer.
        unsafe { oracle_load_effect_find(file) }
    }
    unsafe fn create(&mut self, filename: *const c_char) -> *mut c_void {
        // SAFETY: the stand-in only records the pointers; NULL is the
        // production error string argument.
        unsafe { oracle_load_effect_create(filename, ptr::null_mut()) }
    }
    unsafe fn free(&mut self, filename: *mut c_char) {
        // SAFETY: the stand-in only records the pointer.
        unsafe { oracle_load_effect_free(filename.cast()) }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    result: usize,
    slot: usize,
    log: Vec<[usize; 4]>,
}

static FILE: &[u8] = b"deinterlace_yadif.effect\0";
static FOUND: [u8; 8] = *b"/found!\0";
static EFFECTS: [u8; 4] = [0; 4];

fn effect(i: usize) -> *mut c_void {
    ptr::from_ref(&EFFECTS[i]).cast_mut().cast()
}

/// Runs `calls` loads on one slot starting at `start`, with find answering
/// `found` and create `created`, through the original or the shim.
fn run(
    original: bool,
    start: *mut c_void,
    found: *mut c_char,
    created: *mut c_void,
    file: *const c_char,
    calls: usize,
) -> Vec<Outcome> {
    let mut slot = start;
    let mut outcomes = Vec::new();
    for _ in 0..calls {
        // SAFETY: the slot outlives every call; the stand-ins only record
        // and answer pointers, never dereferencing them.
        unsafe {
            oracle_load_effect_reset(&raw mut slot, found, created);
            let result = if original {
                oracle_obs_load_effect(&raw mut slot, file)
            } else {
                obs_load_effect_with(&mut Recording, &raw mut slot, file)
            };
            let mut words = [0usize; 64];
            let count = oracle_load_effect_log(words.as_mut_ptr(), 16);
            assert!(count <= 16);
            let log = words[..count * 4]
                .chunks(4)
                .map(|c| [c[0], c[1], c[2], c[3]])
                .collect();
            outcomes.push(Outcome {
                result: result as usize,
                slot: slot as usize,
                log,
            });
        }
    }
    outcomes
}

fn check(start: *mut c_void, found: *mut c_char, created: *mut c_void, file: *const c_char) {
    let _probe = PROBE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let c = run(true, start, found, created, file, 3);
    let rust = run(false, start, found, created, file, 3);
    assert_eq!(rust, c);
}

#[test]
fn every_slot_and_answer_matches_c() {
    let found = FOUND.as_ptr().cast_mut().cast();
    let file = FILE.as_ptr().cast();
    for start in [ptr::null_mut(), effect(0)] {
        for found in [ptr::null_mut(), found] {
            for created in [ptr::null_mut(), effect(1)] {
                for file in [ptr::null(), file] {
                    check(start, found, created, file);
                }
            }
        }
    }
}

#[test]
fn an_empty_slot_is_filled_before_the_name_is_freed() {
    let _probe = PROBE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let found: *mut c_char = FOUND.as_ptr().cast_mut().cast();
    let file: *const c_char = FILE.as_ptr().cast();
    let outcome = &run(false, ptr::null_mut(), found, effect(2), file, 1)[0];
    assert_eq!(outcome.result, effect(2) as usize);
    assert_eq!(
        outcome.log,
        [
            [1, file as usize, 0, 0],
            [2, found as usize, 0, 0],
            [3, found as usize, 0, effect(2) as usize],
        ]
    );
}

proptest! {
    #[test]
    fn arbitrary_pointers_match_c(start in prop::option::of(1..=usize::MAX), found in any::<usize>(), created in any::<usize>(), file in any::<usize>()) {
        // Pointers are only recorded and compared, never dereferenced; about
        // half the slots start empty.
        check(
            ptr::without_provenance_mut(start.unwrap_or(0)),
            ptr::without_provenance_mut(found),
            ptr::without_provenance_mut(created),
            ptr::without_provenance(file),
        );
    }
}
