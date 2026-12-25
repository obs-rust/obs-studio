//! The invert polarity filter's sample loop (`invert_polarity_filter_audio`
//! in `plugins/obs-filters/invert-audio-polarity.c.h`).

/// Multiply every sample by -1, up to the first missing plane.
///
/// Unlike the gain filter, the C stops at the first NULL plane: the planes
/// after it keep their samples.
pub fn invert(planes: &mut [Option<&mut [f32]>]) {
    for plane in planes.iter_mut().map_while(Option::as_mut) {
        for sample in plane.iter_mut() {
            *sample *= -1.0;
        }
    }
}
