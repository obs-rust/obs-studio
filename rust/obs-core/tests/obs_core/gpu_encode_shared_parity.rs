//! Tier 3: the original shared-output marking of the GPU encode thread's
//! parallel jobs (`oracle_obs_gpu_encode_mark_shared`) and the Rust entry
//! (#7707), over the same refs: fixed cases and proptest lists of up to 12
//! refs over 4 outputs and 4 jobs, with any flags set beforehand. Both must
//! leave every ref, all five fields, the same.
use std::ffi::c_void;
use std::ptr;

use obs_core::ffi::gpu_encode_shared::obs_gpu_encode_mark_shared;
use obs_core::gpu_encode_shared::OutputRef;
use proptest::prelude::*;

unsafe extern "C" {
    fn oracle_obs_gpu_encode_mark_shared(refs: *mut OutputRef, num_refs: usize);
}

type Spec = (usize, usize, bool, bool, bool);

fn refs_of(specs: &[Spec]) -> Vec<OutputRef> {
    specs
        .iter()
        .map(
            |&(output, job_index, non_interleaved, shares, shares_ni)| OutputRef {
                output: ptr::without_provenance_mut::<c_void>(
                    output.wrapping_add(1).wrapping_mul(16),
                ),
                job_index,
                non_interleaved,
                shares,
                shares_non_interleaved: shares_ni,
            },
        )
        .collect()
}

fn check(specs: &[Spec]) {
    let mut original = refs_of(specs);
    let mut ported = refs_of(specs);
    // SAFETY: each vector holds its own initialised refs, touched by nothing
    // else during the call.
    unsafe {
        oracle_obs_gpu_encode_mark_shared(original.as_mut_ptr(), original.len());
        obs_gpu_encode_mark_shared(ported.as_mut_ptr(), ported.len());
    }
    assert_eq!(original, ported, "refs {specs:?}");
}

#[test]
fn fixed_cases_match_the_original() {
    check(&[]);
    check(&[(0, 0, true, false, false)]);
    check(&[(0, 0, false, false, false), (0, 1, false, false, false)]);
    check(&[(0, 0, true, false, false), (0, 1, true, false, false)]);
    check(&[(0, 0, true, false, false), (0, 0, true, false, false)]);
    check(&[(0, 0, false, false, false), (0, 1, true, false, false)]);
    check(&[(0, 0, true, false, false), (0, 1, false, false, false)]);
    check(&[
        (0, 0, true, false, false),
        (1, 1, false, false, false),
        (2, 2, false, false, false),
        (0, 2, true, false, false),
    ]);
    check(&[(3, 1, false, true, true)]);
}

proptest! {
    #[test]
    fn any_refs_match_the_original(
        specs in prop::collection::vec(
            (0usize..4, 0usize..4, any::<bool>(), any::<bool>(), any::<bool>()),
            0..12,
        )
    ) {
        check(&specs);
    }
}
