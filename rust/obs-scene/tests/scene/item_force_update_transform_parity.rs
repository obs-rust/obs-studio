//! Tier 3: complete real-header C items, the verbatim original and the real
//! production adapter, with update_item_transform() as a shared recorder.
//! Every step compares the whole item and the rebuild calls. No intentional
//! differences.
use core::ffi::{c_long, c_void};
use obs_scene::ffi::item_force_update_transform::obs_sceneitem_force_update_transform as force;
use proptest::prelude::*;

type Operation = unsafe extern "C" fn(*mut c_void);
unsafe extern "C" {
    fn oracle_scene_item_force_update_probe(
        defer: c_long,
        flags: u32,
        ops: *const u8,
        count: usize,
        rust: Operation,
    ) -> u32;
}

fn check(defer: c_long, flags: u32, ops: &[u8]) {
    // SAFETY: ops is a live slice of `count` bytes for the call.
    let step = unsafe {
        oracle_scene_item_force_update_probe(defer, flags, ops.as_ptr(), ops.len(), force)
    };
    assert_eq!(step, 0, "defer={defer}, flags={flags}, ops={ops:?}");
}

#[test]
fn clean_dirty_deferred_redirtied_and_null_items() {
    for defer in [c_long::MIN, -1, 0, 1, 2, c_long::MAX] {
        for flags in 0..8 {
            for ops in [
                &[0, 0, 0][..],
                &[1, 0, 0],
                &[0, 1, 0, 3, 0, 0],
                &[2, 1, 2, 0],
                &[],
            ] {
                check(defer, flags, ops);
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
    fn operation_traces_match_c(defer in -3 as c_long..3, flags in 0u32..8,
        ops in prop::collection::vec(0u8..4, 0..=32)) {
        check(defer, flags, &ops);
    }
}
