//! C ABI for `libobs/obs-scene-audio-mix.c.h`, the two mix kernels of
//! `scene_audio_render()` in `obs-scene.c`, declared in
//! `libobs/obs-scene-audio-mix.h` without `EXPORT`.
//!
//! `obs-scene.c.h` (still C) keeps the item, mix and channel loops and
//! passes one channel's buffers at a time: the scene's mix channel, the
//! item's channel, its gain buffer, the window's first frame and its length.
//! These cut them to the window and call the safe core; they allocate
//! nothing and call nothing in libobs. Both stay hidden (`rust-hidden.d`).
//!
//! No intentional differences.

use core::slice;

use crate::audio_mix;

/// `void obs_scene_audio_mix_with_buf(float *out, const float *in, const
/// float *buf, size_t pos, size_t count)`.
///
/// # Safety
///
/// As the C: `out` is writable from `pos` for `count` floats, and `input`
/// and `buf` are readable for `count` floats, none of them overlapping
/// `out`'s window. `scene_audio_render()` passes a scene mix channel of
/// `AUDIO_OUTPUT_FRAMES`, the item's channel and its gain buffer, and a
/// window inside the tick.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_audio_mix_with_buf(
    out: *mut f32,
    input: *const f32,
    buf: *const f32,
    pos: usize,
    count: usize,
) {
    if count == 0 {
        return;
    }
    // SAFETY: the caller's contract.
    let (out, input, buf) = unsafe {
        (
            slice::from_raw_parts_mut(out.add(pos), count),
            slice::from_raw_parts(input, count),
            slice::from_raw_parts(buf, count),
        )
    };
    audio_mix::mix_with_buf(out, input, buf);
}

/// `void obs_scene_audio_mix_add(float *out, const float *in, size_t pos,
/// size_t count)`.
///
/// # Safety
///
/// As the C: `out` is writable from `pos` for `count` floats and `input`
/// readable for `count` floats, not overlapping `out`'s window.
/// `scene_audio_render()` passes a scene mix channel of
/// `AUDIO_OUTPUT_FRAMES`, the item's channel and a window inside the tick.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_audio_mix_add(
    out: *mut f32,
    input: *const f32,
    pos: usize,
    count: usize,
) {
    if count == 0 {
        return;
    }
    // SAFETY: the caller's contract.
    let (out, input) = unsafe {
        (
            slice::from_raw_parts_mut(out.add(pos), count),
            slice::from_raw_parts(input, count),
        )
    };
    audio_mix::mix_add(out, input);
}

/// `void obs_scene_audio_mix_planes(float *const *out_planes,
/// const float *const *in_planes, size_t plane_count, const float *buf,
/// size_t pos, size_t count, bool audio_is_duplicated)`.
///
/// # Safety
///
/// When `!audio_is_duplicated && plane_count > 0 && count > 0` and both arrays
/// are non-null, `out_planes` and `in_planes` must hold `plane_count` pointers.
/// Each non-null `out_planes[i]` must be writable from `pos` for `count` floats,
/// distinct from every other `out_planes[j]` and non-overlapping with every
/// `in_planes[j]` and `buf`. Each non-null `in_planes[i]` and non-null `buf`
/// must be readable for `count` floats.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_audio_mix_planes(
    out_planes: *const *mut f32,
    in_planes: *const *const f32,
    plane_count: usize,
    buf: *const f32,
    pos: usize,
    count: usize,
    audio_is_duplicated: bool,
) {
    if audio_is_duplicated
        || plane_count == 0
        || count == 0
        || out_planes.is_null()
        || in_planes.is_null()
    {
        return;
    }
    // SAFETY: caller guarantees arrays have `plane_count` elements.
    let (outs, ins) = unsafe {
        (
            slice::from_raw_parts(out_planes, plane_count),
            slice::from_raw_parts(in_planes, plane_count),
        )
    };
    let planes = outs.iter().zip(ins.iter()).filter_map(|(&o, &inp)| {
        if o.is_null() || inp.is_null() {
            return None;
        }
        // SAFETY: caller guarantees distinct writable `out[pos..pos+count]`
        // and readable `in[..count]` for every non-null plane pair.
        Some(unsafe {
            (
                slice::from_raw_parts_mut(o.add(pos), count),
                slice::from_raw_parts(inp, count),
            )
        })
    });
    if buf.is_null() {
        audio_mix::mix_add_planes_iter(planes);
    } else {
        // SAFETY: `buf` is non-null and readable for `count` floats.
        let gain = unsafe { slice::from_raw_parts(buf, count) };
        audio_mix::mix_with_buf_planes_iter(planes, gain);
    }
}
