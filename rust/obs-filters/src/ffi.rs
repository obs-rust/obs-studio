//! The C ABI the filters of `plugins/obs-filters` call in the hybrid build
//! (`plugins/obs-filters/filters-dsp.h`).

use crate::{MAX_AV_PLANES, expander, gain, limiter, noise_gate, noise_suppress, polarity};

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

/// `void obs_filters_noise_gate_apply(uint8_t *const data[MAX_AV_PLANES],
/// size_t channels, uint32_t frames,
/// const struct obs_filters_noise_gate_params *params,
/// struct obs_filters_noise_gate_state *state)`.
///
/// With no channels, no frames or a NULL argument it changes nothing.
///
/// # Safety
///
/// `data` as for [`obs_filters_gain_apply`]. `params` is NULL or valid for a
/// read, `state` is NULL or valid for a read and a write, and neither overlaps
/// a plane.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_filters_noise_gate_apply(
    data: *const *mut u8,
    channels: usize,
    frames: u32,
    params: *const noise_gate::Params,
    state: *mut noise_gate::State,
) {
    if data.is_null() || params.is_null() || state.is_null() || channels == 0 || frames == 0 {
        return;
    }
    // SAFETY: this function's own contract.
    let mut planes = unsafe { planes_mut(data, channels, frames as usize) };
    // SAFETY: not NULL, and the caller guarantees both are valid and that
    // nothing else accesses the state.
    let (params, state) = unsafe { (&*params, &mut *state) };
    noise_gate::apply(&mut planes, params, state);
}

/// `void obs_filters_expander_apply(uint8_t *const data[MAX_AV_PLANES],
/// size_t channels, uint32_t frames,
/// const struct obs_filters_expander_params *params, float *runave,
/// float *envelope, float *gain_db)`.
///
/// With no frames or a NULL argument it changes nothing. A NULL plane keeps
/// its state.
///
/// # Safety
///
/// `data` as for [`obs_filters_gain_apply`]. `params` is NULL or valid for a
/// read. `runave`, `envelope` and `gain_db` are each NULL or point to one
/// float for each of the first `channels` planes (at most [`MAX_AV_PLANES`]).
/// They overlap neither each other nor a plane, and nothing else accesses
/// them during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_filters_expander_apply(
    data: *const *mut u8,
    channels: usize,
    frames: u32,
    params: *const expander::Params,
    runave: *mut f32,
    envelope: *mut f32,
    gain_db: *mut f32,
) {
    if data.is_null()
        || params.is_null()
        || runave.is_null()
        || envelope.is_null()
        || gain_db.is_null()
        || frames == 0
    {
        return;
    }
    // SAFETY: this function's own contract.
    let mut planes = unsafe { planes_mut(data, channels, frames as usize) };
    // SAFETY: not NULL, and the caller guarantees it is valid.
    let params = unsafe { &*params };
    for (channel, plane) in planes.iter_mut().enumerate() {
        let Some(plane) = plane else { continue };
        // SAFETY: not NULL, `planes_mut` gives a plane only below `channels`,
        // and the caller guarantees an exclusive float for each of those.
        let state = unsafe {
            expander::State {
                runave: &mut *runave.add(channel),
                envelope: &mut *envelope.add(channel),
                gain_db: &mut *gain_db.add(channel),
            }
        };
        expander::apply(plane, params, state);
    }
}

/// `float obs_filters_expander_sample(float *sample, float envelope,
/// float prev_gain, const struct obs_filters_expander_params *params)`.
///
/// With a NULL argument it changes nothing and returns `prev_gain`.
///
/// # Safety
///
/// `sample` is NULL or valid for a read and a write that nothing else does
/// during the call. `params` is NULL or valid for a read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_filters_expander_sample(
    sample: *mut f32,
    envelope: f32,
    prev_gain: f32,
    params: *const expander::Params,
) -> f32 {
    if sample.is_null() || params.is_null() {
        return prev_gain;
    }
    // SAFETY: not NULL, and the caller guarantees both are valid.
    let (sample, params) = unsafe { (&mut *sample, &*params) };
    expander::step(sample, envelope, prev_gain, params)
}

/// `void obs_filters_noise_suppress_to_i16(const float *src, int16_t *dst,
/// size_t frames)`.
///
/// A NULL argument does nothing.
///
/// # Safety
///
/// `src` is NULL or points to `frames` floats, `dst` is NULL or points to
/// `frames` writable samples that nothing else accesses during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_filters_noise_suppress_to_i16(
    src: *const f32,
    dst: *mut i16,
    frames: usize,
) {
    if src.is_null() || dst.is_null() {
        return;
    }
    // SAFETY: not NULL, and the caller guarantees `frames` samples in each.
    let (src, dst) = unsafe {
        (
            core::slice::from_raw_parts(src, frames),
            core::slice::from_raw_parts_mut(dst, frames),
        )
    };
    noise_suppress::to_i16(src, dst);
}

/// `void obs_filters_noise_suppress_from_i16(const int16_t *src, float *dst,
/// size_t frames)`.
///
/// A NULL argument does nothing.
///
/// # Safety
///
/// As [`obs_filters_noise_suppress_to_i16`], with the types swapped.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_filters_noise_suppress_from_i16(
    src: *const i16,
    dst: *mut f32,
    frames: usize,
) {
    if src.is_null() || dst.is_null() {
        return;
    }
    // SAFETY: not NULL, and the caller guarantees `frames` samples in each.
    let (src, dst) = unsafe {
        (
            core::slice::from_raw_parts(src, frames),
            core::slice::from_raw_parts_mut(dst, frames),
        )
    };
    noise_suppress::from_i16(src, dst);
}

/// `void obs_filters_noise_suppress_copy_last(const float *src,
/// size_t src_frames, float *dst, size_t dst_frames, float scale)`.
///
/// A NULL `dst` does nothing, a NULL `src` counts as no samples.
///
/// # Safety
///
/// `src` is NULL or points to `src_frames` floats, `dst` is NULL or points to
/// `dst_frames` writable floats that `src` does not overlap and nothing else
/// accesses during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_filters_noise_suppress_copy_last(
    src: *const f32,
    src_frames: usize,
    dst: *mut f32,
    dst_frames: usize,
    scale: f32,
) {
    if dst.is_null() {
        return;
    }
    let src = if src.is_null() {
        &[]
    } else {
        // SAFETY: not NULL, and the caller guarantees `src_frames` floats.
        unsafe { core::slice::from_raw_parts(src, src_frames) }
    };
    // SAFETY: not NULL, and the caller guarantees `dst_frames` exclusive floats.
    let dst = unsafe { core::slice::from_raw_parts_mut(dst, dst_frames) };
    noise_suppress::copy_last(src, dst, scale);
}
