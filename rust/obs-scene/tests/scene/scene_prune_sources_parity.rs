//! Tier 3: a real-header C scene, the verbatim original and the real
//! production adapter, with the video mutex, the update walk and the item
//! release as shared recorders. Every lock, walk and release is compared in
//! order with its argument and lock depth. No intentional differences.
use core::ffi::c_void;
use obs_scene::ffi::scene_prune_sources::obs_scene_prune_sources as prune;
use proptest::prelude::*;

type Prune = unsafe extern "C" fn(*mut c_void);
unsafe extern "C" {
    fn oracle_scene_prune_sources_probe(
        first: *const u8,
        first_count: usize,
        second: *const u8,
        second_count: usize,
        reenter: bool,
        rust: Prune,
    ) -> u32;
}

fn check(first: &[u8], second: &[u8], reenter: bool) {
    // SAFETY: both slices are live for the call; the probe reads at most
    // their lengths, each at most 8 indices below 8.
    let step = unsafe {
        oracle_scene_prune_sources_probe(
            first.as_ptr(),
            first.len(),
            second.as_ptr(),
            second.len(),
            reenter,
            prune,
        )
    };
    assert_eq!(
        step, 0,
        "first={first:?}, second={second:?}, reenter={reenter}"
    );
}

#[test]
fn empty_removed_repeated_and_reentered_walks() {
    for first in [
        &[][..],
        &[0],
        &[3, 1, 2],
        &[5, 5],
        &[0, 1, 2, 3, 4, 5, 6, 7],
    ] {
        for second in [&[][..], &[7], &[2, 6]] {
            for reenter in [false, true] {
                check(first, second, reenter);
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(128), failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn walk_traces_match_c(first in prop::collection::vec(0u8..8, 0..=8),
        second in prop::collection::vec(0u8..8, 0..=8), reenter in any::<bool>()) {
        check(&first, &second, reenter);
    }
}
