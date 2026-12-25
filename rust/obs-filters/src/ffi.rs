//! The C ABI the filters of `plugins/obs-filters` call in the hybrid build
//! (`plugins/obs-filters/filters-dsp.h`).

use crate::{MAX_AV_PLANES, gain, limiter, polarity};

/// The first `channels` planes of `data` as slices of `frames` floats, `None`
/// for a NULL one.
///
/// # Safety
///
/// `data` points to `MAX_AV_PLANES` plane pointers, and each of the first
/// `channels` that is not NULL points to `frames` writable, aligned `f32`s
/// that nothing else accesses while the slices live.
unsafe fn planes_mut<'a>(
    data: *const *mut u8,
    channels: usize,
    frames: usize,
) -> [Option<&'a mut [f32]>; MAX_AV_PLANES] {
    let mut planes: [Option<&mut [f32]>; MAX_AV_PLANES] = Default::default();
    for (index, plane) in planes.iter_mut().enumerate().take(channels) {
        // SAFETY: `data` holds MAX_AV_PLANES pointers and `index` is below it.
        let pointer = unsafe { *data.add(index) }.cast::<f32>();
        if !pointer.is_null() {
            // SAFETY: the caller guarantees `frames` exclusive, aligned floats.
            *plane = Some(unsafe { core::slice::from_raw_parts_mut(pointer, frames) });
        }
    }
    planes
}

/// `void obs_filters_gain_apply(uint8_t *const data[MAX_AV_PLANES],
/// size_t channels, uint32_t frames, float multiple)`.
///
/// `data` is `struct obs_audio_data::data`; the first `channels` planes
/// (at most [`MAX_AV_PLANES`]) are float planes of `frames` samples or
/// NULL. A NULL `data` does nothing.
///
/// # Safety
///
/// `data` is NULL or points to `MAX_AV_PLANES` plane pointers, and each of
/// the first `channels` that is not NULL points to `frames` writable,
/// aligned `f32`s that nothing else accesses during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_filters_gain_apply(
    data: *const *mut u8,
    channels: usize,
    frames: u32,
    multiple: f32,
) {
    if data.is_null() {
        return;
    }
    // SAFETY: this function's own contract.
    let mut planes = unsafe { planes_mut(data, channels, frames as usize) };
    gain::apply(&mut planes, multiple);
}

/// `void obs_filters_invert_polarity(uint8_t *const data[MAX_AV_PLANES],
/// uint32_t frames)`.
///
/// Stops at the first NULL plane. A NULL `data` does nothing.
///
/// # Safety
///
/// `data` is NULL or points to `MAX_AV_PLANES` plane pointers, and each that
/// is not NULL points to `frames` writable, aligned `f32`s that nothing else
/// accesses during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_filters_invert_polarity(data: *const *mut u8, frames: u32) {
    if data.is_null() {
        return;
    }
    // SAFETY: this function's own contract.
    let mut planes = unsafe { planes_mut(data, MAX_AV_PLANES, frames as usize) };
    polarity::invert(&mut planes);
}

/// `float obs_filters_limiter_analyze(uint8_t *const data[MAX_AV_PLANES],
/// size_t channels, uint32_t frames, float attack_gain, float release_gain,
/// float *envelope, float *envelope_buf)`.
///
/// Writes `frames` values to `envelope_buf` and returns their maximum. With
/// no frames, or a NULL argument, it returns 0 and changes nothing.
///
/// # Safety
///
/// `data` as for [`obs_filters_gain_apply`]. `envelope` is NULL or valid for
/// a read and a write, `envelope_buf` is NULL or points to `frames` writable
/// floats, and neither overlaps a plane.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_filters_limiter_analyze(
    data: *const *mut u8,
    channels: usize,
    frames: u32,
    attack_gain: f32,
    release_gain: f32,
    envelope: *mut f32,
    envelope_buf: *mut f32,
) -> f32 {
    if data.is_null() || envelope.is_null() || envelope_buf.is_null() || frames == 0 {
        return 0.0;
    }
    let frames = frames as usize;
    // SAFETY: this function's own contract.
    let planes = unsafe { planes_mut(data, channels, frames) };
    let planes = planes.each_ref().map(|plane| plane.as_deref());
    // SAFETY: not NULL, and the caller guarantees `frames` exclusive floats.
    let envelope_buf = unsafe { core::slice::from_raw_parts_mut(envelope_buf, frames) };
    // SAFETY: not NULL, and the caller guarantees it is valid and exclusive.
    let envelope = unsafe { &mut *envelope };
    limiter::analyze(&planes, attack_gain, release_gain, envelope, envelope_buf)
}

/// `void obs_filters_limiter_compress(uint8_t *const data[MAX_AV_PLANES],
/// size_t channels, uint32_t frames, const float *envelope_buf,
/// float threshold, float slope, float output_gain)`.
///
/// A NULL `data` or `envelope_buf` does nothing.
///
/// # Safety
///
/// `data` as for [`obs_filters_gain_apply`]. `envelope_buf` is NULL or points
/// to `frames` floats that no plane overlaps.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_filters_limiter_compress(
    data: *const *mut u8,
    channels: usize,
    frames: u32,
    envelope_buf: *const f32,
    threshold: f32,
    slope: f32,
    output_gain: f32,
) {
    if data.is_null() || envelope_buf.is_null() {
        return;
    }
    let frames = frames as usize;
    // SAFETY: this function's own contract.
    let mut planes = unsafe { planes_mut(data, channels, frames) };
    // SAFETY: not NULL, and the caller guarantees `frames` floats.
    let envelope_buf = unsafe { core::slice::from_raw_parts(envelope_buf, frames) };
    limiter::compress(&mut planes, envelope_buf, threshold, slope, output_gain);
}
