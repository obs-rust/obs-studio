//! The x86_64 AVX2 block kernels for the UYVX compress conversions (#3206).
#![allow(unsafe_code)]

/// Packs two UYVX rows into I420 (stub until the GREEN commit).
///
/// # Safety
///
/// As [`super::format_conversion_x86::compress_uyvx_to_i420_rows`].
pub(crate) unsafe fn compress_uyvx_to_i420_rows(
    _line1: &[u8],
    _line2: &[u8],
    _luma: &mut [u8],
    _u_row: &mut [u8],
    _v_row: &mut [u8],
    _blocks: usize,
    _lum_stride: usize,
) {
    todo!("AVX2 kernels land in the GREEN commit")
}

/// Packs two UYVX rows into NV12 (stub until the GREEN commit).
///
/// # Safety
///
/// As [`super::format_conversion_x86::compress_uyvx_to_nv12_rows`].
pub(crate) unsafe fn compress_uyvx_to_nv12_rows(
    _line1: &[u8],
    _line2: &[u8],
    _luma: &mut [u8],
    _chroma_row: &mut [u8],
    _blocks: usize,
    _lum_stride: usize,
) {
    todo!("AVX2 kernels land in the GREEN commit")
}

/// Converts two UYVX rows into I444 (stub until the GREEN commit).
///
/// # Safety
///
/// As [`super::format_conversion_x86::convert_uyvx_to_i444_rows`].
pub(crate) unsafe fn convert_uyvx_to_i444_rows(
    _line1: &[u8],
    _line2: &[u8],
    _luma: &mut [u8],
    _u_row: &mut [u8],
    _v_row: &mut [u8],
    _blocks: usize,
    _stride: usize,
) {
    todo!("AVX2 kernels land in the GREEN commit")
}
