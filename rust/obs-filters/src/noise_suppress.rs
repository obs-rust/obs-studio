//! The sample loops of the noise suppression (`process_speexdsp` and
//! `process_rnnoise` in `plugins/obs-filters/noise-suppress-filter.c.h`).
//! Speex, RNNoise, the resampler and the queues around them stay C.

/// `src` as 16 bit samples for Speex, limited to -1..=1. NaN becomes 0.
pub fn to_i16(src: &[f32], dst: &mut [i16]) {
    /// 1.5 * 2^23: the low bits of a float this large count whole numbers, also
    /// below 0.
    const WHOLE: f32 = 12_582_912.0;
    for (out, &sample) in dst.iter_mut().zip(src) {
        let sample = if sample.is_nan() { 0.0 } else { sample };
        let value = sample.clamp(-1.0, 1.0) * f32::from(i16::MAX);
        // `value as i16` does the same, but it checks the range of every
        // sample, which the limit above has made sure of already. This rounds
        // to the nearest whole number, and then goes back towards 0.
        let shifted = value + WHOLE;
        let nearest = shifted - WHOLE;
        let above = i16::from(value > 0.0) & i16::from(nearest > value);
        let below = i16::from(value < 0.0) & i16::from(nearest < value);
        *out = (shifted.to_bits() as i16)
            .wrapping_sub(above)
            .wrapping_add(below);
    }
}

/// 16 bit samples from Speex as floats.
pub fn from_i16(src: &[i16], dst: &mut [f32]) {
    for (out, &sample) in dst.iter_mut().zip(src) {
        *out = f32::from(sample) / 32768.0;
    }
}

/// The last samples of `src` times `scale`, as many as `dst` holds. If `src`
/// is shorter, `dst` starts with zeros: a resampler gives fewer samples at
/// first.
pub fn copy_last(src: &[f32], dst: &mut [f32], scale: f32) {
    let missing = dst.len().saturating_sub(src.len());
    let extra = src.len().saturating_sub(dst.len());
    let (silence, copied) = dst.split_at_mut(missing);
    silence.fill(0.0);
    for (out, &sample) in copied.iter_mut().zip(&src[extra..]) {
        *out = sample * scale;
    }
}
