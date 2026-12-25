//! The sample loops of the noise suppression (`process_speexdsp` and
//! `process_rnnoise` in `plugins/obs-filters/noise-suppress-filter.c.h`).
//! Speex, RNNoise, the resampler and the queues around them stay C.

/// `src` as 16 bit samples for Speex, limited to -1..=1. NaN becomes 0.
pub fn to_i16(src: &[f32], dst: &mut [i16]) {
    let _ = (src, dst);
    todo!("port the conversion to 16 bit (#7696)")
}

/// 16 bit samples from Speex as floats.
pub fn from_i16(src: &[i16], dst: &mut [f32]) {
    let _ = (src, dst);
    todo!("port the conversion from 16 bit (#7696)")
}

/// The last samples of `src` times `scale`, as many as `dst` holds. If `src`
/// is shorter, `dst` starts with zeros: a resampler gives fewer samples at
/// first.
pub fn copy_last(src: &[f32], dst: &mut [f32], scale: f32) {
    let _ = (src, dst, scale);
    todo!("port the copies around RNNoise (#7696)")
}
