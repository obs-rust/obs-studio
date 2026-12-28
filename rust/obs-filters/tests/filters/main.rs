//! Tier 1 for `obs-filters` (Phase 7 pilot, #7368): the gain sample loop.
//!
//! The gain cases mirror the gain section of the unchanged
//! `test/cmocka/test_filters_dsp_parity.c` (unity, 0.25 and 2.5 over six
//! planes with plane 3 missing), plus the edges that test leaves out.

mod expander;
mod limiter;
mod noise_gate;
mod noise_suppress;
mod parity;
mod polarity;

use obs_filters::MAX_AV_PLANES;
use obs_filters::ffi::obs_filters_gain_apply;
use obs_filters::gain;

const FRAMES: usize = 512;

/// The cmocka test's `fill_signal`: a deterministic signal in `[lo, hi)`.
fn signal(seed: u32, len: usize) -> Vec<f32> {
    let mut state = seed.wrapping_mul(2_654_435_761).wrapping_add(1);
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            0.1 + 0.7 * ((state >> 8) as f32 / (1u32 << 24) as f32)
        })
        .collect()
}

fn same_bits(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits())
}

#[test]
fn gain_multiplies_every_present_plane_and_skips_a_missing_one() {
    for (seed, multiple) in [1.0f32, 0.25, 2.5].into_iter().enumerate() {
        let original: Vec<Vec<f32>> = (0..6)
            .map(|c| signal((seed * 6 + c) as u32, FRAMES))
            .collect();
        let mut buffers = original.clone();
        let mut planes: Vec<Option<&mut [f32]>> = buffers
            .iter_mut()
            .enumerate()
            .map(|(c, b)| (c != 3).then_some(b.as_mut_slice()))
            .collect();
        gain::apply(&mut planes, multiple);
        for (c, (after, before)) in buffers.iter().zip(&original).enumerate() {
            let expected: Vec<f32> = if c == 3 {
                before.clone()
            } else {
                before.iter().map(|s| s * multiple).collect()
            };
            assert!(
                same_bits(after, &expected),
                "multiple {multiple}, plane {c}"
            );
        }
    }
}

#[test]
fn unity_gain_leaves_signalling_nan_bits_alone() {
    let snan = f32::from_bits(0x7f80_0001);
    let mut buffer = [snan, -0.0, f32::INFINITY];
    let before = buffer;
    gain::apply(&mut [Some(&mut buffer[..])], 1.0);
    assert!(same_bits(&buffer, &before));
}

#[test]
fn non_unity_gain_is_one_multiply_per_sample() {
    let mut buffer = [
        1.0f32,
        -0.0,
        f32::INFINITY,
        f32::MIN_POSITIVE / 4.0,
        f32::MAX,
    ];
    let expected: Vec<f32> = buffer.iter().map(|s| s * -2.0).collect();
    gain::apply(&mut [Some(&mut buffer[..])], -2.0);
    assert!(same_bits(&buffer, &expected));

    let mut buffer = [1.0f32, 0.0];
    gain::apply(&mut [Some(&mut buffer[..])], f32::NAN);
    assert!(buffer.iter().all(|s| s.is_nan()));
}

#[test]
fn ffi_reads_only_the_first_channels_planes() {
    let mut a = vec![1.0f32; 4];
    let mut b = vec![1.0f32; 4];
    let mut data: [*mut u8; MAX_AV_PLANES] = [core::ptr::null_mut(); MAX_AV_PLANES];
    data[0] = a.as_mut_ptr().cast();
    data[2] = b.as_mut_ptr().cast();
    // SAFETY: `data` holds MAX_AV_PLANES pointers; planes 0 and 2 own 4 floats.
    unsafe { obs_filters_gain_apply(data.as_ptr(), 2, 4, 3.0) };
    assert_eq!(a, [3.0; 4]);
    assert_eq!(b, [1.0; 4], "plane 2 is past `channels`");
    // SAFETY: as above; `channels` past MAX_AV_PLANES stops at the array.
    unsafe { obs_filters_gain_apply(data.as_ptr(), 64, 4, 2.0) };
    assert_eq!(a, [6.0; 4]);
    assert_eq!(b, [2.0; 4]);
    // SAFETY: a NULL plane array and zero frames touch nothing.
    unsafe {
        obs_filters_gain_apply(core::ptr::null(), 2, 4, 2.0);
        obs_filters_gain_apply(data.as_ptr(), 2, 0, 2.0);
    }
    assert_eq!(a, [6.0; 4]);
}
