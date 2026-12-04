//! Tier 3: the original C `obs_encoder_release()`, `obs_encoder_get_ref()` and
//! `obs_weak_encoder_get_encoder()` against the Rust shims over identical
//! real-header fixtures. Both sides call the same traced destroy and
//! weak-release seams, so the returned encoder, the strong and weak counts,
//! the call order and the untouched encoder must match exactly. Signed count
//! overflow is C undefined behaviour and excluded. A reversed destroy/weak
//! order or a skipped strong release fails this test.

use core::ffi::{c_long, c_void};
use obs_encoder::ffi::refcounts::{
    obs_encoder_get_ref, obs_encoder_release, obs_weak_encoder_get_encoder,
};
use proptest::prelude::*;

type Release = unsafe extern "C" fn(*mut c_void);
type GetRef = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type GetEncoder = unsafe extern "C" fn(*mut c_void) -> *mut c_void;

unsafe extern "C" {
    fn oracle_encoder_refcounts_probe(
        operation: u32,
        refs: c_long,
        weak_refs: c_long,
        null_argument: bool,
        stored_encoder: bool,
        release: Release,
        get_ref: GetRef,
        get_encoder: GetEncoder,
    ) -> bool;
}

fn check(
    operation: u32,
    refs: c_long,
    weak_refs: c_long,
    null_argument: bool,
    stored_encoder: bool,
) {
    // SAFETY: C owns both real-header stack fixtures and installs its own
    // seams; no count overflow and no release without ownership is passed.
    assert!(
        unsafe {
            oracle_encoder_refcounts_probe(
                operation,
                refs,
                weak_refs,
                null_argument,
                stored_encoder,
                obs_encoder_release,
                obs_encoder_get_ref,
                obs_weak_encoder_get_encoder,
            )
        },
        "operation={operation} refs={refs} weak={weak_refs} null={null_argument} stored={stored_encoder}"
    );
}

#[test]
fn characterized_edges_match_c() {
    for operation in 0..=2 {
        for refs in [-2, -1, 0, 1, 2, 7, 1023] {
            for weak_refs in [0, 1, 2, 9] {
                for null_argument in [false, true] {
                    for stored_encoder in [false, true] {
                        check(operation, refs, weak_refs, null_argument, stored_encoder);
                    }
                }
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(128),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn release_and_promotion_match_c(
        operation in 0u32..3,
        refs in -2 as c_long..1000,
        weak_refs in 0 as c_long..1000,
        null_argument in any::<bool>(),
        stored_encoder in any::<bool>(),
    ) {
        check(operation, refs, weak_refs, null_argument, stored_encoder);
    }
}
