//! Tier 3: complete real-header C items, the verbatim original and the real
//! production adapter, with every operation it makes as a shared recorder.
//! Each step compares the result, the ordered operation log (with the item's
//! user_visible and active_refs at each operation), the whole item and the
//! queued audio actions. Intentional difference:
//! an item that leaves its scene during the call gets no active child and no
//! signal (#7738); that is in test/cmocka/test_scene_item_lifetimes.c.
use core::ffi::{c_long, c_void};
use obs_scene::ffi::item_set_visible::obs_sceneitem_set_visible as set_visible;
use proptest::prelude::*;
use std::sync::Mutex;

/// The recorders share one current side, so probes run one at a time.
static PROBE: Mutex<()> = Mutex::new(());

type Setter = unsafe extern "C" fn(*mut c_void, bool) -> bool;
unsafe extern "C" {
    fn oracle_scene_item_set_visible_probe(
        flags: u32,
        refs: c_long,
        children: u32,
        requests: *const u8,
        count: usize,
        rust: Setter,
    ) -> u32;
}

fn check(flags: u32, refs: c_long, children: u32, requests: &[u8]) {
    let _probe = PROBE.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: requests is a live slice of `count` bytes for the call.
    let step = unsafe {
        oracle_scene_item_set_visible_probe(
            flags,
            refs,
            children,
            requests.as_ptr(),
            requests.len(),
            set_visible,
        )
    };
    assert_eq!(
        step, 0,
        "flags={flags:#x}, refs={refs}, children={children:#x}, requests={requests:?}"
    );
}

#[test]
fn every_flag_combination_shows_hides_and_null() {
    for flags in 0..32 {
        for refs in [-1, 0, 1, 2] {
            for children in [0, 0b1_0101, 0b1_1110, 0b0_0011] {
                for requests in [&[1, 0, 1][..], &[0, 1, 1, 0, 0], &[3, 2, 1, 2, 0], &[]] {
                    check(flags, refs, children, requests);
                }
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
    fn request_traces_match_c(flags in 0u32..32, refs in -2 as c_long..3,
        children in 0u32..32, requests in prop::collection::vec(0u8..4, 0..=16)) {
        check(flags, refs, children, &requests);
    }
}
