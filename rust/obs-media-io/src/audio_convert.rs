//! Safe, portable audio sample-format conversion and interleave/deinterleave
//! kernels for same-rate, same-speaker-layout resamplers (#6571).
//!
//! Every conversion here is bit-for-bit identical to FFmpeg's `libswresample`:
//! - `u8 -> f32`: `(x as f32 - 128.0) * (1.0 / 128.0)` (exact IEEE-754)
//! - `i16 -> f32`: `(x as f32) * (1.0 / 32768.0)` (exact IEEE-754 power-of-two scale)
//! - `i32 -> f32`: `(x as f32) * (1.0 / 2147483648.0)` (exact IEEE-754 power-of-two scale)
//! - `f32 <-> f32`, `i16 <-> i16`, `i32 <-> i32`, `u8 <-> u8`: raw bit copy (preserves
//!   `-0.0`, subnormals, `NaN`, and all integer bits).
//!
//! Float-to-integer and cross-width integer conversions stay on `swr_convert`
//! so FFmpeg's rounding, saturation and dithering behavior are preserved.

use crate::audio_io::AudioFormat;

/// Exact IEEE-754 scale for `u8 -> f32` (`1 / 2^7`).
pub const U8_SCALE: f32 = 1.0 / 128.0;
/// Exact IEEE-754 scale for `i16 -> f32` (`1 / 2^15`).
pub const S16_SCALE: f32 = 1.0 / 32768.0;
/// Exact IEEE-754 scale for `i32 -> f32` (`1 / 2^31`).
pub const S32_SCALE: f32 = 1.0 / 2_147_483_648.0;

/// Supported same-rate, same-layout direct conversion kernel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectOp {
    /// Identical sample representation (or mono packed <-> planar of the same type).
    Copy,
    /// Contiguous 1:1 `u8 -> f32` per plane (packed->packed, planar->planar, or mono).
    U8ToFloat,
    /// Contiguous 1:1 `i16 -> f32` per plane (packed->packed, planar->planar, or mono).
    S16ToFloat,
    /// Contiguous 1:1 `i32 -> f32` per plane (packed->packed, planar->planar, or mono).
    S32ToFloat,
    /// Packed `u8` -> planar `f32` (`channels >= 2`).
    U8ToFloatPlanar,
    /// Packed `i16` -> planar `f32` (`channels >= 2`).
    S16ToFloatPlanar,
    /// Packed `i32` -> planar `f32` (`channels >= 2`).
    S32ToFloatPlanar,
    /// Packed `f32` -> planar `f32` (`channels >= 2`, raw 32-bit deinterleave).
    FloatToFloatPlanar,
    /// Planar `u8` -> packed `f32` (`channels >= 2`).
    U8PlanarToFloat,
    /// Planar `i16` -> packed `f32` (`channels >= 2`).
    S16PlanarToFloat,
    /// Planar `i32` -> packed `f32` (`channels >= 2`).
    S32PlanarToFloat,
    /// Planar `f32` -> packed `f32` (`channels >= 2`, raw 32-bit interleave).
    FloatPlanarToFloat,
    /// Packed `u8` -> planar `u8` (`channels >= 2`).
    U8ToU8Planar,
    /// Planar `u8` -> packed `u8` (`channels >= 2`).
    U8PlanarToU8,
    /// Packed `i16` -> planar `i16` (`channels >= 2`).
    S16ToS16Planar,
    /// Planar `i16` -> packed `i16` (`channels >= 2`).
    S16PlanarToS16,
    /// Packed `i32` -> planar `i32` (`channels >= 2`).
    S32ToS32Planar,
    /// Planar `i32` -> packed `i32` (`channels >= 2`).
    S32PlanarToS32,
}

/// Select the direct conversion kernel for a same-rate, same-layout pair,
/// or `None` when the conversion must run through FFmpeg.
pub fn direct_op(src: AudioFormat, dst: AudioFormat, channels: u32) -> Option<DirectOp> {
    if channels == 0 || src == AudioFormat::Unknown || dst == AudioFormat::Unknown {
        return None;
    }
    if src == dst {
        return Some(DirectOp::Copy);
    }
    if channels == 1 {
        return mono_direct_op(src, dst);
    }
    multi_channel_direct_op(src, dst)
}

fn mono_direct_op(src: AudioFormat, dst: AudioFormat) -> Option<DirectOp> {
    use AudioFormat::{
        Bit16, Bit16Planar, Bit32, Bit32Planar, Float, FloatPlanar, U8Bit, U8BitPlanar,
    };
    match (src, dst) {
        (U8Bit, U8BitPlanar)
        | (U8BitPlanar, U8Bit)
        | (Bit16, Bit16Planar)
        | (Bit16Planar, Bit16)
        | (Bit32, Bit32Planar)
        | (Bit32Planar, Bit32)
        | (Float, FloatPlanar)
        | (FloatPlanar, Float) => Some(DirectOp::Copy),
        (U8Bit | U8BitPlanar, Float | FloatPlanar) => Some(DirectOp::U8ToFloat),
        (Bit16 | Bit16Planar, Float | FloatPlanar) => Some(DirectOp::S16ToFloat),
        (Bit32 | Bit32Planar, Float | FloatPlanar) => Some(DirectOp::S32ToFloat),
        _ => None,
    }
}

fn multi_channel_direct_op(src: AudioFormat, dst: AudioFormat) -> Option<DirectOp> {
    use AudioFormat::{
        Bit16, Bit16Planar, Bit32, Bit32Planar, Float, FloatPlanar, U8Bit, U8BitPlanar,
    };
    match (src, dst) {
        (U8Bit, Float) | (U8BitPlanar, FloatPlanar) => Some(DirectOp::U8ToFloat),
        (Bit16, Float) | (Bit16Planar, FloatPlanar) => Some(DirectOp::S16ToFloat),
        (Bit32, Float) | (Bit32Planar, FloatPlanar) => Some(DirectOp::S32ToFloat),
        (U8Bit, FloatPlanar) => Some(DirectOp::U8ToFloatPlanar),
        (Bit16, FloatPlanar) => Some(DirectOp::S16ToFloatPlanar),
        (Bit32, FloatPlanar) => Some(DirectOp::S32ToFloatPlanar),
        (Float, FloatPlanar) => Some(DirectOp::FloatToFloatPlanar),
        (U8BitPlanar, Float) => Some(DirectOp::U8PlanarToFloat),
        (Bit16Planar, Float) => Some(DirectOp::S16PlanarToFloat),
        (Bit32Planar, Float) => Some(DirectOp::S32PlanarToFloat),
        (FloatPlanar, Float) => Some(DirectOp::FloatPlanarToFloat),
        (U8Bit, U8BitPlanar) => Some(DirectOp::U8ToU8Planar),
        (U8BitPlanar, U8Bit) => Some(DirectOp::U8PlanarToU8),
        (Bit16, Bit16Planar) => Some(DirectOp::S16ToS16Planar),
        (Bit16Planar, Bit16) => Some(DirectOp::S16PlanarToS16),
        (Bit32, Bit32Planar) => Some(DirectOp::S32ToS32Planar),
        (Bit32Planar, Bit32) => Some(DirectOp::S32PlanarToS32),
        _ => None,
    }
}

#[inline(always)]
fn u8_to_f32(v: u8) -> f32 {
    (f32::from(v) - 128.0) * U8_SCALE
}

#[inline(always)]
fn s16_to_f32(bytes: [u8; 2]) -> f32 {
    f32::from(i16::from_ne_bytes(bytes)) * S16_SCALE
}

#[inline(always)]
#[allow(clippy::as_conversions)] // i32 -> f32 matches IEEE-754 cvtdq2ps / FFmpeg swr_convert
fn s32_to_f32(bytes: [u8; 4]) -> f32 {
    (i32::from_ne_bytes(bytes) as f32) * S32_SCALE
}

fn u8_to_f32_slice(src: &[u8], dst: &mut [u8]) {
    let (dst_words, _) = dst.as_chunks_mut::<4>();
    for (&v, out) in src.iter().zip(dst_words.iter_mut()) {
        *out = u8_to_f32(v).to_ne_bytes();
    }
}

fn s16_to_f32_slice(src: &[u8], dst: &mut [u8]) {
    let (src_words, _) = src.as_chunks::<2>();
    let (dst_words, _) = dst.as_chunks_mut::<4>();
    for (&s, d) in src_words.iter().zip(dst_words.iter_mut()) {
        *d = s16_to_f32(s).to_ne_bytes();
    }
}

fn s32_to_f32_slice(src: &[u8], dst: &mut [u8]) {
    let (src_words, _) = src.as_chunks::<4>();
    let (dst_words, _) = dst.as_chunks_mut::<4>();
    for (&s, d) in src_words.iter().zip(dst_words.iter_mut()) {
        *d = s32_to_f32(s).to_ne_bytes();
    }
}

fn s16_stereo_to_f32p(src: &[u8], out0: &mut [u8], out1: &mut [u8]) {
    let (pairs, _) = src.as_chunks::<4>();
    let (d0, _) = out0.as_chunks_mut::<4>();
    let (d1, _) = out1.as_chunks_mut::<4>();
    for ((&p, l), r) in pairs.iter().zip(d0.iter_mut()).zip(d1.iter_mut()) {
        *l = s16_to_f32([p[0], p[1]]).to_ne_bytes();
        *r = s16_to_f32([p[2], p[3]]).to_ne_bytes();
    }
}

fn s32_stereo_to_f32p(src: &[u8], out0: &mut [u8], out1: &mut [u8]) {
    let (pairs, _) = src.as_chunks::<8>();
    let (d0, _) = out0.as_chunks_mut::<4>();
    let (d1, _) = out1.as_chunks_mut::<4>();
    for ((&p, l), r) in pairs.iter().zip(d0.iter_mut()).zip(d1.iter_mut()) {
        *l = s32_to_f32([p[0], p[1], p[2], p[3]]).to_ne_bytes();
        *r = s32_to_f32([p[4], p[5], p[6], p[7]]).to_ne_bytes();
    }
}

fn u8_stereo_to_f32p(src: &[u8], out0: &mut [u8], out1: &mut [u8]) {
    let (pairs, _) = src.as_chunks::<2>();
    let (d0, _) = out0.as_chunks_mut::<4>();
    let (d1, _) = out1.as_chunks_mut::<4>();
    for ((&p, l), r) in pairs.iter().zip(d0.iter_mut()).zip(d1.iter_mut()) {
        *l = u8_to_f32(p[0]).to_ne_bytes();
        *r = u8_to_f32(p[1]).to_ne_bytes();
    }
}

fn deinterleave_u32_stereo(src: &[u8], out0: &mut [u8], out1: &mut [u8]) {
    let (pairs, _) = src.as_chunks::<8>();
    let (d0, _) = out0.as_chunks_mut::<4>();
    let (d1, _) = out1.as_chunks_mut::<4>();
    for ((&p, l), r) in pairs.iter().zip(d0.iter_mut()).zip(d1.iter_mut()) {
        *l = [p[0], p[1], p[2], p[3]];
        *r = [p[4], p[5], p[6], p[7]];
    }
}

fn interleave_u32_stereo(in0: &[u8], in1: &[u8], dst: &mut [u8]) {
    let (s0, _) = in0.as_chunks::<4>();
    let (s1, _) = in1.as_chunks::<4>();
    let (pairs, _) = dst.as_chunks_mut::<8>();
    for ((&l, &r), out) in s0.iter().zip(s1.iter()).zip(pairs.iter_mut()) {
        *out = [l[0], l[1], l[2], l[3], r[0], r[1], r[2], r[3]];
    }
}

fn s16_to_f32p_general(src: &[u8], output: &mut [&mut [u8]], channels: usize, frames: usize) {
    let (src_words, _) = src.as_chunks::<2>();
    for (ch, plane) in output.iter_mut().take(channels).enumerate() {
        let (dst_words, _) = plane.as_chunks_mut::<4>();
        for (f, out) in dst_words.iter_mut().take(frames).enumerate() {
            *out = s16_to_f32(src_words[f * channels + ch]).to_ne_bytes();
        }
    }
}

fn s32_to_f32p_general(src: &[u8], output: &mut [&mut [u8]], channels: usize, frames: usize) {
    let (src_words, _) = src.as_chunks::<4>();
    for (ch, plane) in output.iter_mut().take(channels).enumerate() {
        let (dst_words, _) = plane.as_chunks_mut::<4>();
        for (f, out) in dst_words.iter_mut().take(frames).enumerate() {
            *out = s32_to_f32(src_words[f * channels + ch]).to_ne_bytes();
        }
    }
}

fn u8_to_f32p_general(src: &[u8], output: &mut [&mut [u8]], channels: usize, frames: usize) {
    for (ch, plane) in output.iter_mut().take(channels).enumerate() {
        let (dst_words, _) = plane.as_chunks_mut::<4>();
        for (f, out) in dst_words.iter_mut().take(frames).enumerate() {
            *out = u8_to_f32(src[f * channels + ch]).to_ne_bytes();
        }
    }
}

fn deinterleave_u32_general(src: &[u8], output: &mut [&mut [u8]], channels: usize, frames: usize) {
    let (src_words, _) = src.as_chunks::<4>();
    for (ch, plane) in output.iter_mut().take(channels).enumerate() {
        let (dst_words, _) = plane.as_chunks_mut::<4>();
        for (f, out) in dst_words.iter_mut().take(frames).enumerate() {
            *out = src_words[f * channels + ch];
        }
    }
}

fn interleave_u32_general(input: &[&[u8]], dst: &mut [u8], channels: usize, frames: usize) {
    let (dst_words, _) = dst.as_chunks_mut::<4>();
    for (ch, plane) in input.iter().take(channels).enumerate() {
        let (src_words, _) = plane.as_chunks::<4>();
        for (f, &word) in src_words.iter().take(frames).enumerate() {
            dst_words[f * channels + ch] = word;
        }
    }
}

// Stereo is the common packed output layout. Convert and interleave both
// channels together so each output frame is written once and the compiler
// sees a fixed-stride pair of independent contiguous input streams.
fn stereo_planar_to_f32<const N: usize>(
    input: &[&[u8]],
    dst: &mut [u8],
    frames: usize,
    convert: impl Fn([u8; N]) -> f32,
) -> bool {
    // Retain the general implementation's partial-plane behavior for
    // any slices that are not large enough for all the requested frames.
    let [left, right, ..] = input else {
        return false;
    };
    if left.len() / N < frames || right.len() / N < frames || dst.len() / 8 < frames {
        return false;
    }
    let (left, _) = left.as_chunks::<N>();
    let (right, _) = right.as_chunks::<N>();
    let (pairs, _) = dst.as_chunks_mut::<8>();
    for ((&l, &r), pair) in left[..frames]
        .iter()
        .zip(&right[..frames])
        .zip(&mut pairs[..frames])
    {
        let l = convert(l).to_ne_bytes();
        let r = convert(r).to_ne_bytes();
        *pair = [l[0], l[1], l[2], l[3], r[0], r[1], r[2], r[3]];
    }
    true
}

fn s16p_to_f32_general(input: &[&[u8]], dst: &mut [u8], channels: usize, frames: usize) {
    let (dst_words, _) = dst.as_chunks_mut::<4>();
    for (ch, plane) in input.iter().take(channels).enumerate() {
        let (src_words, _) = plane.as_chunks::<2>();
        for (f, &word) in src_words.iter().take(frames).enumerate() {
            dst_words[f * channels + ch] = s16_to_f32(word).to_ne_bytes();
        }
    }
}

fn s32p_to_f32_general(input: &[&[u8]], dst: &mut [u8], channels: usize, frames: usize) {
    let (dst_words, _) = dst.as_chunks_mut::<4>();
    for (ch, plane) in input.iter().take(channels).enumerate() {
        let (src_words, _) = plane.as_chunks::<4>();
        for (f, &word) in src_words.iter().take(frames).enumerate() {
            dst_words[f * channels + ch] = s32_to_f32(word).to_ne_bytes();
        }
    }
}

fn u8p_to_f32_general(input: &[&[u8]], dst: &mut [u8], channels: usize, frames: usize) {
    let (dst_words, _) = dst.as_chunks_mut::<4>();
    for (ch, plane) in input.iter().take(channels).enumerate() {
        for (f, &byte) in plane.iter().take(frames).enumerate() {
            dst_words[f * channels + ch] = u8_to_f32(byte).to_ne_bytes();
        }
    }
}

fn deinterleave_u16_general(src: &[u8], output: &mut [&mut [u8]], channels: usize, frames: usize) {
    let (src_words, _) = src.as_chunks::<2>();
    for (ch, plane) in output.iter_mut().take(channels).enumerate() {
        let (dst_words, _) = plane.as_chunks_mut::<2>();
        for (f, out) in dst_words.iter_mut().take(frames).enumerate() {
            *out = src_words[f * channels + ch];
        }
    }
}

fn interleave_u16_general(input: &[&[u8]], dst: &mut [u8], channels: usize, frames: usize) {
    let (dst_words, _) = dst.as_chunks_mut::<2>();
    for (ch, plane) in input.iter().take(channels).enumerate() {
        let (src_words, _) = plane.as_chunks::<2>();
        for (f, &word) in src_words.iter().take(frames).enumerate() {
            dst_words[f * channels + ch] = word;
        }
    }
}

fn deinterleave_u8_general(src: &[u8], output: &mut [&mut [u8]], channels: usize, frames: usize) {
    for (ch, plane) in output.iter_mut().take(channels).enumerate() {
        for (f, out) in plane.iter_mut().take(frames).enumerate() {
            *out = src[f * channels + ch];
        }
    }
}

fn interleave_u8_general(input: &[&[u8]], dst: &mut [u8], channels: usize, frames: usize) {
    for (ch, plane) in input.iter().take(channels).enumerate() {
        for (f, &byte) in plane.iter().take(frames).enumerate() {
            dst[f * channels + ch] = byte;
        }
    }
}

fn dispatch_deinterleave(
    op: DirectOp,
    channels: usize,
    frames: usize,
    src: &[u8],
    output: &mut [&mut [u8]],
) {
    match (op, channels) {
        (DirectOp::S16ToFloatPlanar, 2) => {
            let (left, right) = output.split_at_mut(1);
            s16_stereo_to_f32p(src, left[0], right[0]);
        }
        (DirectOp::S16ToFloatPlanar, _) => s16_to_f32p_general(src, output, channels, frames),
        (DirectOp::S32ToFloatPlanar, 2) => {
            let (left, right) = output.split_at_mut(1);
            s32_stereo_to_f32p(src, left[0], right[0]);
        }
        (DirectOp::S32ToFloatPlanar, _) => s32_to_f32p_general(src, output, channels, frames),
        (DirectOp::U8ToFloatPlanar, 2) => {
            let (left, right) = output.split_at_mut(1);
            u8_stereo_to_f32p(src, left[0], right[0]);
        }
        (DirectOp::U8ToFloatPlanar, _) => u8_to_f32p_general(src, output, channels, frames),
        (DirectOp::FloatToFloatPlanar | DirectOp::S32ToS32Planar, 2) => {
            let (left, right) = output.split_at_mut(1);
            deinterleave_u32_stereo(src, left[0], right[0]);
        }
        (DirectOp::FloatToFloatPlanar | DirectOp::S32ToS32Planar, _) => {
            deinterleave_u32_general(src, output, channels, frames);
        }
        (DirectOp::S16ToS16Planar, _) => deinterleave_u16_general(src, output, channels, frames),
        (DirectOp::U8ToU8Planar, _) => deinterleave_u8_general(src, output, channels, frames),
        _ => {}
    }
}

fn dispatch_interleave(
    op: DirectOp,
    channels: usize,
    frames: usize,
    input: &[&[u8]],
    dst: &mut [u8],
) {
    match (op, channels) {
        (DirectOp::FloatPlanarToFloat | DirectOp::S32PlanarToS32, 2) => {
            interleave_u32_stereo(input[0], input[1], dst);
        }
        (DirectOp::FloatPlanarToFloat | DirectOp::S32PlanarToS32, _) => {
            interleave_u32_general(input, dst, channels, frames);
        }
        (DirectOp::S16PlanarToFloat, 2) if stereo_planar_to_f32(input, dst, frames, s16_to_f32) => {
        }
        (DirectOp::S16PlanarToFloat, _) => s16p_to_f32_general(input, dst, channels, frames),
        (DirectOp::S32PlanarToFloat, 2) if stereo_planar_to_f32(input, dst, frames, s32_to_f32) => {
        }
        (DirectOp::S32PlanarToFloat, _) => s32p_to_f32_general(input, dst, channels, frames),
        (DirectOp::U8PlanarToFloat, 2)
            if stereo_planar_to_f32(input, dst, frames, |[b]| u8_to_f32(b)) => {}
        (DirectOp::U8PlanarToFloat, _) => u8p_to_f32_general(input, dst, channels, frames),
        (DirectOp::S16PlanarToS16, _) => interleave_u16_general(input, dst, channels, frames),
        (DirectOp::U8PlanarToU8, _) => interleave_u8_general(input, dst, channels, frames),
        _ => {}
    }
}

/// Execute a direct conversion on already-sized input and output byte planes.
pub fn convert_direct(
    op: DirectOp,
    channels: usize,
    frames: usize,
    input: &[&[u8]],
    output: &mut [&mut [u8]],
) {
    match op {
        DirectOp::Copy => {
            for (src, dst) in input.iter().zip(output.iter_mut()) {
                dst.copy_from_slice(src);
            }
        }
        DirectOp::U8ToFloat => {
            for (src, dst) in input.iter().zip(output.iter_mut()) {
                u8_to_f32_slice(src, dst);
            }
        }
        DirectOp::S16ToFloat => {
            for (src, dst) in input.iter().zip(output.iter_mut()) {
                s16_to_f32_slice(src, dst);
            }
        }
        DirectOp::S32ToFloat => {
            for (src, dst) in input.iter().zip(output.iter_mut()) {
                s32_to_f32_slice(src, dst);
            }
        }
        DirectOp::U8ToFloatPlanar
        | DirectOp::S16ToFloatPlanar
        | DirectOp::S32ToFloatPlanar
        | DirectOp::FloatToFloatPlanar
        | DirectOp::S16ToS16Planar
        | DirectOp::S32ToS32Planar
        | DirectOp::U8ToU8Planar => {
            dispatch_deinterleave(op, channels, frames, input[0], output);
        }
        DirectOp::U8PlanarToFloat
        | DirectOp::S16PlanarToFloat
        | DirectOp::S32PlanarToFloat
        | DirectOp::FloatPlanarToFloat
        | DirectOp::S16PlanarToS16
        | DirectOp::S32PlanarToS32
        | DirectOp::U8PlanarToU8 => {
            dispatch_interleave(op, channels, frames, input, output[0]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_planar_integer_to_float_matches_general_and_preserves_padding() {
        for (op, width) in [
            (DirectOp::U8PlanarToFloat, 1),
            (DirectOp::S16PlanarToFloat, 2),
            (DirectOp::S32PlanarToFloat, 4),
        ] {
            for frames in (0usize..=64).chain([127, 128, 511, 1024, 1027]) {
                // Distinct byte patterns, with misaligned input and output.
                let left: Vec<u8> = (0..(frames + 2) * width + 1)
                    .map(|i| u8::try_from((i * 79 + i * i * 13) & 0xff).unwrap())
                    .collect();
                let right: Vec<u8> = (0..(frames + 2) * width + 2)
                    .map(|i| u8::try_from((i * 17 + i * i * 59) & 0xff).unwrap())
                    .collect();
                for right_frames in [frames + 1, frames.saturating_sub(1)] {
                    let input = [
                        &left[1..1 + (frames + 1) * width],
                        &right[2..2 + right_frames * width],
                    ];
                    let mut expected = vec![0xa5; 8 * frames + 19];
                    let mut actual = expected.clone();
                    let dst = &mut expected[3..];
                    match op {
                        DirectOp::U8PlanarToFloat => u8p_to_f32_general(&input, dst, 2, frames),
                        DirectOp::S16PlanarToFloat => s16p_to_f32_general(&input, dst, 2, frames),
                        DirectOp::S32PlanarToFloat => s32p_to_f32_general(&input, dst, 2, frames),
                        _ => unreachable!(),
                    }
                    convert_direct(op, 2, frames, &input, &mut [&mut actual[3..]]);
                    assert_eq!(
                        actual, expected,
                        "{op:?} frames={frames}, right={right_frames}"
                    );
                }
            }
        }
    }

    #[test]
    fn stereo_planar_integer_to_float_rejects_short_destination_before_writing() {
        let left = [0x18; 16];
        let right = [0x74; 16];
        let input: [&[u8]; 2] = [&left, &right];
        let mut dst = [0xa5; 24];
        // Four complete input samples fit even for S32, but only three
        // destination frames fit. The specialized path must not write
        // anything before returning control to the general implementation.
        assert!(!stereo_planar_to_f32(&input, &mut dst, 4, |[b]| u8_to_f32(
            b
        )));
        assert_eq!(dst, [0xa5; 24]);
        assert!(!stereo_planar_to_f32(&input, &mut dst, 4, s16_to_f32));
        assert_eq!(dst, [0xa5; 24]);
        assert!(!stereo_planar_to_f32(&input, &mut dst, 4, s32_to_f32));
        assert_eq!(dst, [0xa5; 24]);
    }
}
