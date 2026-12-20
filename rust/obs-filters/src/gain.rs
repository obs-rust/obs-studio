//! The gain filter's sample loop (`gain_filter_audio` in
//! `plugins/obs-filters/gain-filter.c.h`).

/// Multiply every sample of every present plane by `multiple`.
///
/// A unity gain leaves the planes untouched, so a signalling NaN keeps its
/// bits, as in the C. A missing plane (`None`, a NULL pointer in C) is
/// skipped and the planes after it are still processed.
pub fn apply(planes: &mut [Option<&mut [f32]>], multiple: f32) {
    // RED stub (#7368): the loop lands in the GREEN commit.
    let _ = (planes, multiple);
}
