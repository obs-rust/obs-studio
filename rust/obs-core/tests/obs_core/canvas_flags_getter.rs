//! Tier 1 mirror of test_canvas_flags_getter.c and removal cases for #4079.
use core::sync::atomic::AtomicU32;
use obs_core::canvas_flags_getter::{store_flags, stored_flags, stored_removed};

#[test]
fn removed_matches_canvas_flags_and_rules_callers_characterization() {
    use obs_core::canvas_rules::REMOVED;

    for value in [0, 1, 2, 4, 8, 16, 0x7fff_ffff] {
        let flags = AtomicU32::new(value);
        assert!(!stored_removed(&flags));
        store_flags(&flags, value | REMOVED);
        assert!(stored_removed(&flags));
        assert_eq!(stored_flags(&flags), value | REMOVED);
    }
}

#[test]
fn stored_flags_match_c_characterization() {
    for value in [
        0,
        1,
        2,
        4,
        8,
        16,
        32,
        64,
        128,
        0x8000_0000,
        0xa5a5_a5a5,
        u32::MAX,
    ] {
        let flags = AtomicU32::new(value);
        assert_eq!(stored_flags(&flags), value);
        assert_eq!(flags.into_inner(), value);
    }
}

#[test]
fn every_single_bit_is_retained() {
    for bit in 0..32 {
        let flags = AtomicU32::new(0);
        store_flags(&flags, 1u32 << bit);
        assert_eq!(stored_flags(&flags), 1u32 << bit);
    }
}
