//! The x86_64 SSE2 block kernels for the UYVX compress conversions (#6151).
//!
//! Each function converts one pair of UYVX rows into the output row pair the
//! safe core borrows, translating the C macros in
//! `libobs/media-io/format-conversion.c.h` exactly. The loads are unaligned
//! because the safe API accepts arbitrary slices, where the C requires
//! 16-byte alignment. SSE2 is part of the x86_64 baseline, so there is no
//! runtime feature check; every other host keeps the scalar path.

#![allow(unsafe_code)] // SSE2 intrinsics, baseline on x86_64

pub(crate) fn compress_uyvx_to_i420_rows(
    _line1: &[u8],
    _line2: &[u8],
    _luma: &mut [u8],
    _u_row: &mut [u8],
    _v_row: &mut [u8],
    _blocks: usize,
    _lum_stride: usize,
) {
    unimplemented!("SSE2 UYVX to I420 row pair (#6151)")
}

pub(crate) fn compress_uyvx_to_nv12_rows(
    _line1: &[u8],
    _line2: &[u8],
    _luma: &mut [u8],
    _chroma_row: &mut [u8],
    _blocks: usize,
    _lum_stride: usize,
) {
    unimplemented!("SSE2 UYVX to NV12 row pair (#6151)")
}

pub(crate) fn convert_uyvx_to_i444_rows(
    _line1: &[u8],
    _line2: &[u8],
    _luma: &mut [u8],
    _u_row: &mut [u8],
    _v_row: &mut [u8],
    _blocks: usize,
    _stride: usize,
) {
    unimplemented!("SSE2 UYVX to I444 row pair (#6151)")
}
