//! The color formats of `libobs/graphics/graphics.h` and what GL calls them:
//! the conversions of `libobs-opengl/gl-subsystem.h`.

use std::ffi::{c_int, c_uint};

const GS_RGBA: c_int = 3;
const GS_BGRX: c_int = 4;
const GS_BGRA: c_int = 5;
const GS_DXT1: c_int = 15;
const GS_DXT5: c_int = 17;
const GS_RGBA_UNORM: c_int = 19;
const GS_BGRX_UNORM: c_int = 20;
const GS_BGRA_UNORM: c_int = 21;

const GL_RED: c_uint = 0x1903;
const GL_RGB: c_uint = 0x1907;
const GL_RGBA: c_uint = 0x1908;
const GL_RG: c_uint = 0x8227;
const GL_BGRA: c_uint = 0x80E1;

const GL_UNSIGNED_BYTE: c_uint = 0x1401;
const GL_UNSIGNED_SHORT: c_uint = 0x1403;
const GL_FLOAT: c_uint = 0x1406;
const GL_HALF_FLOAT: c_uint = 0x140B;
const GL_UNSIGNED_INT_2_10_10_10_REV: c_uint = 0x8368;

/// An `enum gs_color_format`, as a caller gave it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Format {
    pub raw: c_int,
    /// `convert_gs_format`
    pub gl_format: c_uint,
    /// `convert_gs_internal_format`
    pub gl_internal_format: c_uint,
    /// `get_gl_format_type`
    pub gl_type: c_uint,
    /// `gs_get_format_bpp`
    pub bits_per_pixel: u32,
}

impl Format {
    /// `GS_A8`, which GL stores as red.
    pub fn alpha_only(self) -> bool {
        self.raw == 1
    }

    pub fn new(raw: c_int) -> Self {
        const BYTE: c_uint = GL_UNSIGNED_BYTE;
        const SHORT: c_uint = GL_UNSIGNED_SHORT;
        let (gl_format, gl_internal_format, gl_type, bits_per_pixel) = match raw {
            // GS_A8 (drawn with a swizzle) and GS_R8: GL_R8
            1 | 2 => (GL_RED, 0x8229, BYTE, 8),
            // GL_SRGB8_ALPHA8, and GL_SRGB8 without the alpha
            GS_RGBA => (GL_RGBA, 0x8C43, BYTE, 32),
            GS_BGRX => (GL_BGRA, 0x8C41, BYTE, 32),
            GS_BGRA => (GL_BGRA, 0x8C43, BYTE, 32),
            // GS_R10G10B10A2: GL_RGB10_A2
            6 => (GL_RGBA, 0x8059, GL_UNSIGNED_INT_2_10_10_10_REV, 32),
            // GS_RGBA16, GS_R16
            7 => (GL_RGBA, 0x805B, SHORT, 64),
            8 => (GL_RED, 0x822A, SHORT, 16),
            // GS_RGBA16F, GS_RGBA32F, GS_RG16F, GS_RG32F, GS_R16F, GS_R32F
            9 => (GL_RGBA, 0x881A, GL_HALF_FLOAT, 64),
            10 => (GL_RGBA, 0x8814, GL_FLOAT, 128),
            11 => (GL_RG, 0x822F, GL_HALF_FLOAT, 32),
            12 => (GL_RG, 0x8230, GL_FLOAT, 64),
            13 => (GL_RED, 0x822D, GL_HALF_FLOAT, 16),
            14 => (GL_RED, 0x822E, GL_FLOAT, 32),
            // GL_COMPRESSED_RGBA_S3TC_*_EXT
            GS_DXT1 => (GL_RGB, 0x83F1, BYTE, 4),
            16 => (GL_RGBA, 0x83F2, BYTE, 8),
            GS_DXT5 => (GL_RGBA, 0x83F3, BYTE, 8),
            // GS_R8G8: GL_RG8
            18 => (GL_RG, 0x822B, BYTE, 16),
            GS_RGBA_UNORM => (GL_RGBA, GL_RGBA, BYTE, 32),
            GS_BGRX_UNORM => (GL_BGRA, GL_RGB, BYTE, 32),
            GS_BGRA_UNORM => (GL_BGRA, GL_RGBA, BYTE, 32),
            // GS_RG16: GL_RG16
            22 => (GL_RG, 0x822C, SHORT, 32),
            // GS_UNKNOWN
            0 => (0, 0, 0, 0),
            _ => (0, 0, BYTE, 0),
        };
        Self {
            raw,
            gl_format,
            gl_internal_format,
            gl_type,
            bits_per_pixel,
        }
    }

    /// `gs_is_compressed_format`: stored as 4x4 blocks.
    pub fn compressed(self) -> bool {
        (GS_DXT1..=GS_DXT5).contains(&self.raw)
    }

    /// `gs_generalize_format`: the same for the linear and the sRGB form.
    pub fn general(self) -> c_int {
        match self.raw {
            GS_RGBA_UNORM => GS_RGBA,
            GS_BGRX_UNORM => GS_BGRX,
            GS_BGRA_UNORM => GS_BGRA,
            raw => raw,
        }
    }

    /// `gl_compressed_pitch`: the bytes of a row of blocks, partial ones
    /// included.
    pub fn compressed_pitch(self, width: u32) -> u32 {
        (width.wrapping_add(3) / 4).wrapping_mul(self.bits_per_pixel * 2)
    }

    /// `gl_compressed_size`
    pub fn compressed_size(self, width: u32, height: u32) -> u32 {
        self.compressed_pitch(width)
            .wrapping_mul(height.wrapping_add(3) / 4)
    }

    /// The bytes of `width` pixels, with each row on a 4 byte boundary.
    pub fn pitch(self, width: u32) -> u32 {
        (width.wrapping_mul(self.bits_per_pixel) / 8).wrapping_add(3) & !3
    }
}

/// `gs_get_total_levels`: the levels down to one pixel.
pub fn total_levels(width: u32, height: u32, depth: u32) -> u32 {
    width.max(height).max(depth).max(1).ilog2() + 1
}
