//! Tier 3: the verbatim C `obs_sceneitem_release` (with its static
//! `obs_sceneitem_destroy`) against the Rust export, on byte copies of
//! real-header items, through the production adapter and the same recording
//! stand-ins for every libobs call the destroy makes. The call logs (each
//! call with its argument, item addresses as offsets), the items' bytes and
//! the counts are compared. No intentional differences.
use core::ffi::{c_long, c_void};
use obs_scene::ffi::item_release::obs_sceneitem_release as release;
use proptest::prelude::*;

type Operation = unsafe extern "C" fn(*mut c_void);
unsafe extern "C" {
    fn oracle_sceneitem_release_probe(
        initial: c_long,
        fill: u8,
        fields: u32,
        rust: Operation,
    ) -> u32;
    fn oracle_sceneitem_release_null(rust: Operation) -> u32;
    fn oracle_sceneitem_release_new(initial: c_long) -> *mut c_void;
    fn oracle_sceneitem_release_frees() -> c_long;
    fn oracle_sceneitem_release_count(item: *const c_void) -> c_long;
    fn oracle_sceneitem_release_free(item: *mut c_void);
    fn oracle_sceneitem_release_original(item: *mut c_void);
    fn oracle_sceneitem_release_standin_is_static(n: u32) -> bool;
}

/// `fields` as the oracle's: texrender, show and hide transitions, source,
/// private settings and audio actions set (bits 0 to 5).
fn check(initial: c_long, fill: u8, fields: u32) {
    // SAFETY: C owns complete native items for both calls; nothing the
    // destroy reaches is dereferenced or freed by the recorders.
    let result = unsafe { oracle_sceneitem_release_probe(initial, fill, fields, release) };
    assert_eq!(
        result, 0,
        "initial={initial}, fill={fill:#x}, fields={fields:#08b}"
    );
}

/// The stand-ins the probe stores in items point into static storage, never
/// at fixed low addresses a heap item could cover (Wine, #6129).
#[test]
fn standins_are_static_storage() {
    for n in 1..=6 {
        // SAFETY: compares addresses only.
        assert!(
            unsafe { oracle_sceneitem_release_standin_is_static(n) },
            "n={n}"
        );
    }
}

#[test]
fn null_is_untouched() {
    // SAFETY: both releases get NULL, which both accept.
    assert_eq!(unsafe { oracle_sceneitem_release_null(release) }, 0);
}

/// Every count edge (only 1 destroys) on every combination of set fields.
#[test]
fn characterized_counts_and_every_field_combination() {
    for initial in [c_long::MIN + 1, -5, -1, 0, 1, 2, 3, 42, c_long::MAX] {
        for fields in 0..64 {
            for fill in [0x00, 0xa5, 0xff] {
                check(initial, fill, fields);
            }
        }
    }
}

/// Concurrent releases of one item: exactly one of them destroys it, after
/// every other has decremented.
#[test]
fn concurrent_releases_destroy_once() {
    const THREADS: usize = 4;
    const CALLS: usize = 500;
    for original in [false, true] {
        let refs = c_long::try_from(THREADS * CALLS).unwrap();
        // SAFETY: C allocates a zeroed real-header item, freed below.
        let item = unsafe { oracle_sceneitem_release_new(refs) };
        assert!(!item.is_null());
        // SAFETY: reads a counter.
        let before = unsafe { oracle_sceneitem_release_frees() };
        let shared = item as usize;
        std::thread::scope(|scope| {
            for _ in 0..THREADS {
                scope.spawn(move || {
                    for _ in 0..CALLS {
                        let item = shared as *mut c_void;
                        // SAFETY: the item stays allocated until every thread
                        // joins: the recorders never free it.
                        unsafe {
                            if original {
                                oracle_sceneitem_release_original(item);
                            } else {
                                release(item);
                            }
                        }
                    }
                });
            }
        });
        // SAFETY: every caller has joined; the item is still allocated.
        let (count, frees) = unsafe {
            (
                oracle_sceneitem_release_count(item),
                oracle_sceneitem_release_frees() - before,
            )
        };
        // SAFETY: allocated by oracle_sceneitem_release_new, freed once.
        unsafe { oracle_sceneitem_release_free(item) };
        assert_eq!(count, 0, "original={original}");
        assert_eq!(frees, 1, "original={original}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(256), failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn arbitrary_items_match_c(
        initial in prop_oneof![-3 as c_long..=4, (c_long::MIN + 1)..=c_long::MAX],
        fill in any::<u8>(),
        fields in 0u32..64,
    ) {
        check(initial, fill, fields);
    }
}
