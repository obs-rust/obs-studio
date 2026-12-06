//! Tier 3: the original C `obs_output_release()` and `obs_output_get_ref()`
//! against the Rust exports over identical real-header fixtures. Both sides
//! call the same traced `obs_output_destroy()` and `obs_weak_output_release()`
//! seams and the real `obs_weak_output_get_output()`, so the returned output,
//! the strong and weak counts, the destroy and weak-release calls, their order
//! and the untouched output must match exactly. Signed count overflow is C
//! undefined behaviour and excluded. Three planted mutants of the original
//! (reversed order, skipped weak release, skipped promotion) must differ.

use core::ffi::{c_long, c_void};
use obs_output::ffi::output_strong_ref::{obs_output_get_ref, obs_output_release};
use proptest::prelude::*;

type Release = unsafe extern "C" fn(*mut c_void);
type GetRef = unsafe extern "C" fn(*mut c_void) -> *mut c_void;

unsafe extern "C" {
    fn oracle_output_strong_ref_probe(
        operation: u32,
        mutant: u32,
        refs: c_long,
        weak_refs: c_long,
        null_argument: bool,
        release: Release,
        get_ref: GetRef,
    ) -> bool;
}

fn probe(operation: u32, mutant: u32, refs: c_long, weak_refs: c_long, null: bool) -> bool {
    // SAFETY: C owns both real-header stack fixtures and installs its own
    // seams; no count overflow and no release without ownership is passed.
    unsafe {
        oracle_output_strong_ref_probe(
            operation,
            mutant,
            refs,
            weak_refs,
            null,
            obs_output_release,
            obs_output_get_ref,
        )
    }
}

#[test]
fn characterized_edges_match_c() {
    for operation in 0..=1 {
        for refs in [-3, -2, -1, 0, 1, 2, 7, 1023] {
            // A release takes a strong owner the caller holds.
            if operation == 0 && refs < 0 {
                continue;
            }
            for weak_refs in [0, 1, 2, 9] {
                for null in [false, true] {
                    assert!(
                        probe(operation, 0, refs, weak_refs, null),
                        "operation={operation} refs={refs} weak={weak_refs} null={null}"
                    );
                }
            }
        }
    }
}

#[test]
fn planted_mutants_are_caught() {
    // Reversed destroy/weak order and a skipped weak release show on the
    // final release; returning the stored output unpromoted shows on any
    // live promotion and on an expired one.
    assert!(!probe(0, 1, 0, 1, false));
    assert!(!probe(0, 2, 0, 1, false));
    assert!(!probe(1, 3, 0, 1, false));
    assert!(!probe(1, 3, -1, 1, false));
    // The mutants agree where they do not change the path taken.
    assert!(probe(0, 1, 3, 1, false));
    assert!(probe(1, 3, 0, 1, true));
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(128),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn release_and_promotion_match_c(
        operation in 0u32..2,
        refs in 0 as c_long..1000,
        promote_expired in -3 as c_long..0,
        expired in any::<bool>(),
        weak_refs in 0 as c_long..1000,
        null in any::<bool>(),
    ) {
        let refs = if operation == 1 && expired { promote_expired } else { refs };
        prop_assert!(probe(operation, 0, refs, weak_refs, null));
    }
}
