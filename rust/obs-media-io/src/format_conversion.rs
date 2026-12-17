//! Port of `libobs/media-io/format-conversion.c`: packing conversions
//! between UYVX, planar and semi-planar YUV, and packed 32-bit pixels.
//!
//! The C does the UYVX functions with SSE2 integer operations. Every lane
//! works out to plain integer math (picking bytes out of each pixel, and
//! `(a + b + c + d) >> 2` for the chroma of a 2x2 block), so this is a
//! scalar port, exact byte for byte. Offsets use the C's `u32` arithmetic,
//! wrapping included, and each loop keeps the C's order of reads and writes,
//! which decides the result where output rows overlap.
//!
//! On x86_64 the three `decompress_*` conversions run one output row at a
//! time through runtime-dispatched AVX2 kernels in `src/platform/`, with the
//! scalar row for the tail and for hosts without AVX2. The C for those three
//! is scalar, so the Rust path is faster there; every other conversion stays
//! scalar.
//!
//! The planes are [`Source`]s and [`Sink`]s addressed by byte offset. Byte
//! slices implement both and panic on an out-of-bounds access, where the C
//! reads or writes out of bounds; the C ABI shims implement them over raw
//! pointers. As in the C, a `uint16_t` or `uint32_t` value is stored in
//! native byte order.

/// An input plane, read by byte offset.
pub trait Source {
    /// The `N` bytes at `offset`.
    fn read<const N: usize>(&self, offset: usize) -> [u8; N];

    /// The `len` bytes at `offset`, as a slice.
    ///
    /// The decompress conversions read a row at a time through this and then
    /// index it, instead of calling [`read`](Source::read) once per pixel
    /// (three calls per output pixel, each one copying and bounds-checking a
    /// fixed-size array, was 1.5-3.2x the C: #3111).
    fn bytes(&self, offset: usize, len: usize) -> &[u8];

    /// The native-endian `u32` at `offset`, the C's `uint32_t` load.
    ///
    /// The decompress conversions read packed rows word-wise through this
    /// instead of loading four bytes and assembling them (#3111).
    #[inline]
    fn read_u32(&self, offset: usize) -> u32 {
        u32::from_ne_bytes(self.read(offset))
    }

    /// The native-endian `u16` at `offset`, the C's `uint16_t` load.
    #[inline]
    fn read_u16(&self, offset: usize) -> u16 {
        u16::from_ne_bytes(self.read(offset))
    }
}

/// An output plane, written by byte offset.
pub trait Sink {
    /// Writes `bytes` at `offset`.
    fn write<const N: usize>(&mut self, offset: usize, bytes: [u8; N]);

    /// The `len` bytes at `offset`, as a mutable slice.
    ///
    /// The compress conversions borrow each output row through this and then
    /// index it, instead of calling [`write`](Sink::write) once per access:
    /// the per-access cost, not the lane arithmetic, was what kept them 2-4x
    /// over the C (#3004).
    fn bytes_mut(&mut self, offset: usize, len: usize) -> &mut [u8];

    /// Writes `value` as a native-endian `u32` at `offset`, the C's
    /// `uint32_t` store.
    ///
    /// The decompress conversions store one word per pixel through this
    /// instead of assembling an 8-byte pair (#3111).
    #[inline]
    fn write_u32(&mut self, offset: usize, value: u32) {
        self.write(offset, value.to_ne_bytes());
    }
}

impl Source for [u8] {
    fn read<const N: usize>(&self, offset: usize) -> [u8; N] {
        let mut bytes = [0; N];
        bytes.copy_from_slice(&self[offset..offset + N]);
        bytes
    }

    fn bytes(&self, offset: usize, len: usize) -> &[u8] {
        &self[offset..offset + len]
    }
}

impl Sink for [u8] {
    fn write<const N: usize>(&mut self, offset: usize, bytes: [u8; N]) {
        self[offset..offset + N].copy_from_slice(&bytes);
    }

    fn bytes_mut(&mut self, offset: usize, len: usize) -> &mut [u8] {
        &mut self[offset..offset + len]
    }
}

/// The offset of each channel in a UYVX pixel.
const UYVX_U: usize = 0;
const UYVX_Y: usize = 1;
const UYVX_V: usize = 2;

/// `base + add` for a pointer advanced by a `u32` offset.
fn at(base: usize, add: u32) -> usize {
    base.wrapping_add(add as usize)
}

/// The bytes one block of four UYVX pixels occupies, and reads, in a row.
const BLOCK_BYTES: usize = 16;

/// The four bytes of channel `c` in the four UYVX pixels at `at` in `row`.
fn channel(row: &[u8], at: usize, c: usize) -> [u8; 4] {
    [
        row[at + c],
        row[at + 4 + c],
        row[at + 8 + c],
        row[at + 12 + c],
    ]
}

/// Channel `c` averaged over pixels 0-1 and 2-3 of the two rows at `at`,
/// `(a + b + c + d) >> 2`.
fn average(line1: &[u8], line2: &[u8], at: usize, c: usize) -> [u8; 2] {
    let avg = |p: usize| {
        let sum = u16::from(line1[at + p + c])
            + u16::from(line1[at + p + 4 + c])
            + u16::from(line2[at + p + c])
            + u16::from(line2[at + p + 4 + c]);
        (sum >> 2) as u8
    };
    [avg(0), avg(8)]
}

/// The scalar body of [`compress_uyvx_to_i420`] for one pair of rows.
///
/// Non-x86 hosts run this directly; on x86_64 the SSE2 block path in
/// [`crate::platform`] must produce the same bytes (#6151). It stays
/// compiled on every host so the Tier 1 pin can run it there too.
#[allow(dead_code, reason = "the x86_64 build dispatches to the SSE2 path")]
pub(crate) fn compress_uyvx_to_i420_scalar(
    line1: &[u8],
    line2: &[u8],
    luma: &mut [u8],
    u_row: &mut [u8],
    v_row: &mut [u8],
    blocks: usize,
    lum_stride: usize,
) {
    for i in 0..blocks {
        let (pixel, block) = (i * 4, i * BLOCK_BYTES);
        luma[pixel..pixel + 4].copy_from_slice(&channel(line1, block, UYVX_Y));
        luma[lum_stride + pixel..lum_stride + pixel + 4]
            .copy_from_slice(&channel(line2, block, UYVX_Y));
        let [u01, u23] = average(line1, line2, block, UYVX_U);
        let [v01, v23] = average(line1, line2, block, UYVX_V);
        u_row[i * 2..i * 2 + 2].copy_from_slice(&[u01, u23]);
        v_row[i * 2..i * 2 + 2].copy_from_slice(&[v01, v23]);
    }
}

/// The scalar body of [`compress_uyvx_to_nv12`] for one pair of rows.
///
/// See [`compress_uyvx_to_i420_scalar`] for why it stays compiled everywhere.
#[allow(dead_code, reason = "the x86_64 build dispatches to the SSE2 path")]
pub(crate) fn compress_uyvx_to_nv12_scalar(
    line1: &[u8],
    line2: &[u8],
    luma: &mut [u8],
    chroma_row: &mut [u8],
    blocks: usize,
    lum_stride: usize,
) {
    for i in 0..blocks {
        let (pixel, block) = (i * 4, i * BLOCK_BYTES);
        luma[pixel..pixel + 4].copy_from_slice(&channel(line1, block, UYVX_Y));
        luma[lum_stride + pixel..lum_stride + pixel + 4]
            .copy_from_slice(&channel(line2, block, UYVX_Y));
        let [u01, u23] = average(line1, line2, block, UYVX_U);
        let [v01, v23] = average(line1, line2, block, UYVX_V);
        chroma_row[pixel..pixel + 4].copy_from_slice(&[u01, v01, u23, v23]);
    }
}

/// The scalar body of [`convert_uyvx_to_i444`] for one pair of rows.
///
/// See [`compress_uyvx_to_i420_scalar`] for why it stays compiled everywhere.
#[allow(dead_code, reason = "the x86_64 build dispatches to the SSE2 path")]
pub(crate) fn convert_uyvx_to_i444_scalar(
    line1: &[u8],
    line2: &[u8],
    luma: &mut [u8],
    u_row: &mut [u8],
    v_row: &mut [u8],
    blocks: usize,
    stride: usize,
) {
    for i in 0..blocks {
        let (pixel, block) = (i * 4, i * BLOCK_BYTES);
        for (rows, c) in [
            (&mut *luma, UYVX_Y),
            (&mut *u_row, UYVX_U),
            (&mut *v_row, UYVX_V),
        ] {
            rows[pixel..pixel + 4].copy_from_slice(&channel(line1, block, c));
            rows[stride + pixel..stride + pixel + 4].copy_from_slice(&channel(line2, block, c));
        }
    }
}

/// Packs UYVX rows `start_y..end_y`, two at a time, into planar I420:
/// full-size luma in `output[0]`, and U and V averaged over each 2x2 block
/// in `output[1]` and `output[2]`.
///
/// Each UYVX pixel is 4 bytes, U Y V X. The width is
/// `min(in_linesize, out_linesize[0])` pixels, converted 4 at a time. Luma
/// rows are `out_linesize[0]` apart and both chroma planes'
/// `out_linesize[1]` apart: `out_linesize[2]` is not used.
///
/// The row pair and the chroma rows are borrowed once per `y` and written by
/// index, instead of four [`Sink::write`] calls per block: that per-access
/// cost, not the lane arithmetic, is what kept this 2-4x over the C (#3004).
pub fn compress_uyvx_to_i420<S, D>(
    input: &S,
    in_linesize: u32,
    start_y: u32,
    end_y: u32,
    output: [&mut D; 3],
    out_linesize: &[u32],
) where
    S: Source + ?Sized,
    D: Sink + ?Sized,
{
    let [lum, u, v] = output;
    let (lum_linesize, chroma_linesize) = (out_linesize[0], out_linesize[1]);
    let width = in_linesize.min(lum_linesize);
    let blocks = width.div_ceil(4) as usize;
    if blocks == 0 {
        return;
    }
    let bytes = blocks * 4;
    let lum_stride = lum_linesize as usize;
    let convert = crate::platform::compress_uyvx_to_i420_rows(blocks, lum_stride);
    let mut y = start_y;
    while y < end_y {
        let in_pos = y.wrapping_mul(in_linesize) as usize;
        let read = blocks * BLOCK_BYTES;
        let line1 = input.bytes(in_pos, read);
        let line2 = input.bytes(at(in_pos, in_linesize), read);
        let lum_pos = y.wrapping_mul(lum_linesize) as usize;
        // One slice covers the row pair, so a write past `lum_linesize` (a
        // width that is not a multiple of 4) still lands where the C's does.
        let luma = lum.bytes_mut(lum_pos, lum_stride + bytes);
        let chroma_pos = (y >> 1).wrapping_mul(chroma_linesize) as usize;
        let u_row = u.bytes_mut(chroma_pos, blocks * 2);
        let v_row = v.bytes_mut(chroma_pos, blocks * 2);
        convert(line1, line2, luma, u_row, v_row);
        y = y.wrapping_add(2);
    }
}

/// Packs UYVX rows `start_y..end_y`, two at a time, into NV12: full-size
/// luma in `output[0]`, and U and V averaged over each 2x2 block and
/// interleaved in `output[1]`.
///
/// The width is `min(in_linesize, out_linesize[0])` pixels, converted 4 at
/// a time. Luma rows are `out_linesize[0]` apart, chroma rows
/// `out_linesize[1]`.
pub fn compress_uyvx_to_nv12<S, D>(
    input: &S,
    in_linesize: u32,
    start_y: u32,
    end_y: u32,
    output: [&mut D; 2],
    out_linesize: &[u32],
) where
    S: Source + ?Sized,
    D: Sink + ?Sized,
{
    let [lum, chroma] = output;
    let (lum_linesize, chroma_linesize) = (out_linesize[0], out_linesize[1]);
    let width = in_linesize.min(lum_linesize);
    let blocks = width.div_ceil(4) as usize;
    if blocks == 0 {
        return;
    }
    let bytes = blocks * 4;
    let lum_stride = lum_linesize as usize;
    let convert = crate::platform::compress_uyvx_to_nv12_rows(blocks, lum_stride);
    let mut y = start_y;
    while y < end_y {
        let in_pos = y.wrapping_mul(in_linesize) as usize;
        let read = blocks * BLOCK_BYTES;
        let line1 = input.bytes(in_pos, read);
        let line2 = input.bytes(at(in_pos, in_linesize), read);
        let lum_pos = y.wrapping_mul(lum_linesize) as usize;
        let luma = lum.bytes_mut(lum_pos, lum_stride + bytes);
        let chroma_pos = (y >> 1).wrapping_mul(chroma_linesize) as usize;
        let chroma_row = chroma.bytes_mut(chroma_pos, blocks * 4);
        convert(line1, line2, luma, chroma_row);
        y = y.wrapping_add(2);
    }
}

/// Splits UYVX rows `start_y..end_y`, two at a time, into full-size Y, U
/// and V planes in `output[0..3]`.
///
/// The width is `min(in_linesize, out_linesize)` pixels, converted 4 at a
/// time. All three planes' rows are `out_linesize` apart: the C reads only
/// `out_linesize[0]`.
pub fn convert_uyvx_to_i444<S, D>(
    input: &S,
    in_linesize: u32,
    start_y: u32,
    end_y: u32,
    output: [&mut D; 3],
    out_linesize: u32,
) where
    S: Source + ?Sized,
    D: Sink + ?Sized,
{
    let [lum, u, v] = output;
    let width = in_linesize.min(out_linesize);
    let blocks = width.div_ceil(4) as usize;
    if blocks == 0 {
        return;
    }
    let bytes = blocks * 4;
    let stride = out_linesize as usize;
    let convert = crate::platform::convert_uyvx_to_i444_rows(blocks, stride);
    let mut y = start_y;
    while y < end_y {
        let in_pos = y.wrapping_mul(in_linesize) as usize;
        let read = blocks * BLOCK_BYTES;
        let line1 = input.bytes(in_pos, read);
        let line2 = input.bytes(at(in_pos, in_linesize), read);
        let pos = y.wrapping_mul(out_linesize) as usize;
        // One row pair per plane, and one read of each input block: the C
        // packs all three channels from the same two 16-byte loads.
        let luma = lum.bytes_mut(pos, stride + bytes);
        let u_row = u.bytes_mut(pos, stride + bytes);
        let v_row = v.bytes_mut(pos, stride + bytes);
        convert(line1, line2, luma, u_row, v_row);
        y = y.wrapping_add(2);
    }
}

/// The scalar body of [`decompress_420`] for one output row: one `u32` per
/// pixel, `luma << 16 | u << 8 | v`, as the C's two stores per pixel.
pub(crate) fn decompress_420_row_scalar(
    luma: &[u8],
    u_row: &[u8],
    v_row: &[u8],
    out: &mut [u8],
    width_d2: usize,
) {
    for x in 0..width_d2 {
        let uv = u32::from(u_row[x]) << 8 | u32::from(v_row[x]);
        let at = 8 * x;
        out[at..at + 4].copy_from_slice(&(u32::from(luma[2 * x]) << 16 | uv).to_ne_bytes());
        out[at + 4..at + 8].copy_from_slice(&(u32::from(luma[2 * x + 1]) << 16 | uv).to_ne_bytes());
    }
}

/// The scalar body of [`decompress_nv12`] for one output row: one `u32` per
/// pixel, `luma | uv << 8`.
pub(crate) fn decompress_nv12_row_scalar(
    luma: &[u8],
    uv_row: &[u8],
    out: &mut [u8],
    width_d2: usize,
) {
    for x in 0..width_d2 {
        let uv = u32::from(u16::from_ne_bytes([uv_row[2 * x], uv_row[2 * x + 1]])) << 8;
        let at = 8 * x;
        out[at..at + 4].copy_from_slice(&(u32::from(luma[2 * x]) | uv).to_ne_bytes());
        out[at + 4..at + 8].copy_from_slice(&(u32::from(luma[2 * x + 1]) | uv).to_ne_bytes());
    }
}

/// Scalar fallback for [`decompress_nv12`] row pairs: the two rows share
/// one chroma row.
pub(crate) fn decompress_nv12_row_pair_scalar(
    luma0: &[u8],
    luma1: &[u8],
    uv_row: &[u8],
    out0: &mut [u8],
    out1: &mut [u8],
    width_d2: usize,
) {
    decompress_nv12_row_scalar(luma0, uv_row, out0, width_d2);
    decompress_nv12_row_scalar(luma1, uv_row, out1, width_d2);
}

/// The scalar body of [`decompress_422`] for one output row: each input
/// `u32` then its duplicate with the other luma byte picked.
pub(crate) fn decompress_422_row_scalar(
    input: &[u8],
    out: &mut [u8],
    width_d2: usize,
    leading_lum: bool,
) {
    for i in 0..width_d2 {
        let at = 4 * i;
        let dw = u32::from_ne_bytes([input[at], input[at + 1], input[at + 2], input[at + 3]]);
        let dup = if leading_lum {
            (dw & 0xFFFF_FF00) | ((dw >> 16) & 0xFF)
        } else {
            (dw & 0xFFFF_00FF) | ((dw >> 16) & 0xFF00)
        };
        let at = 8 * i;
        out[at..at + 4].copy_from_slice(&dw.to_ne_bytes());
        out[at + 4..at + 8].copy_from_slice(&dup.to_ne_bytes());
    }
}

/// Expands planar I420 into one `Y << 16 | U << 8 | V` value per pixel.
///
/// Rows go in pairs from `start_y / 2` to `end_y / 2`, both rounded down.
/// The width is `in_linesize[0]` rounded down to even, whatever
/// `out_linesize` is.
pub fn decompress_420<S, D>(
    input: [&S; 3],
    in_linesize: &[u32],
    start_y: u32,
    end_y: u32,
    output: &mut D,
    out_linesize: u32,
) where
    S: Source + ?Sized,
    D: Sink + ?Sized,
{
    let [lum, u, v] = input;
    let width_d2 = in_linesize[0] / 2;
    let convert = crate::platform::decompress_420_row(width_d2 as usize);
    for y in start_y / 2..end_y / 2 {
        let chroma0 = y.wrapping_mul(in_linesize[1]) as usize;
        let chroma1 = y.wrapping_mul(in_linesize[2]) as usize;
        let lum0 = y.wrapping_mul(2).wrapping_mul(in_linesize[0]) as usize;
        let lum1 = at(lum0, in_linesize[0]);
        let output0 = y.wrapping_mul(2).wrapping_mul(out_linesize) as usize;
        let output1 = at(output0, out_linesize);
        if width_d2 == 0 {
            continue;
        }

        // One output row at a time through the platform row kernel. The C
        // interleaves the two rows' stores, so they only land the same way
        // when the rows do not overlap; a shorter `out_linesize` keeps the
        // C's per-pair order.
        let width_d2 = width_d2 as usize;
        let luma0 = lum.bytes(lum0, width_d2 * 2);
        let luma1 = lum.bytes(lum1, width_d2 * 2);
        let u_row = u.bytes(chroma0, width_d2);
        let v_row = v.bytes(chroma1, width_d2);

        if out_linesize as usize >= width_d2 * 8 {
            let row = output.bytes_mut(output0, width_d2 * 8);
            convert(luma0, u_row, v_row, row);
            let row = output.bytes_mut(output1, width_d2 * 8);
            convert(luma1, u_row, v_row, row);
        } else {
            for x in 0..width_d2 {
                let out = u32::from(u_row[x]) << 8 | u32::from(v_row[x]);
                output.write_u32(output0 + 8 * x, u32::from(luma0[2 * x]) << 16 | out);
                output.write_u32(output0 + 8 * x + 4, u32::from(luma0[2 * x + 1]) << 16 | out);
                output.write_u32(output1 + 8 * x, u32::from(luma1[2 * x]) << 16 | out);
                output.write_u32(output1 + 8 * x + 4, u32::from(luma1[2 * x + 1]) << 16 | out);
            }
        }
    }
}

/// Expands NV12 into one `Y | uv << 8` value per pixel, where `uv` is the
/// interleaved U V pair read as a native-endian `u16`. Both output rows of
/// each row pair share one UV load and expanded chroma.
///
/// Rows go in pairs from `start_y / 2` to `end_y / 2`, both rounded down.
/// The width is `min(in_linesize[0], out_linesize)` rounded down to even.
pub fn decompress_nv12<S, D>(
    input: [&S; 2],
    in_linesize: &[u32],
    start_y: u32,
    end_y: u32,
    output: &mut D,
    out_linesize: u32,
) where
    S: Source + ?Sized,
    D: Sink + ?Sized,
{
    let [lum, uv] = input;
    let width_d2 = in_linesize[0].min(out_linesize) / 2;
    let convert = crate::platform::decompress_nv12_row_pair(width_d2 as usize);
    for y in start_y / 2..end_y / 2 {
        let chroma = y.wrapping_mul(in_linesize[1]) as usize;
        let lum0 = y.wrapping_mul(2).wrapping_mul(in_linesize[0]) as usize;
        let lum1 = at(lum0, in_linesize[0]);
        let output0 = y.wrapping_mul(2).wrapping_mul(out_linesize) as usize;
        let output1 = at(output0, out_linesize);
        if width_d2 == 0 {
            continue;
        }

        let width_d2 = width_d2 as usize;
        let luma0 = lum.bytes(lum0, width_d2 * 2);
        let luma1 = lum.bytes(lum1, width_d2 * 2);
        let uv_row = uv.bytes(chroma, width_d2 * 2);

        // As `decompress_420`: whole rows through the row-pair kernel unless
        // a short `out_linesize` overlaps them, where the C's per-pair order
        // decides the result.
        if out_linesize as usize >= width_d2 * 8 {
            let span = out_linesize as usize + width_d2 * 8;
            let (row0, row1) = output
                .bytes_mut(output0, span)
                .split_at_mut(out_linesize as usize);
            convert(luma0, luma1, uv_row, row0, row1);
        } else {
            for x in 0..width_d2 {
                let out = u32::from(u16::from_ne_bytes([uv_row[2 * x], uv_row[2 * x + 1]])) << 8;
                output.write_u32(output0 + 8 * x, u32::from(luma0[2 * x]) | out);
                output.write_u32(output0 + 8 * x + 4, u32::from(luma0[2 * x + 1]) | out);
                output.write_u32(output1 + 8 * x, u32::from(luma1[2 * x]) | out);
                output.write_u32(output1 + 8 * x + 4, u32::from(luma1[2 * x + 1]) | out);
            }
        }
    }
}

/// Expands packed 4:2:2 rows `start_y..end_y` into one 32-bit value per
/// pixel: each input `u32` is copied, then repeated with its other luma byte
/// in place of the first (`leading_lum`, YUYV) or second (UYVY) one.
///
/// Each row reads `min(in_linesize, out_linesize) / 4` values, the row's
/// bytes (2 per pixel), and writes twice as many, 4 bytes per pixel. Until
/// #3031 the C and this port read and wrote twice that, so each row spilled
/// into the next one.
pub fn decompress_422<S, D>(
    input: &S,
    in_linesize: u32,
    start_y: u32,
    end_y: u32,
    output: &mut D,
    out_linesize: u32,
    leading_lum: bool,
) where
    S: Source + ?Sized,
    D: Sink + ?Sized,
{
    let width_d2 = in_linesize.min(out_linesize) / 4;
    let convert = crate::platform::decompress_422_row(width_d2 as usize, leading_lum);
    for y in start_y..end_y {
        let input32 = y.wrapping_mul(in_linesize) as usize;
        let output32 = y.wrapping_mul(out_linesize) as usize;
        if width_d2 == 0 {
            continue;
        }

        let width_d2 = width_d2 as usize;
        let input_row = input.bytes(input32, width_d2 * 4);
        let out = output.bytes_mut(output32, width_d2 * 8);
        convert(input_row, out);
    }
}
