//! Portable auto-vectorizable sample-format conversion kernels (used on non-x86_64
//! targets such as AArch64 NEON and as the scalar tail for x86_64 SIMD).

#![deny(unsafe_code)]

const G16: f32 = 1.0 / 32_768.0;
const G24: f32 = 1.0 / 8_388_607.0;
const G32: f64 = 1.0 / 2_147_483_647.0;

const MAX16: f32 = 32_767.0;
const MAX24: f32 = 8_388_607.0;
const MAX32: f64 = 2_147_483_647.0;

#[inline]
fn clamp_f32(val: f32, limit: f32) -> f32 {
    if val < -limit {
        -limit
    } else if val > limit {
        limit
    } else if val.is_nan() {
        0.0
    } else {
        val
    }
}

#[inline]
fn clamp_f64(val: f64, limit: f64) -> f64 {
    if val < -limit {
        -limit
    } else if val > limit {
        limit
    } else if val.is_nan() {
        0.0
    } else {
        val
    }
}

pub(crate) fn int16_lsb_to_f32(src: &[u8], dst: &mut [f32]) {
    let (chunks, _) = src.as_chunks::<2>();
    for (&chunk, out) in chunks.iter().zip(dst.iter_mut()) {
        let v = i16::from_le_bytes(chunk);
        *out = f32::from(v) * G16;
    }
}

pub(crate) fn f32_to_int16_lsb(src: &[f32], dst: &mut [u8]) {
    let (chunks, _) = dst.as_chunks_mut::<2>();
    for (&s, chunk) in src.iter().zip(chunks.iter_mut()) {
        let v = clamp_f32(s * MAX16, MAX16) as i16;
        *chunk = v.to_le_bytes();
    }
}

pub(crate) fn int24_lsb_to_f32(src: &[u8], dst: &mut [f32]) {
    let (chunks, _) = src.as_chunks::<3>();
    for (&chunk, out) in chunks.iter().zip(dst.iter_mut()) {
        // Sign-extend 24-bit little-endian two's complement into i32.
        let raw = i32::from_le_bytes([0, chunk[0], chunk[1], chunk[2]]) >> 8;
        *out = (raw as f32) * G24;
    }
}

pub(crate) fn f32_to_int24_lsb(src: &[f32], dst: &mut [u8]) {
    let (chunks, _) = dst.as_chunks_mut::<3>();
    for (&s, chunk) in src.iter().zip(chunks.iter_mut()) {
        let v = clamp_f32(s * MAX24, MAX24) as i32;
        let bytes = v.to_le_bytes();
        *chunk = [bytes[0], bytes[1], bytes[2]];
    }
}

pub(crate) fn int32_lsb_to_f32(src: &[u8], dst: &mut [f32]) {
    let (chunks, _) = src.as_chunks::<4>();
    for (&chunk, out) in chunks.iter().zip(dst.iter_mut()) {
        let v = i32::from_le_bytes(chunk);
        *out = (f64::from(v) * G32) as f32;
    }
}

pub(crate) fn f32_to_int32_lsb(src: &[f32], dst: &mut [u8]) {
    let (chunks, _) = dst.as_chunks_mut::<4>();
    for (&s, chunk) in src.iter().zip(chunks.iter_mut()) {
        let v = clamp_f64(f64::from(s) * MAX32, MAX32) as i32;
        *chunk = v.to_le_bytes();
    }
}

pub(crate) fn int32_lsb16_to_f32(src: &[u8], dst: &mut [f32]) {
    let (chunks, _) = src.as_chunks::<4>();
    for (&chunk, out) in chunks.iter().zip(dst.iter_mut()) {
        let v = i32::from_le_bytes(chunk);
        *out = (v as f32) * G16;
    }
}

pub(crate) fn f32_to_int32_lsb16(src: &[f32], dst: &mut [u8]) {
    let (chunks, _) = dst.as_chunks_mut::<4>();
    for (&s, chunk) in src.iter().zip(chunks.iter_mut()) {
        let v = clamp_f32(s * MAX16, MAX16) as i32;
        *chunk = v.to_le_bytes();
    }
}

pub(crate) fn int32_lsb24_to_f32(src: &[u8], dst: &mut [f32]) {
    let (chunks, _) = src.as_chunks::<4>();
    for (&chunk, out) in chunks.iter().zip(dst.iter_mut()) {
        let v = i32::from_le_bytes(chunk);
        *out = (v as f32) * G24;
    }
}

pub(crate) fn f32_to_int32_lsb24(src: &[f32], dst: &mut [u8]) {
    let (chunks, _) = dst.as_chunks_mut::<4>();
    for (&s, chunk) in src.iter().zip(chunks.iter_mut()) {
        let v = clamp_f32(s * MAX24, MAX24) as i32;
        *chunk = v.to_le_bytes();
    }
}

#[allow(dead_code)]
pub(crate) fn float32_lsb_to_f32(src: &[u8], dst: &mut [f32]) {
    let (chunks, _) = src.as_chunks::<4>();
    for (&chunk, out) in chunks.iter().zip(dst.iter_mut()) {
        *out = f32::from_le_bytes(chunk);
    }
}

#[allow(dead_code)]
pub(crate) fn f32_to_float32_lsb(src: &[f32], dst: &mut [u8]) {
    let (chunks, _) = dst.as_chunks_mut::<4>();
    for (&s, chunk) in src.iter().zip(chunks.iter_mut()) {
        *chunk = s.to_le_bytes();
    }
}
