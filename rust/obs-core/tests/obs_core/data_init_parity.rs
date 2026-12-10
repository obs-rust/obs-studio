//! Tier 3: the original `obs_init_data()` (oracle `data_init.c`) and the
//! Rust shim on one recording fixture core, which the shim reaches through
//! the oracle's copies of the real `obs-core-data-init-fields.c.h`
//! adapters. For each setup (any set of failing mutexes, the flag set or
//! not beforehand) both must return the same result, make the same calls in
//! the same order with the same arguments, and leave every byte of the core
//! the same. Five mutants of the safe core's steps must fail.
use core::cell::Cell;

use obs_core::data_init::{DataMutex, Host, init_data};
use obs_core::ffi::data_init::obs_init_data;
use proptest::prelude::*;

type InitFn = unsafe extern "C" fn() -> bool;

unsafe extern "C" {
    fn oracle_data_init_probe(
        init: InitFn,
        fail: u32,
        valid: bool,
        original: *mut bool,
        steps: *mut u32,
    ) -> u32;

    fn obs_core_data_init_mutex_values();
    fn obs_core_data_init_mutex(which: u32) -> bool;
    fn obs_core_data_init_tables();
    fn obs_core_data_init_valid() -> bool;
}

/// The probe's difference bits, the original's result and its step count.
fn probe(init: InitFn, fail: u32, valid: bool) -> (u32, bool, u32) {
    let mut original = false;
    let mut steps = 0;
    // SAFETY: the probe owns its fixture; the candidate only reaches it.
    let diff =
        unsafe { oracle_data_init_probe(init, fail, valid, &raw mut original, &raw mut steps) };
    (diff, original, steps)
}

/// Every branch: no failure, then each mutex failing first (alone, or with
/// every later one failing too), each with the flag clear or set.
fn branches() -> Vec<(u32, bool)> {
    let mut cases = Vec::new();
    for valid in [false, true] {
        cases.push((0, valid));
        for at in 0..8 {
            cases.push((1 << at, valid));
            cases.push((0xff << at & 0xff, valid));
        }
    }
    cases
}

#[test]
fn data_init_parity_every_branch() {
    for (fail, valid) in branches() {
        let (diff, _, steps) = probe(obs_init_data, fail, valid);
        assert_eq!(diff, 0, "fail {fail:#x} valid {valid}");
        assert!(steps > 0, "fail {fail:#x} valid {valid}");
    }
}

#[test]
fn data_init_parity_original_answers() {
    // The probe reports the original's own answers, so a match is not two
    // empty runs.
    let (_, ok, steps) = probe(obs_init_data, 0, false);
    assert!(ok);
    // two init values, eight mutexes, the private data.
    assert_eq!(steps, 11);
    let (_, ok, steps) = probe(obs_init_data, 1, false);
    assert!(!ok);
    // two init values, the first mutex.
    assert_eq!(steps, 3);
    let (_, ok, steps) = probe(obs_init_data, 1 << 7, true);
    assert!(ok);
    // two init values, all eight mutexes, no private data.
    assert_eq!(steps, 10);
}

proptest! {
    #[test]
    fn data_init_parity_any_setup(fail in 0u32..256, valid: bool) {
        let (diff, _, _) = probe(obs_init_data, fail, valid);
        prop_assert_eq!(diff, 0, "fail {:#x} valid {}", fail, valid);
    }
}

// Mutants: the safe core over the real adapters, with one step changed.

thread_local! {
    static MUTANT: Cell<u8> = const { Cell::new(0) };
}

fn mutant() -> u8 {
    MUTANT.with(Cell::get)
}

struct Mutated;

// SAFETY (every unsafe block): the adapters on the probe's fixture core.
impl Host for Mutated {
    fn init_mutex_values(&mut self) {
        // Mutant 1: the init values never set.
        if mutant() != 1 {
            unsafe { obs_core_data_init_mutex_values() }
        }
    }
    fn init_mutex(&mut self, mutex: DataMutex) -> bool {
        // Mutant 2: the canvases mutex skipped.
        if mutant() == 2 && mutex == DataMutex::Canvases {
            return true;
        }
        // Mutant 3: the outputs mutex's failure ignored.
        let ok = unsafe { obs_core_data_init_mutex(mutex.index()) };
        ok || (mutant() == 3 && mutex == DataMutex::Outputs)
    }
    fn init_tables(&mut self) {
        // Mutant 4: the tables left as they were.
        if mutant() != 4 {
            unsafe { obs_core_data_init_tables() }
        }
    }
    fn valid(&mut self) -> bool {
        // Mutant 5: every start reported as working.
        mutant() == 5 || unsafe { obs_core_data_init_valid() }
    }
}

unsafe extern "C" fn mutated_init() -> bool {
    init_data(&mut Mutated)
}

/// Whether the probe tells the mutant apart from the original on any branch.
fn caught(id: u8) -> bool {
    MUTANT.with(|m| m.set(id));
    let caught = branches()
        .into_iter()
        .any(|(fail, valid)| probe(mutated_init, fail, valid).0 != 0);
    MUTANT.with(|m| m.set(0));
    caught
}

#[test]
fn data_init_parity_unmutated_steps_match() {
    assert!(!caught(0));
}

#[test]
fn data_init_parity_catches_every_mutant() {
    for id in 1..=5 {
        assert!(caught(id), "mutant {id}");
    }
}
