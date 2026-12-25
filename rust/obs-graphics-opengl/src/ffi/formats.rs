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
    pub fn new(raw: c_int) -> Self {
        todo!()
    }

    /// `gs_is_compressed_format`: stored as 4x4 blocks.
    pub fn compressed(self) -> bool {
        todo!()
    }

    /// `gs_generalize_format`: the same for the linear and the sRGB form.
    pub fn general(self) -> c_int {
        todo!()
    }

    /// `gl_compressed_pitch`: the bytes of a row of blocks, partial ones
    /// included.
    pub fn compressed_pitch(self, width: u32) -> u32 {
        todo!()
    }

    /// `gl_compressed_size`
    pub fn compressed_size(self, width: u32, height: u32) -> u32 {
        todo!()
    }

    /// The bytes of `width` pixels, with each row on a 4 byte boundary.
    pub fn pitch(self, width: u32) -> u32 {
        todo!()
    }
}

/// `gs_get_total_levels`: the levels down to one pixel.
pub fn total_levels(width: u32, height: u32, depth: u32) -> u32 {
    todo!()
}
