//! The small functions the filters share, as the C has them: one copy per
//! filter there, or `libobs/media-io/audio-math.h`.

/// `mul_to_db` in `libobs/media-io/audio-math.h`.
pub(crate) fn mul_to_db(mul: f32) -> f32 {
    if mul == 0.0 {
        f32::NEG_INFINITY
    } else {
        20.0 * mul.log10()
    }
}

/// `db_to_mul` in `libobs/media-io/audio-math.h`.
pub(crate) fn db_to_mul(db: f32) -> f32 {
    if db.is_finite() {
        10.0f32.powf(db / 20.0)
    } else {
        0.0
    }
}

/// `limiter_maxf`, `noise_gate_maxf` and `expander_maxf`: `b` when either is
/// NaN, unlike [`f32::max`]. It vectorizes.
pub(crate) fn max_or_second(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

/// `noise_gate_minf` and `expander_minf`.
pub(crate) fn min_or_second(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

/// `noise_gate_chunk_all_finite` and `expander_chunk_all_finite`: without a
/// branch per sample, so it vectorizes.
pub(crate) fn all_finite(samples: &[f32]) -> bool {
    let largest = samples.iter().fold(0, |largest: u32, sample| {
        largest.max(sample.abs().to_bits())
    });
    largest < f32::INFINITY.to_bits()
}
