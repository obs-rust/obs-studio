//! Tier 1 for the sample loops of the noise suppression (#7696).

use obs_filters::ffi::{
    obs_filters_noise_suppress_copy_last, obs_filters_noise_suppress_from_i16,
    obs_filters_noise_suppress_to_i16,
};
use obs_filters::noise_suppress::{copy_last, from_i16, to_i16};

#[test]
fn samples_to_16_bit_are_limited_and_cut() {
    let src = [
        0.0f32,
        1.0,
        -1.0,
        7.5,
        f32::NEG_INFINITY,
        0.5,
        -0.5,
        f32::NAN,
    ];
    let mut dst = [99i16; 8];
    to_i16(&src, &mut dst);
    // 0.5 * 32767 is 16383.5: cut, not rounded.
    assert_eq!(dst, [0, 32767, -32767, 32767, -32767, 16383, -16383, 0]);
}

#[test]
fn samples_from_16_bit_have_a_range_of_one() {
    let mut dst = [9.0f32; 4];
    from_i16(&[0, 16384, i16::MIN, i16::MAX], &mut dst);
    assert_eq!(dst, [0.0, 0.5, -1.0, 32767.0 / 32768.0]);
}

#[test]
fn the_last_samples_are_copied_and_scaled() {
    let src = [1.0f32, 2.0, 3.0, 4.0];
    let mut same = [0.0f32; 4];
    copy_last(&src, &mut same, 2.0);
    assert_eq!(same, [2.0, 4.0, 6.0, 8.0]);
    let mut shorter = [0.0f32; 2];
    copy_last(&src, &mut shorter, 2.0);
    assert_eq!(shorter, [6.0, 8.0]);
}

#[test]
fn a_short_source_leaves_zeros_in_front() {
    let mut dst = [9.0f32; 5];
    copy_last(&[1.0, 2.0], &mut dst, 0.5);
    assert_eq!(dst, [0.0, 0.0, 0.0, 0.5, 1.0]);
    copy_last(&[], &mut dst, 0.5);
    assert_eq!(dst, [0.0; 5]);
}

#[test]
fn null_arguments_are_no_samples() {
    let (mut float, mut int) = ([9.0f32; 2], [9i16; 2]);
    let (no_float, no_int) = (core::ptr::null_mut::<f32>(), core::ptr::null_mut::<i16>());
    // SAFETY: every pointer is NULL or valid for 2 samples.
    unsafe {
        obs_filters_noise_suppress_to_i16(no_float, int.as_mut_ptr(), 2);
        obs_filters_noise_suppress_to_i16(float.as_ptr(), no_int, 2);
        obs_filters_noise_suppress_from_i16(no_int, float.as_mut_ptr(), 2);
        obs_filters_noise_suppress_from_i16(int.as_ptr(), no_float, 2);
        obs_filters_noise_suppress_copy_last(float.as_ptr(), 2, no_float, 2, 1.0);
        assert_eq!((float, int), ([9.0; 2], [9; 2]));
        obs_filters_noise_suppress_copy_last(no_float, 2, float.as_mut_ptr(), 2, 1.0);
    }
    assert_eq!(float, [0.0; 2]);
}
