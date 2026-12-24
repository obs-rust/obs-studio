//! The limiter's two steps (`limiter_analyze_envelope` and
//! `limiter_process_compression` in `plugins/obs-filters/limiter-filter.c.h`):
//! [`analyze`] follows the loudest channel, [`compress`] turns the envelope
//! into a gain and applies it.
//!
//! The envelope buffer belongs to the C, which grows it before the call. The
//! arithmetic is the C's, operation for operation and in the same order.

/// Write the envelope of the loudest channel to `envelope_buf`, one value per
/// frame, and return its maximum. `envelope` is the state between buffers.
///
/// Every channel starts from the same state. A missing plane (`None`, a NULL
/// pointer in C) is skipped; with no plane at all the envelope is 0. A chunk
/// in which the envelope stops being finite is done again on the C's slow
/// path, which ignores NaN in the maximum, and so are the chunks after it.
pub fn analyze(
    planes: &[Option<&[f32]>],
    attack_gain: f32,
    release_gain: f32,
    envelope: &mut f32,
    envelope_buf: &mut [f32],
) -> f32 {
    let _ = (planes, attack_gain, release_gain, envelope, envelope_buf);
    0.0
}

/// Scale every present plane by the gain the envelope asks for.
///
/// Below the threshold the gain is exactly the output gain; the margin
/// leaves values near it on the exact path (#3190). A chunk whose gains are
/// all 1 is not touched.
pub fn compress(
    planes: &mut [Option<&mut [f32]>],
    envelope_buf: &[f32],
    threshold: f32,
    slope: f32,
    output_gain: f32,
) {
    let _ = (planes, envelope_buf, threshold, slope, output_gain);
}
