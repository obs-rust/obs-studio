//! Tier 1 for invert polarity (#7696), the cases of
//! `test/cmocka/test_invert_polarity.c`.

use obs_filters::ffi::obs_filters_invert_polarity;
use obs_filters::polarity::invert;

#[test]
fn every_sample_changes_its_sign() {
    let mut left = [1.0f32, -0.25, 0.0, -0.0, f32::INFINITY];
    let mut right = [0.5f32; 5];
    invert(&mut [Some(&mut left), Some(&mut right)]);
    let expected = [-1.0f32, 0.25, -0.0, 0.0, f32::NEG_INFINITY];
    assert_eq!(left.map(f32::to_bits), expected.map(f32::to_bits));
    assert_eq!(right, [-0.5; 5]);
}

/// The gain filter skips a missing plane, this filter stops at it.
#[test]
fn a_missing_plane_ends_the_loop() {
    let mut first = [1.0f32; 3];
    let mut third = [1.0f32; 3];
    invert(&mut [Some(&mut first), None, Some(&mut third)]);
    assert_eq!((first, third), ([-1.0; 3], [1.0; 3]));
}

#[test]
fn ffi_ignores_null_planes() {
    // SAFETY: a NULL plane array is allowed.
    unsafe { obs_filters_invert_polarity(core::ptr::null(), 4) };
}
