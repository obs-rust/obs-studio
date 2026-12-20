//! The C ABI `plugins/obs-filters/gain-filter.c.h` calls in the hybrid
//! build (`plugins/obs-filters/filters-dsp.h`).

use crate::MAX_AV_PLANES;
use crate::gain;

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
    let frames = frames as usize;
    let mut planes: [Option<&mut [f32]>; MAX_AV_PLANES] = Default::default();
    for (index, plane) in planes.iter_mut().enumerate().take(channels) {
        // SAFETY: `data` holds MAX_AV_PLANES pointers and `index` is below it.
        let pointer = unsafe { *data.add(index) }.cast::<f32>();
        if !pointer.is_null() {
            // SAFETY: the caller guarantees `frames` exclusive, aligned floats.
            *plane = Some(unsafe { core::slice::from_raw_parts_mut(pointer, frames) });
        }
    }
    gain::apply(&mut planes, multiple);
}
