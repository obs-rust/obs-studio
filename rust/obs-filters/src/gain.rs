//! The gain filter's sample loop (`gain_filter_audio` in
//! `plugins/obs-filters/gain-filter.c.h`).

/// Multiply every sample of every present plane by `multiple`.
///
/// A unity gain leaves the planes untouched, so a signalling NaN keeps its
/// bits, as in the C. A missing plane (`None`, a NULL pointer in C) is
/// skipped and the planes after it are still processed.
pub fn apply(planes: &mut [Option<&mut [f32]>], multiple: f32) {
    #[allow(clippy::float_cmp, reason = "the C skips exactly 1.0f")]
    if multiple == 1.0 {
        return;
    }
    for plane in planes.iter_mut().flatten() {
        for sample in plane.iter_mut() {
            *sample *= multiple;
        }
    }
}
