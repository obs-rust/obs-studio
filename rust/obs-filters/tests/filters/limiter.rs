//! Tier 1 for the limiter (#7696). The cases mirror the limiter part of the
//! unchanged `test/cmocka/test_filters_dsp_parity.c` and
//! `test_dynamics_threshold.c`, plus the edges they leave out.

use obs_filters::MAX_AV_PLANES;
use obs_filters::ffi::{obs_filters_limiter_analyze, obs_filters_limiter_compress};
use obs_filters::limiter::{analyze, compress};

/// The C's coefficients for 48 kHz: 1 us attack, 60 ms release.
const ATTACK: f32 = 0.0;
const RELEASE: f32 = 0.999_652_8;

#[test]
fn the_envelope_is_the_loudest_channel() {
    let quiet = [0.1f32; 4];
    let loud = [0.0f32, -0.5, 0.25, 0.0];
    let mut envelope = 0.0;
    let mut buffer = [9.0f32; 4];
    let max = analyze(
        &[Some(&quiet), None, Some(&loud)],
        ATTACK,
        0.5,
        &mut envelope,
        &mut buffer,
    );
    assert_eq!(buffer, [0.1, 0.5, 0.375, 0.1875]);
    assert_eq!((max, envelope), (0.5, 0.1875));
}

#[test]
fn the_state_carries_over_to_the_next_buffer() {
    let mut envelope = 0.8;
    let mut buffer = [0.0f32; 2];
    analyze(&[Some(&[0.0; 2])], ATTACK, 0.5, &mut envelope, &mut buffer);
    assert_eq!(buffer, [0.4, 0.2]);
    assert_eq!(envelope, 0.2);
}

#[test]
fn silence_decays_to_zero_and_never_to_a_subnormal() {
    let mut envelope = 1.0;
    let silence = [0.0f32; 1024];
    let mut buffer = [0.0f32; 1024];
    for _ in 0..400 {
        analyze(
            &[Some(&silence)],
            ATTACK,
            RELEASE,
            &mut envelope,
            &mut buffer,
        );
        assert!(!envelope.is_subnormal());
    }
    assert_eq!(envelope, 0.0);
}

#[test]
fn no_plane_gives_an_envelope_of_zero() {
    let mut envelope = 0.7;
    let mut buffer = [0.7f32; 300];
    assert_eq!(
        analyze(&[None, None], ATTACK, RELEASE, &mut envelope, &mut buffer),
        0.0
    );
    assert_eq!(envelope, 0.0);
    assert!(buffer.iter().all(|&value| value == 0.0));
}

/// The NaN stays in its own channel, from its chunk on: the maximum ignores
/// it, and the other channel still counts.
#[test]
fn a_nan_does_not_hide_the_other_channel() {
    let mut broken = [0.25f32; 600];
    broken[300] = f32::NAN;
    let steady = [0.5f32; 600];
    let mut envelope = 0.0;
    let mut buffer = [0.0f32; 600];
    let max = analyze(
        &[Some(&broken), Some(&steady)],
        ATTACK,
        RELEASE,
        &mut envelope,
        &mut buffer,
    );
    assert_eq!((max, envelope), (0.5, 0.5));
    assert!(buffer.iter().all(|&value| value == 0.5));
}

#[test]
fn only_values_over_the_threshold_are_reduced() {
    let envelopes = [0.1f32, 0.5, 1.0, 2.0];
    let mut samples = [1.0f32; 4];
    compress(&mut [Some(&mut samples)], &envelopes, 0.0, 1.0, 1.0);
    assert_eq!(samples[..2], [1.0, 1.0]);
    assert_eq!(samples[2], 1.0, "0 dB at a threshold of 0 dB");
    assert!((samples[3] - 0.5).abs() < 1e-6, "+6 dB is taken back");
}

#[test]
fn the_output_gain_applies_below_the_threshold_too() {
    let mut first = [1.0f32; 600];
    let mut last = [2.0f32; 600];
    compress(
        &mut [Some(&mut first), None, Some(&mut last)],
        &[0.0; 600],
        -6.0,
        1.0,
        0.5,
    );
    assert!(first.iter().all(|&sample| sample == 0.5));
    assert!(last.iter().all(|&sample| sample == 1.0));
}

/// A chunk of 256 frames below the threshold is skipped, not multiplied by 1.
#[test]
fn a_quiet_chunk_keeps_the_bits_of_a_signalling_nan() {
    let snan = f32::from_bits(0x7f80_0001);
    let mut samples = [snan; 257];
    let mut envelopes = [0.0f32; 257];
    envelopes[256] = 1.0;
    compress(&mut [Some(&mut samples)], &envelopes, -6.0, 1.0, 1.0);
    assert!(samples[..256].iter().all(|s| s.to_bits() == snan.to_bits()));
}

#[test]
fn ffi_ignores_null_arguments_and_zero_frames() {
    let mut plane = [0.5f32; 2];
    let mut data: [*mut u8; MAX_AV_PLANES] = [core::ptr::null_mut(); MAX_AV_PLANES];
    data[0] = plane.as_mut_ptr().cast();
    let mut envelope = 0.25f32;
    let mut buffer = [7.0f32; 2];
    let null = core::ptr::null_mut();
    // SAFETY: `data` holds MAX_AV_PLANES pointers, plane 0 and `buffer` own 2
    // floats; every other argument is NULL or a valid float.
    unsafe {
        let run = |data, frames, envelope, buffer| {
            obs_filters_limiter_analyze(data, 1, frames, ATTACK, RELEASE, envelope, buffer)
        };
        assert_eq!(
            run(core::ptr::null(), 2, &raw mut envelope, buffer.as_mut_ptr()),
            0.0
        );
        assert_eq!(run(data.as_ptr(), 2, null, buffer.as_mut_ptr()), 0.0);
        assert_eq!(run(data.as_ptr(), 2, &raw mut envelope, null), 0.0);
        assert_eq!(
            run(data.as_ptr(), 0, &raw mut envelope, buffer.as_mut_ptr()),
            0.0
        );
        obs_filters_limiter_compress(core::ptr::null(), 1, 2, buffer.as_ptr(), -6.0, 1.0, 2.0);
        obs_filters_limiter_compress(data.as_ptr(), 1, 2, null, -6.0, 1.0, 2.0);
        assert_eq!((envelope, buffer), (0.25, [7.0; 2]));
        assert_eq!(
            run(data.as_ptr(), 2, &raw mut envelope, buffer.as_mut_ptr()),
            0.5
        );
    }
    assert_eq!(plane, [0.5; 2]);
    assert_eq!(buffer, [0.5; 2]);
}

/// The compressor at a ratio of 1: any envelope gives the output gain, also
/// one that is not finite.
#[test]
fn a_slope_of_zero_applies_the_output_gain_only() {
    let envelope = [0.0, 0.1, 1.0, 8.0, f32::INFINITY, f32::NAN];
    let mut plane = [0.5f32; 6];
    compress(&mut [Some(&mut plane)], &envelope, -20.0, 0.0, 0.5);
    assert_eq!(plane, [0.25; 6]);
    compress(&mut [Some(&mut plane)], &envelope, -20.0, 0.0, 1.0);
    assert_eq!(plane, [0.25; 6]);
}
