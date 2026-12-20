//! Tier 3: the Rust gain loop against the original `gain_filter_audio`
//! (`obs-c-oracle/legacy/obs-filters-gain-filter-audio.h`), through both C
//! ABIs, over the same planes. Bit-exact (every NaN compared as one): both sides
//! do one `f32` multiply per sample, and a unity gain touches nothing.

use obs_filters::MAX_AV_PLANES;
use obs_filters::ffi::obs_filters_gain_apply;
use proptest::prelude::*;

unsafe extern "C" {
    fn oracle_gain_filter_audio(data: *mut *mut u8, channels: usize, frames: u32, multiple: f32);
}

/// Run one side on its own copy of `planes` (`None` is a NULL plane).
fn run(
    planes: &[Option<Vec<f32>>],
    channels: usize,
    frames: usize,
    multiple: f32,
    oracle: bool,
) -> Vec<Option<Vec<u32>>> {
    let mut owned: Vec<Option<Vec<f32>>> = planes.to_vec();
    let mut data: [*mut u8; MAX_AV_PLANES] = [core::ptr::null_mut(); MAX_AV_PLANES];
    for (slot, plane) in data.iter_mut().zip(owned.iter_mut()) {
        if let Some(plane) = plane {
            *slot = plane.as_mut_ptr().cast();
        }
    }
    let frames = u32::try_from(frames).expect("small frame count");
    // SAFETY: every non-NULL plane owns at least `frames` floats and
    // `channels` is at most MAX_AV_PLANES, as the C callback assumes.
    unsafe {
        if oracle {
            oracle_gain_filter_audio(data.as_mut_ptr(), channels, frames, multiple);
        } else {
            obs_filters_gain_apply(data.as_ptr(), channels, frames, multiple);
        }
    }
    owned
        .into_iter()
        .map(|plane| plane.map(|p| p.into_iter().map(canonical_bits).collect()))
        .collect()
}

fn sample() -> impl Strategy<Value = f32> {
    prop_oneof![
        8 => -4.0f32..4.0,
        1 => any::<u32>().prop_map(f32::from_bits),
        1 => prop::sample::select(vec![0.0, -0.0, f32::INFINITY, f32::NEG_INFINITY, f32::NAN, f32::MIN_POSITIVE / 8.0]),
    ]
}

fn multiple() -> impl Strategy<Value = f32> {
    prop_oneof![
        2 => Just(1.0f32),
        6 => 0.0f32..32.0,
        1 => any::<u32>().prop_map(f32::from_bits),
        1 => prop::sample::select(vec![0.0, -0.0, -1.0, f32::INFINITY, f32::NAN]),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn gain_matches_oracle(
        frames in 0usize..64,
        channels in 0usize..=MAX_AV_PLANES,
        present in prop::collection::vec(any::<bool>(), MAX_AV_PLANES),
        samples in prop::collection::vec(sample(), 64 * MAX_AV_PLANES),
        multiple in multiple(),
    ) {
        let planes: Vec<Option<Vec<f32>>> = present
            .iter()
            .zip(samples.chunks(64))
            .map(|(&p, chunk)| p.then(|| chunk.to_vec()))
            .collect();
        let rust = run(&planes, channels, frames, multiple, false);
        let original = run(&planes, channels, frames, multiple, true);
        prop_assert_eq!(rust, original);
    }
}

/// Sample bits with every NaN as one: hosts differ in the payload a NaN
/// operand propagates (MSVC and Wine runs, #7347), not in whether it is NaN.
fn canonical_bits(sample: f32) -> u32 {
    if sample.is_nan() {
        f32::NAN.to_bits()
    } else {
        sample.to_bits()
    }
}
