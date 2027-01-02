//! Tier 3: the original listing of the outputs that the GPU encode thread's parallel jobs
//! deliver to, and the Rust entry (#7706), for three jobs over four outputs: fixed cases
//! and proptest. Both must leave the same refs and take and release each encoder's
//! `outputs_mutex` in the same order. An encoder shows its outputs only under that mutex.

use std::ffi::c_void;

use obs_core::ffi::gpu_encode_outputs::obs_gpu_encode_add_outputs;
use obs_util::ffi::darray::darray;
use proptest::prelude::*;

const JOBS: usize = 3;
const OUTPUTS: usize = 4;

/// `struct go_script` of `oracle/gpu_encode_outputs.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Script {
    num: [u8; JOBS],
    outputs: [[u8; OUTPUTS]; JOBS],
    audio: u8,
    before: u8,
}

type AddFn = unsafe extern "C" fn(*mut c_void, usize, *mut darray);

unsafe extern "C" {
    fn oracle_gpu_encode_outputs_script_size() -> usize;
    fn oracle_gpu_encode_outputs_probe(
        actual: AddFn,
        script: *const Script,
        refs: *mut usize,
    ) -> bool;
    fn oracle_gpu_encode_outputs_mutants() -> u32;
    fn oracle_gpu_encode_outputs_mutant_probe(mutant: u32, script: *const Script) -> bool;
}

const FIXED: [Script; 5] = [
    // No outputs at all.
    Script {
        num: [0; JOBS],
        outputs: [[0; OUTPUTS]; JOBS],
        audio: 0,
        before: 0,
    },
    // One output that every job delivers to, with and without audio.
    Script {
        num: [1; JOBS],
        outputs: [[2; OUTPUTS]; JOBS],
        audio: 0b0100,
        before: 0,
    },
    Script {
        num: [1; JOBS],
        outputs: [[2; OUTPUTS]; JOBS],
        audio: 0,
        before: 0,
    },
    // The refs of the last frame's array stay in front.
    Script {
        num: [2, 0, 4],
        outputs: [[0, 1, 0, 0], [0; OUTPUTS], [3, 2, 1, 0]],
        audio: 0b0101,
        before: 2,
    },
    // An output twice in one list.
    Script {
        num: [4, 3, 1],
        outputs: [[1, 1, 3, 1], [0, 0, 0, 0], [3, 0, 0, 0]],
        audio: 0b1010,
        before: 1,
    },
];

/// Checks the script; returns how many refs the original leaves.
fn check(script: &Script) -> usize {
    let mut refs = 0;
    // SAFETY: a script with the C layout (the_script_has_the_c_layout), used for the call.
    let equal = unsafe {
        oracle_gpu_encode_outputs_probe(obs_gpu_encode_add_outputs, script, &raw mut refs)
    };
    assert!(equal, "{script:?}");
    refs
}

#[test]
fn the_script_has_the_c_layout() {
    // SAFETY: returns a constant.
    let size = unsafe { oracle_gpu_encode_outputs_script_size() };
    assert_eq!(size, size_of::<Script>());
}

#[test]
fn fixed_cases_match_the_original() {
    let refs: Vec<usize> = FIXED.iter().map(check).collect();
    // Every output of every job, after the ones that were there.
    assert_eq!(refs, [0, 3, 3, 8, 9]);
}

#[test]
fn the_fixed_cases_catch_every_mutant() {
    // SAFETY: returns a constant.
    for mutant in 0..unsafe { oracle_gpu_encode_outputs_mutants() } {
        let caught = FIXED
            .iter()
            // SAFETY: a script with the C layout, used for the call.
            .any(|script| unsafe { !oracle_gpu_encode_outputs_mutant_probe(mutant, script) });
        assert!(caught, "mutant {mutant}");
    }
}

proptest! {
    #[test]
    fn any_lists_match_the_original(
        num in prop::array::uniform3(0u8..=4),
        outputs in prop::array::uniform3(prop::array::uniform4(0u8..4)),
        audio in 0u8..16,
        before in 0u8..4,
    ) {
        let refs = check(&Script { num, outputs, audio, before });
        let added: usize = num.iter().map(|&n| usize::from(n)).sum();
        prop_assert_eq!(refs, added + usize::from(before));
    }
}
