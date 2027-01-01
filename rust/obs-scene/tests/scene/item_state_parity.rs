//! Tier 3 (#7704): the Rust owner of a scene item's removed flag, active
//! reference count and user visibility (`obs_scene::ffi::item_state`) against
//! the original C reads and writes of those fields
//! (`rust/obs-c-oracle/oracle/scene_item_state.c`). Each case runs the same
//! steps on three real-layout items: one the original C changes, one with a
//! Rust state and one without (an item a C test built by hand, whose fields
//! are the only store). Every step must return the same value, and the C
//! fields of all three must agree after it: for the item with a state they
//! are its mirror.
use core::ffi::{c_long, c_uint, c_void};
use obs_scene::ffi::item_state;
use proptest::prelude::*;

unsafe extern "C" {
    fn oracle_scene_item_state_new() -> *mut c_void;
    fn oracle_scene_item_state_free(item: *mut c_void);
    fn oracle_scene_item_state_step(item: *mut c_void, op: c_uint, arg: c_long) -> c_long;
    fn oracle_scene_item_state_fields(
        item: *const c_void,
        removed: *mut bool,
        refs: *mut c_long,
        visible: *mut bool,
    );
}

const OPS: c_uint = 8;

/// One step through the Rust owner, numbered as the oracle's.
///
/// # Safety
/// `item` is a live real-layout item.
unsafe fn rust_step(item: *mut c_void, op: c_uint, arg: c_long) -> c_long {
    // SAFETY: the caller's contract.
    unsafe {
        match op {
            0 => c_long::from(item_state::removed(item)),
            1 => {
                item_state::set_removed(item);
                0
            }
            2 => item_state::active_refs(item),
            3 => item_state::add_active_refs(item, 1),
            4 => item_state::add_active_refs(item, -1),
            5 => {
                item_state::set_active_refs(item, c_long::from(arg != 0));
                0
            }
            6 => c_long::from(item_state::user_visible(item)),
            7 => {
                item_state::set_user_visible(item, arg != 0);
                0
            }
            _ => unreachable!(),
        }
    }
}

fn fields(item: *mut c_void) -> (bool, c_long, bool) {
    let (mut removed, mut refs, mut visible) = (false, 0, false);
    // SAFETY: a live item the case made; the out pointers are locals.
    unsafe { oracle_scene_item_state_fields(item, &mut removed, &mut refs, &mut visible) };
    (removed, refs, visible)
}

fn compare(start_refs: c_long, steps: &[(c_uint, c_long)]) {
    // SAFETY: the oracle allocates zeroed real-layout items with the
    // original defaults; the stateful one gets its state before any step and
    // loses it before it is freed, as in libobs.
    unsafe {
        let original = oracle_scene_item_state_new();
        let owned = oracle_scene_item_state_new();
        let bare = oracle_scene_item_state_new();
        item_state::create(owned);
        for item in [original, owned, bare] {
            if item == original {
                oracle_scene_item_state_step(item, 5, 0);
            } else {
                rust_step(item, 5, 0);
            }
        }
        // Start every count at `start_refs` with increments, as the C would.
        for _ in 0..start_refs.unsigned_abs().min(64) {
            let op = if start_refs > 0 { 3 } else { 4 };
            oracle_scene_item_state_step(original, op, 0);
            rust_step(owned, op, 0);
            rust_step(bare, op, 0);
        }
        for (index, &(op, arg)) in steps.iter().enumerate() {
            let expected = oracle_scene_item_state_step(original, op, arg);
            assert_eq!(
                rust_step(owned, op, arg),
                expected,
                "state, step {index} op {op}"
            );
            assert_eq!(
                rust_step(bare, op, arg),
                expected,
                "no state, step {index} op {op}"
            );
            let c = fields(original);
            assert_eq!(fields(owned), c, "mirror, step {index} op {op}");
            assert_eq!(fields(bare), c, "fields, step {index} op {op}");
        }
        item_state::destroy(owned);
        item_state::destroy(bare);
        for item in [original, owned, bare] {
            oracle_scene_item_state_free(item);
        }
    }
}

#[test]
fn a_new_item_matches_the_original_defaults() {
    // SAFETY: as in `compare`.
    unsafe {
        let original = oracle_scene_item_state_new();
        let owned = oracle_scene_item_state_new();
        // A Rust state's defaults over zeroed fields, against the original's.
        oracle_scene_item_state_step(owned, 7, 0);
        oracle_scene_item_state_step(owned, 5, 0);
        item_state::create(owned);
        assert_eq!(fields(owned), fields(original));
        assert_eq!(fields(original), (false, 1, true));
        item_state::destroy(owned);
        oracle_scene_item_state_free(original);
        oracle_scene_item_state_free(owned);
    }
}

#[test]
fn a_fixed_sequence_matches_the_original() {
    compare(
        1,
        &[
            (3, 0),
            (3, 0),
            (2, 0),
            (7, 0),
            (6, 0),
            (4, 0),
            (4, 0),
            (4, 0),
            (4, 0),
            (2, 0),
            (5, 1),
            (1, 0),
            (0, 0),
            (7, 1),
            (6, 0),
            (5, 0),
            (2, 0),
        ],
    );
}

#[test]
fn destroy_frees_the_state_and_clears_the_slot() {
    // SAFETY: as in `compare`.
    unsafe {
        let item = oracle_scene_item_state_new();
        item_state::create(item);
        item_state::set_user_visible(item, false);
        item_state::destroy(item);
        // Without a state the fields are the store again, holding the mirror.
        assert!(!item_state::user_visible(item));
        item_state::set_user_visible(item, true);
        assert_eq!(fields(item), (false, 1, true));
        item_state::destroy(item);
        oracle_scene_item_state_free(item);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(256)))]
    #[test]
    fn random_sequences_match_the_original(
        start_refs in -8 as c_long..8,
        steps in prop::collection::vec((0..OPS, any::<bool>()), 0..48),
    ) {
        let steps: Vec<_> = steps.into_iter().map(|(op, arg)| (op, c_long::from(arg))).collect();
        compare(start_refs, &steps);
    }
}
