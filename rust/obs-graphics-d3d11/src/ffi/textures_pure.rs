//! Pure, device-free helpers of the D3D11 2D-texture, sampler, stage-surface,
//! copy/stage, render-state and projection exports: the format and state
//! converters, the C state bags and their transitions, the D3D11 descriptor
//! builders, the initial-data pitch math, copy/stage validation, projection
//! matrices, viewport packing, the scalar render-target view shape and the
//! verbatim log strings from `libobs-d3d11/d3d11-subsystem.hpp`,
//! `libobs-d3d11/d3d11-subsystem.cpp.hpp`, `libobs-d3d11/d3d11-texture2d.cpp.hpp`,
//! `libobs-d3d11/d3d11-samplerstate.cpp.hpp` and
//! `libobs-d3d11/d3d11-stagesurf.cpp.hpp`.
//!
//! Only `core` is used here: no sibling or crate imports, no `#[no_mangle]`
//! and no `unsafe`. `rust/obs-graphics-d3d11/tests/d3d11/pure.rs` includes
//! this exact file with `#[path]` so Tier 1 tests call the production code
//! without linking the crate rlib, whose exports CGU would duplicate the
//! `obs-graphics` and `obs-c-oracle` symbols in `obs-tests-graphics`.
//! The pipeline-state tracker this slice extends lives in `swapchain_pure.rs`,
//! which #7422 already included the same way; its new methods are Tier 1
//! tested through that module.
#![allow(non_camel_case_types, reason = "names mirror the C headers verbatim")]

use core::ffi::{CStr, c_int, c_void};

/// `GS_MAX_TEXTURES` (`libobs/graphics/graphics.h:37`).
pub const GS_MAX_TEXTURES: usize = 8;

/// `enum gs_color_format` of `libobs/graphics/graphics.h`.
pub type gs_color_format = c_int;
/// `enum gs_texture_type` of `libobs/graphics/graphics.h`.
pub type gs_texture_type = c_int;
/// `enum gs_cull_mode` of `libobs/graphics/graphics.h`.
pub type gs_cull_mode = c_int;
/// `enum gs_depth_test` of `libobs/graphics/graphics.h`.
pub type gs_depth_test = c_int;
/// `enum gs_stencil_side` of `libobs/graphics/graphics.h`.
pub type gs_stencil_side = c_int;
/// `enum gs_stencil_op_type` of `libobs/graphics/graphics.h`.
pub type gs_stencil_op_type = c_int;
/// `enum gs_sample_filter` of `libobs/graphics/graphics.h`.
pub type gs_sample_filter = c_int;
/// `enum gs_address_mode` of `libobs/graphics/graphics.h`.
pub type gs_address_mode = c_int;
/// `enum gs_blend_type` of `libobs/graphics/graphics.h`.
pub type gs_blend_type = c_int;
/// `enum gs_blend_op_type` of `libobs/graphics/graphics.h`.
pub type gs_blend_op_type = c_int;
/// `enum gs_draw_mode` of `libobs/graphics/graphics.h`.
pub type gs_draw_mode = c_int;

/// `enum gs_color_format` values (`libobs/graphics/graphics.h:56-80`).
pub const GS_UNKNOWN: gs_color_format = 0;
pub const GS_A8: gs_color_format = 1;
pub const GS_R8: gs_color_format = 2;
pub const GS_RGBA: gs_color_format = 3;
pub const GS_BGRX: gs_color_format = 4;
pub const GS_BGRA: gs_color_format = 5;
pub const GS_R10G10B10A2: gs_color_format = 6;
pub const GS_RGBA16: gs_color_format = 7;
pub const GS_R16: gs_color_format = 8;
pub const GS_RGBA16F: gs_color_format = 9;
pub const GS_RGBA32F: gs_color_format = 10;
pub const GS_RG16F: gs_color_format = 11;
pub const GS_RG32F: gs_color_format = 12;
pub const GS_R16F: gs_color_format = 13;
pub const GS_R32F: gs_color_format = 14;
pub const GS_DXT1: gs_color_format = 15;
pub const GS_DXT3: gs_color_format = 16;
pub const GS_DXT5: gs_color_format = 17;
pub const GS_R8G8: gs_color_format = 18;
pub const GS_RGBA_UNORM: gs_color_format = 19;
pub const GS_BGRX_UNORM: gs_color_format = 20;
pub const GS_BGRA_UNORM: gs_color_format = 21;
pub const GS_RG16: gs_color_format = 22;

/// `enum gs_texture_type` values (`libobs/graphics/graphics.h:185-189`).
pub const GS_TEXTURE_2D: gs_texture_type = 0;
pub const GS_TEXTURE_3D: gs_texture_type = 1;
pub const GS_TEXTURE_CUBE: gs_texture_type = 2;

/// `enum gs_cull_mode` values (`libobs/graphics/graphics.h:102-106`).
pub const GS_BACK: gs_cull_mode = 0;
pub const GS_FRONT: gs_cull_mode = 1;
pub const GS_NEITHER: gs_cull_mode = 2;

/// `enum gs_depth_test` values (`libobs/graphics/graphics.h:130-139`).
pub const GS_NEVER: gs_depth_test = 0;
pub const GS_LESS: gs_depth_test = 1;
pub const GS_LEQUAL: gs_depth_test = 2;
pub const GS_EQUAL: gs_depth_test = 3;
pub const GS_GEQUAL: gs_depth_test = 4;
pub const GS_GREATER: gs_depth_test = 5;
pub const GS_NOTEQUAL: gs_depth_test = 6;
pub const GS_ALWAYS: gs_depth_test = 7;

/// `enum gs_stencil_side` values (`libobs/graphics/graphics.h:141-145`).
pub const GS_STENCIL_FRONT: gs_stencil_side = 1;
pub const GS_STENCIL_BACK: gs_stencil_side = 2;
pub const GS_STENCIL_BOTH: gs_stencil_side = 3;

/// `enum gs_stencil_op_type` values (`libobs/graphics/graphics.h:147-154`).
pub const GS_KEEP: gs_stencil_op_type = 0;
pub const GS_ZERO: gs_stencil_op_type = 1;
pub const GS_REPLACE: gs_stencil_op_type = 2;
pub const GS_INCR: gs_stencil_op_type = 3;
pub const GS_DECR: gs_stencil_op_type = 4;
pub const GS_INVERT: gs_stencil_op_type = 5;

/// `enum gs_sample_filter` values (`libobs/graphics/graphics.h:165-175`).
pub const GS_FILTER_POINT: gs_sample_filter = 0;
pub const GS_FILTER_LINEAR: gs_sample_filter = 1;
pub const GS_FILTER_ANISOTROPIC: gs_sample_filter = 2;
pub const GS_FILTER_MIN_MAG_POINT_MIP_LINEAR: gs_sample_filter = 3;
pub const GS_FILTER_MIN_POINT_MAG_LINEAR_MIP_POINT: gs_sample_filter = 4;
pub const GS_FILTER_MIN_POINT_MAG_MIP_LINEAR: gs_sample_filter = 5;
pub const GS_FILTER_MIN_LINEAR_MAG_MIP_POINT: gs_sample_filter = 6;
pub const GS_FILTER_MIN_LINEAR_MAG_POINT_MIP_LINEAR: gs_sample_filter = 7;
pub const GS_FILTER_MIN_MAG_LINEAR_MIP_POINT: gs_sample_filter = 8;

/// `enum gs_address_mode` values (`libobs/graphics/graphics.h:177-183`).
pub const GS_ADDRESS_CLAMP: gs_address_mode = 0;
pub const GS_ADDRESS_WRAP: gs_address_mode = 1;
pub const GS_ADDRESS_MIRROR: gs_address_mode = 2;
pub const GS_ADDRESS_BORDER: gs_address_mode = 3;
pub const GS_ADDRESS_MIRRORONCE: gs_address_mode = 4;

/// `enum gs_blend_type` values (`libobs/graphics/graphics.h:108-120`).
pub const GS_BLEND_ZERO: gs_blend_type = 0;
pub const GS_BLEND_ONE: gs_blend_type = 1;
pub const GS_BLEND_SRCCOLOR: gs_blend_type = 2;
pub const GS_BLEND_INVSRCCOLOR: gs_blend_type = 3;
pub const GS_BLEND_SRCALPHA: gs_blend_type = 4;
pub const GS_BLEND_INVSRCALPHA: gs_blend_type = 5;
pub const GS_BLEND_DSTCOLOR: gs_blend_type = 6;
pub const GS_BLEND_INVDSTCOLOR: gs_blend_type = 7;
pub const GS_BLEND_DSTALPHA: gs_blend_type = 8;
pub const GS_BLEND_INVDSTALPHA: gs_blend_type = 9;
pub const GS_BLEND_SRCALPHASAT: gs_blend_type = 10;

/// `enum gs_blend_op_type` values (`libobs/graphics/graphics.h:122-128`).
pub const GS_BLEND_OP_ADD: gs_blend_op_type = 0;
pub const GS_BLEND_OP_SUBTRACT: gs_blend_op_type = 1;
pub const GS_BLEND_OP_REVERSE_SUBTRACT: gs_blend_op_type = 2;
pub const GS_BLEND_OP_MIN: gs_blend_op_type = 3;
pub const GS_BLEND_OP_MAX: gs_blend_op_type = 4;

/// `enum gs_draw_mode` values (`libobs/graphics/graphics.h:48-54`).
pub const GS_POINTS: gs_draw_mode = 0;
pub const GS_LINES: gs_draw_mode = 1;
pub const GS_LINESTRIP: gs_draw_mode = 2;
pub const GS_TRIS: gs_draw_mode = 3;
pub const GS_TRISTRIP: gs_draw_mode = 4;

/// Texture flags (`libobs/graphics/graphics.h:462-470`).
pub const GS_BUILD_MIPMAPS: u32 = 1 << 0;
pub const GS_DYNAMIC: u32 = 1 << 1;
pub const GS_RENDER_TARGET: u32 = 1 << 2;
pub const GS_SHARED_TEX: u32 = 1 << 5;
pub const GS_SHARED_KM_TEX: u32 = 1 << 6;
pub const GS_SHARED_FLAGS: u32 = GS_SHARED_TEX | GS_SHARED_KM_TEX;

/// `GS_INVALID_HANDLE` (`libobs/graphics/graphics.h:865`).
pub const GS_INVALID_HANDLE: u32 = u32::MAX;

/// `DXGI_FORMAT` values (dxgi.h, `shared/dxgiformat.h`).
pub const DXGI_FORMAT_UNKNOWN: i32 = 0;
pub const DXGI_FORMAT_R32G32B32A32_FLOAT: i32 = 2;
pub const DXGI_FORMAT_R16G16B16A16_FLOAT: i32 = 10;
pub const DXGI_FORMAT_R16G16B16A16_UNORM: i32 = 11;
pub const DXGI_FORMAT_R32G32_FLOAT: i32 = 16;
pub const DXGI_FORMAT_R10G10B10A2_UNORM: i32 = 24;
pub const DXGI_FORMAT_R8G8B8A8_TYPELESS: i32 = 27;
pub const DXGI_FORMAT_R8G8B8A8_UNORM: i32 = 28;
pub const DXGI_FORMAT_R8G8B8A8_UNORM_SRGB: i32 = 29;
pub const DXGI_FORMAT_R16G16_FLOAT: i32 = 34;
pub const DXGI_FORMAT_R16G16_UNORM: i32 = 35;
pub const DXGI_FORMAT_R32_FLOAT: i32 = 41;
pub const DXGI_FORMAT_R8G8_UNORM: i32 = 49;
pub const DXGI_FORMAT_R16_FLOAT: i32 = 54;
pub const DXGI_FORMAT_R16_UNORM: i32 = 56;
pub const DXGI_FORMAT_R8_UNORM: i32 = 61;
pub const DXGI_FORMAT_A8_UNORM: i32 = 65;
pub const DXGI_FORMAT_BC1_UNORM: i32 = 71;
pub const DXGI_FORMAT_BC2_UNORM: i32 = 74;
pub const DXGI_FORMAT_BC3_UNORM: i32 = 77;
pub const DXGI_FORMAT_B8G8R8A8_UNORM: i32 = 87;
pub const DXGI_FORMAT_B8G8R8X8_UNORM: i32 = 88;
pub const DXGI_FORMAT_B8G8R8A8_TYPELESS: i32 = 90;
pub const DXGI_FORMAT_B8G8R8A8_UNORM_SRGB: i32 = 91;
pub const DXGI_FORMAT_B8G8R8X8_TYPELESS: i32 = 92;
pub const DXGI_FORMAT_B8G8R8X8_UNORM_SRGB: i32 = 93;

/// D3D11 constants (d3d11.h) used by the descriptor builders.
pub const D3D11_USAGE_DEFAULT: u32 = 0;
pub const D3D11_USAGE_DYNAMIC: u32 = 2;
pub const D3D11_USAGE_STAGING: u32 = 3;
pub const D3D11_BIND_SHADER_RESOURCE: u32 = 0x8;
pub const D3D11_BIND_RENDER_TARGET: u32 = 0x20;
pub const D3D11_CPU_ACCESS_WRITE: u32 = 0x1_0000;
pub const D3D11_CPU_ACCESS_READ: u32 = 0x2_0000;
pub const D3D11_RESOURCE_MISC_SHARED: u32 = 0x2;
pub const D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX: u32 = 0x100;
pub const D3D11_RESOURCE_PRIORITY_MAXIMUM: u32 = 0xc800_0000;
pub const INFINITE: u32 = u32::MAX;
pub const D3D11_FILTER_MIN_MAG_MIP_POINT: i32 = 0;
pub const D3D11_FILTER_MIN_MAG_POINT_MIP_LINEAR: i32 = 1;
pub const D3D11_FILTER_MIN_POINT_MAG_LINEAR_MIP_POINT: i32 = 4;
pub const D3D11_FILTER_MIN_POINT_MAG_MIP_LINEAR: i32 = 5;
pub const D3D11_FILTER_MIN_LINEAR_MAG_MIP_POINT: i32 = 16;
pub const D3D11_FILTER_MIN_LINEAR_MAG_POINT_MIP_LINEAR: i32 = 17;
pub const D3D11_FILTER_MIN_MAG_LINEAR_MIP_POINT: i32 = 20;
pub const D3D11_FILTER_MIN_MAG_MIP_LINEAR: i32 = 21;
pub const D3D11_FILTER_ANISOTROPIC: i32 = 85;
pub const D3D11_TEXTURE_ADDRESS_WRAP: i32 = 1;
pub const D3D11_TEXTURE_ADDRESS_MIRROR: i32 = 2;
pub const D3D11_TEXTURE_ADDRESS_CLAMP: i32 = 3;
pub const D3D11_TEXTURE_ADDRESS_BORDER: i32 = 4;
pub const D3D11_TEXTURE_ADDRESS_MIRROR_ONCE: i32 = 5;
pub const D3D11_COMPARISON_NEVER: i32 = 1;
pub const D3D11_COMPARISON_LESS: i32 = 2;
pub const D3D11_COMPARISON_EQUAL: i32 = 3;
pub const D3D11_COMPARISON_LESS_EQUAL: i32 = 4;
pub const D3D11_COMPARISON_GREATER: i32 = 5;
pub const D3D11_COMPARISON_NOT_EQUAL: i32 = 6;
pub const D3D11_COMPARISON_GREATER_EQUAL: i32 = 7;
pub const D3D11_COMPARISON_ALWAYS: i32 = 8;
pub const D3D11_STENCIL_OP_KEEP: i32 = 1;
pub const D3D11_STENCIL_OP_ZERO: i32 = 2;
pub const D3D11_STENCIL_OP_REPLACE: i32 = 3;
pub const D3D11_STENCIL_OP_INVERT: i32 = 6;
pub const D3D11_STENCIL_OP_INCR: i32 = 7;
pub const D3D11_STENCIL_OP_DECR: i32 = 8;
pub const D3D11_DEPTH_WRITE_MASK_ZERO: u32 = 0;
pub const D3D11_DEPTH_WRITE_MASK_ALL: u32 = 1;
pub const D3D11_DEFAULT_STENCIL_READ_MASK: u8 = 0xff;
pub const D3D11_DEFAULT_STENCIL_WRITE_MASK: u8 = 0xff;
pub const D3D11_CULL_NONE: i32 = 1;
pub const D3D11_CULL_FRONT: i32 = 2;
pub const D3D11_CULL_BACK: i32 = 3;
pub const D3D11_FILL_SOLID: i32 = 3;
pub const D3D11_BLEND_ZERO: i32 = 1;
pub const D3D11_BLEND_ONE: i32 = 2;
pub const D3D11_BLEND_SRC_COLOR: i32 = 3;
pub const D3D11_BLEND_INV_SRC_COLOR: i32 = 4;
pub const D3D11_BLEND_SRC_ALPHA: i32 = 5;
pub const D3D11_BLEND_INV_SRC_ALPHA: i32 = 6;
pub const D3D11_BLEND_DEST_ALPHA: i32 = 7;
pub const D3D11_BLEND_INV_DEST_ALPHA: i32 = 8;
pub const D3D11_BLEND_DEST_COLOR: i32 = 9;
pub const D3D11_BLEND_INV_DEST_COLOR: i32 = 10;
pub const D3D11_BLEND_SRC_ALPHA_SAT: i32 = 11;
pub const D3D11_BLEND_OP_ADD: i32 = 1;
pub const D3D11_BLEND_OP_SUBTRACT: i32 = 2;
pub const D3D11_BLEND_OP_REV_SUBTRACT: i32 = 3;
pub const D3D11_BLEND_OP_MIN: i32 = 4;
pub const D3D11_BLEND_OP_MAX: i32 = 5;
pub const D3D11_COLOR_WRITE_ENABLE_RED: u8 = 1;
pub const D3D11_COLOR_WRITE_ENABLE_GREEN: u8 = 2;
pub const D3D11_COLOR_WRITE_ENABLE_BLUE: u8 = 4;
pub const D3D11_COLOR_WRITE_ENABLE_ALPHA: u8 = 8;
pub const D3D11_SRV_DIMENSION_TEXTURE2D: i32 = 4;
pub const D3D11_RTV_DIMENSION_TEXTURE2D: i32 = 4;
pub const D3D11_MAP_READ: i32 = 1;
pub const D3D11_MAP_WRITE_DISCARD: i32 = 4;
pub const D3D11_PRIMITIVE_TOPOLOGY_POINTLIST: i32 = 1;
pub const D3D11_PRIMITIVE_TOPOLOGY_LINELIST: i32 = 2;
pub const D3D11_PRIMITIVE_TOPOLOGY_LINESTRIP: i32 = 3;
pub const D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST: i32 = 4;
pub const D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP: i32 = 5;

/// `struct gs_sampler_info` of `libobs/graphics/graphics.h:242-249`;
/// `exports.rs` re-exports this layout for the export signatures.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct gs_sampler_info {
    pub filter: gs_sample_filter,
    pub address_u: gs_address_mode,
    pub address_v: gs_address_mode,
    pub address_w: gs_address_mode,
    pub max_anisotropy: c_int,
    pub border_color: u32,
}

/// `struct gs_rect` of `libobs/graphics/graphics.h:258-263`; `exports.rs`
/// re-exports this layout, and `DeviceState::viewport` stores one.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct gs_rect {
    pub x: c_int,
    pub y: c_int,
    pub cx: c_int,
    pub cy: c_int,
}

const _: () = {
    assert!(core::mem::size_of::<gs_sampler_info>() == 24);
    assert!(core::mem::offset_of!(gs_sampler_info, filter) == 0);
    assert!(core::mem::offset_of!(gs_sampler_info, address_u) == 4);
    assert!(core::mem::offset_of!(gs_sampler_info, address_v) == 8);
    assert!(core::mem::offset_of!(gs_sampler_info, address_w) == 12);
    assert!(core::mem::offset_of!(gs_sampler_info, max_anisotropy) == 16);
    assert!(core::mem::offset_of!(gs_sampler_info, border_color) == 20);
    assert!(core::mem::size_of::<gs_rect>() == 16);
    assert!(core::mem::offset_of!(gs_rect, x) == 0);
    assert!(core::mem::offset_of!(gs_rect, y) == 4);
    assert!(core::mem::offset_of!(gs_rect, cx) == 8);
    assert!(core::mem::offset_of!(gs_rect, cy) == 12);
};

/// `DXGI_SAMPLE_DESC` (dxgi.h).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DxgiSampleDesc {
    pub count: u32,
    pub quality: u32,
}

/// `D3D11_TEXTURE2D_DESC` (d3d11.h), filled by `InitTexture`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct D3d11Texture2DDesc {
    pub width: u32,
    pub height: u32,
    pub mip_levels: u32,
    pub array_size: u32,
    pub format: i32,
    pub sample_desc: DxgiSampleDesc,
    pub usage: u32,
    pub bind_flags: u32,
    pub cpu_access_flags: u32,
    pub misc_flags: u32,
}

/// `D3D11_SUBRESOURCE_DATA` (d3d11.h) for the copied initial data.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct D3d11SubresourceData {
    pub sys_mem: *const c_void,
    pub sys_mem_pitch: u32,
    pub sys_mem_slice_pitch: u32,
}

/// `D3D11_MAPPED_SUBRESOURCE` (d3d11.h) filled by `Map`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct D3d11MappedSubresource {
    pub data: *mut c_void,
    pub row_pitch: u32,
    pub depth_pitch: u32,
}

/// `D3D11_SHADER_RESOURCE_VIEW_DESC` (d3d11.h); only the `Texture2D`
/// union arm is written.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct D3d11ShaderResourceViewDesc {
    pub format: i32,
    pub view_dimension: i32,
    pub most_detailed_mip: u32,
    pub mip_levels: u32,
    pub pad: [u32; 2],
}

/// `D3D11_RENDER_TARGET_VIEW_DESC` (d3d11.h); only `Texture2D.MipSlice`
/// is written.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct D3d11RenderTargetViewDesc {
    pub format: i32,
    pub view_dimension: i32,
    pub mip_slice: u32,
    pub pad: [u32; 2],
}

/// `D3D11_SAMPLER_DESC` (d3d11.h).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct D3d11SamplerDesc {
    pub filter: i32,
    pub address_u: i32,
    pub address_v: i32,
    pub address_w: i32,
    pub mip_lod_bias: f32,
    pub max_anisotropy: u32,
    pub comparison_func: i32,
    pub border_color: [f32; 4],
    pub min_lod: f32,
    pub max_lod: f32,
}

/// `D3D11_DEPTH_STENCILOP_DESC` (d3d11.h).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct D3d11DepthStencilOpDesc {
    pub stencil_fail_op: i32,
    pub stencil_depth_fail_op: i32,
    pub stencil_pass_op: i32,
    pub stencil_func: i32,
}

/// `D3D11_DEPTH_STENCIL_DESC` (d3d11.h).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct D3d11DepthStencilDesc {
    pub depth_enable: i32,
    pub depth_write_mask: u32,
    pub depth_func: i32,
    pub stencil_enable: i32,
    pub stencil_read_mask: u8,
    pub stencil_write_mask: u8,
    pub pad: [u8; 2],
    pub front_face: D3d11DepthStencilOpDesc,
    pub back_face: D3d11DepthStencilOpDesc,
}

/// `D3D11_RASTERIZER_DESC` (d3d11.h).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct D3d11RasterizerDesc {
    pub fill_mode: i32,
    pub cull_mode: i32,
    pub front_counter_clockwise: i32,
    pub depth_bias: i32,
    pub depth_bias_clamp: f32,
    pub slope_scaled_depth_bias: f32,
    pub depth_clip_enable: i32,
    pub scissor_enable: i32,
    pub multisample_enable: i32,
    pub antialiased_line_enable: i32,
}

/// `D3D11_RENDER_TARGET_BLEND_DESC` (d3d11.h).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct D3d11RenderTargetBlendDesc {
    pub blend_enable: i32,
    pub src_blend: i32,
    pub dest_blend: i32,
    pub blend_op: i32,
    pub src_blend_alpha: i32,
    pub dest_blend_alpha: i32,
    pub blend_op_alpha: i32,
    pub render_target_write_mask: u8,
    pub pad: [u8; 3],
}

/// `D3D11_BLEND_DESC` (d3d11.h).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct D3d11BlendDesc {
    pub alpha_to_coverage_enable: i32,
    pub independent_blend_enable: i32,
    pub render_target: [D3d11RenderTargetBlendDesc; 8],
}

/// `D3D11_VIEWPORT` (d3d11.h).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct D3d11Viewport {
    pub top_left_x: f32,
    pub top_left_y: f32,
    pub width: f32,
    pub height: f32,
    pub min_depth: f32,
    pub max_depth: f32,
}

/// `D3D11_BOX` (d3d11.h).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct D3d11Box {
    pub left: u32,
    pub top: u32,
    pub front: u32,
    pub right: u32,
    pub bottom: u32,
    pub back: u32,
}

/// `D3D11_RECT` / `RECT` (windef.h).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct D3d11Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

const _: () = {
    assert!(core::mem::size_of::<DxgiSampleDesc>() == 8);
    assert!(core::mem::size_of::<D3d11Texture2DDesc>() == 44);
    assert!(core::mem::offset_of!(D3d11Texture2DDesc, format) == 16);
    assert!(core::mem::offset_of!(D3d11Texture2DDesc, sample_desc) == 20);
    assert!(core::mem::offset_of!(D3d11Texture2DDesc, usage) == 28);
    assert!(core::mem::offset_of!(D3d11Texture2DDesc, bind_flags) == 32);
    assert!(core::mem::offset_of!(D3d11Texture2DDesc, cpu_access_flags) == 36);
    assert!(core::mem::offset_of!(D3d11Texture2DDesc, misc_flags) == 40);
    assert!(core::mem::size_of::<D3d11ShaderResourceViewDesc>() == 24);
    assert!(core::mem::offset_of!(D3d11ShaderResourceViewDesc, most_detailed_mip) == 8);
    assert!(core::mem::size_of::<D3d11RenderTargetViewDesc>() == 20);
    assert!(core::mem::offset_of!(D3d11RenderTargetViewDesc, mip_slice) == 8);
    assert!(core::mem::size_of::<D3d11SamplerDesc>() == 52);
    assert!(core::mem::offset_of!(D3d11SamplerDesc, border_color) == 28);
    assert!(core::mem::offset_of!(D3d11SamplerDesc, max_lod) == 48);
    assert!(core::mem::size_of::<D3d11DepthStencilOpDesc>() == 16);
    assert!(core::mem::size_of::<D3d11DepthStencilDesc>() == 52);
    assert!(core::mem::offset_of!(D3d11DepthStencilDesc, stencil_read_mask) == 16);
    assert!(core::mem::offset_of!(D3d11DepthStencilDesc, front_face) == 20);
    assert!(core::mem::offset_of!(D3d11DepthStencilDesc, back_face) == 36);
    assert!(core::mem::size_of::<D3d11RasterizerDesc>() == 40);
    assert!(core::mem::size_of::<D3d11RenderTargetBlendDesc>() == 32);
    assert!(core::mem::offset_of!(D3d11RenderTargetBlendDesc, render_target_write_mask) == 28);
    assert!(core::mem::size_of::<D3d11BlendDesc>() == 264);
    assert!(core::mem::offset_of!(D3d11BlendDesc, render_target) == 8);
    assert!(core::mem::size_of::<D3d11Viewport>() == 24);
    assert!(core::mem::size_of::<D3d11Box>() == 24);
    assert!(core::mem::size_of::<D3d11Rect>() == 16);
};
#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(core::mem::size_of::<D3d11SubresourceData>() == 16);
    assert!(core::mem::size_of::<D3d11MappedSubresource>() == 16);
};
#[cfg(target_pointer_width = "32")]
const _: () = {
    assert!(core::mem::size_of::<D3d11SubresourceData>() == 12);
    assert!(core::mem::size_of::<D3d11MappedSubresource>() == 12);
};

/// `ConvertGSTextureFormatResource` (`d3d11-subsystem.hpp:66-118`).
pub fn convert_gs_texture_format_resource(format: gs_color_format) -> i32 {
    match format {
        GS_UNKNOWN => DXGI_FORMAT_UNKNOWN,
        GS_A8 => DXGI_FORMAT_A8_UNORM,
        GS_R8 => DXGI_FORMAT_R8_UNORM,
        GS_RGBA => DXGI_FORMAT_R8G8B8A8_TYPELESS,
        GS_BGRX => DXGI_FORMAT_B8G8R8X8_TYPELESS,
        GS_BGRA => DXGI_FORMAT_B8G8R8A8_TYPELESS,
        GS_R10G10B10A2 => DXGI_FORMAT_R10G10B10A2_UNORM,
        GS_RGBA16 => DXGI_FORMAT_R16G16B16A16_UNORM,
        GS_R16 => DXGI_FORMAT_R16_UNORM,
        GS_RGBA16F => DXGI_FORMAT_R16G16B16A16_FLOAT,
        GS_RGBA32F => DXGI_FORMAT_R32G32B32A32_FLOAT,
        GS_RG16F => DXGI_FORMAT_R16G16_FLOAT,
        GS_RG32F => DXGI_FORMAT_R32G32_FLOAT,
        GS_R16F => DXGI_FORMAT_R16_FLOAT,
        GS_R32F => DXGI_FORMAT_R32_FLOAT,
        GS_DXT1 => DXGI_FORMAT_BC1_UNORM,
        GS_DXT3 => DXGI_FORMAT_BC2_UNORM,
        GS_DXT5 => DXGI_FORMAT_BC3_UNORM,
        GS_R8G8 => DXGI_FORMAT_R8G8_UNORM,
        GS_RGBA_UNORM => DXGI_FORMAT_R8G8B8A8_UNORM,
        GS_BGRX_UNORM => DXGI_FORMAT_B8G8R8X8_UNORM,
        GS_BGRA_UNORM => DXGI_FORMAT_B8G8R8A8_UNORM,
        GS_RG16 => DXGI_FORMAT_R16G16_UNORM,
        _ => DXGI_FORMAT_UNKNOWN,
    }
}

/// `ConvertGSTextureFormatView` (`d3d11-subsystem.hpp:120-132`).
pub fn convert_gs_texture_format_view(format: gs_color_format) -> i32 {
    match format {
        GS_RGBA => DXGI_FORMAT_R8G8B8A8_UNORM,
        GS_BGRX => DXGI_FORMAT_B8G8R8X8_UNORM,
        GS_BGRA => DXGI_FORMAT_B8G8R8A8_UNORM,
        _ => convert_gs_texture_format_resource(format),
    }
}

/// `ConvertGSTextureFormatViewLinear` (`d3d11-subsystem.hpp:134-146`).
pub fn convert_gs_texture_format_view_linear(format: gs_color_format) -> i32 {
    match format {
        GS_RGBA => DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
        GS_BGRX => DXGI_FORMAT_B8G8R8X8_UNORM_SRGB,
        GS_BGRA => DXGI_FORMAT_B8G8R8A8_UNORM_SRGB,
        _ => convert_gs_texture_format_resource(format),
    }
}

/// `ConvertDXGITextureFormat` (`d3d11-subsystem.hpp:148-198`). The three
/// sRGB formats are deliberately absent: C returns `GS_UNKNOWN` for them.
#[allow(
    dead_code,
    reason = "the NV12/rebuild slices consume this; Tier 1 characterizes it"
)]
pub fn convert_dxgi_texture_format(format: i32) -> gs_color_format {
    match format {
        DXGI_FORMAT_A8_UNORM => GS_A8,
        DXGI_FORMAT_R8_UNORM => GS_R8,
        DXGI_FORMAT_R8G8_UNORM => GS_R8G8,
        DXGI_FORMAT_R8G8B8A8_TYPELESS => GS_RGBA,
        DXGI_FORMAT_B8G8R8X8_TYPELESS => GS_BGRX,
        DXGI_FORMAT_B8G8R8A8_TYPELESS => GS_BGRA,
        DXGI_FORMAT_R10G10B10A2_UNORM => GS_R10G10B10A2,
        DXGI_FORMAT_R16G16B16A16_UNORM => GS_RGBA16,
        DXGI_FORMAT_R16_UNORM => GS_R16,
        DXGI_FORMAT_R16G16B16A16_FLOAT => GS_RGBA16F,
        DXGI_FORMAT_R32G32B32A32_FLOAT => GS_RGBA32F,
        DXGI_FORMAT_R16G16_FLOAT => GS_RG16F,
        DXGI_FORMAT_R32G32_FLOAT => GS_RG32F,
        DXGI_FORMAT_R16_FLOAT => GS_R16F,
        DXGI_FORMAT_R32_FLOAT => GS_R32F,
        DXGI_FORMAT_BC1_UNORM => GS_DXT1,
        DXGI_FORMAT_BC2_UNORM => GS_DXT3,
        DXGI_FORMAT_BC3_UNORM => GS_DXT5,
        DXGI_FORMAT_R8G8B8A8_UNORM => GS_RGBA_UNORM,
        DXGI_FORMAT_B8G8R8X8_UNORM => GS_BGRX_UNORM,
        DXGI_FORMAT_B8G8R8A8_UNORM => GS_BGRA_UNORM,
        DXGI_FORMAT_R16G16_UNORM => GS_RG16,
        _ => GS_UNKNOWN,
    }
}

/// `get_copy_compare_format` (`d3d11-subsystem.cpp.hpp:2293-2305`).
pub fn get_copy_compare_format(format: gs_color_format) -> i32 {
    match format {
        GS_RGBA_UNORM => DXGI_FORMAT_R8G8B8A8_TYPELESS,
        GS_BGRX_UNORM => DXGI_FORMAT_B8G8R8X8_TYPELESS,
        GS_BGRA_UNORM => DXGI_FORMAT_B8G8R8A8_TYPELESS,
        _ => convert_gs_texture_format_resource(format),
    }
}

/// `gs_get_format_bpp` (`libobs/graphics/graphics.h:926-962`): bits per pixel.
pub fn gs_get_format_bpp(format: gs_color_format) -> u32 {
    match format {
        GS_DXT1 => 4,
        GS_A8 | GS_R8 | GS_DXT3 | GS_DXT5 => 8,
        GS_R16 | GS_R16F | GS_R8G8 => 16,
        GS_RGBA | GS_BGRX | GS_BGRA | GS_R10G10B10A2 | GS_RG16F | GS_R32F | GS_RGBA_UNORM
        | GS_BGRX_UNORM | GS_BGRA_UNORM | GS_RG16 => 32,
        GS_RGBA16 | GS_RGBA16F | GS_RG32F => 64,
        GS_RGBA32F => 128,
        _ => 0,
    }
}

/// `gs_is_compressed_format` (`libobs/graphics/graphics.h:964-967`).
pub fn gs_is_compressed_format(format: gs_color_format) -> bool {
    format == GS_DXT1 || format == GS_DXT3 || format == GS_DXT5
}

/// `gs_get_total_levels` (`libobs/graphics/graphics.h:1009-1021`).
pub fn gs_get_total_levels(width: u32, height: u32, depth: u32) -> u32 {
    let mut size = width.max(height).max(depth);
    let mut levels = 1;
    while size > 1 {
        size /= 2;
        levels += 1;
    }
    levels
}

/// `ConvertGSDepthTest` (`d3d11-subsystem.hpp:218-240`).
pub fn convert_gs_depth_test(test: gs_depth_test) -> i32 {
    match test {
        GS_NEVER => D3D11_COMPARISON_NEVER,
        GS_LESS => D3D11_COMPARISON_LESS,
        GS_LEQUAL => D3D11_COMPARISON_LESS_EQUAL,
        GS_EQUAL => D3D11_COMPARISON_EQUAL,
        GS_GEQUAL => D3D11_COMPARISON_GREATER_EQUAL,
        GS_GREATER => D3D11_COMPARISON_GREATER,
        GS_NOTEQUAL => D3D11_COMPARISON_NOT_EQUAL,
        GS_ALWAYS => D3D11_COMPARISON_ALWAYS,
        _ => D3D11_COMPARISON_NEVER,
    }
}

/// `ConvertGSStencilOp` (`d3d11-subsystem.hpp:242-260`).
pub fn convert_gs_stencil_op(op: gs_stencil_op_type) -> i32 {
    match op {
        GS_KEEP => D3D11_STENCIL_OP_KEEP,
        GS_ZERO => D3D11_STENCIL_OP_ZERO,
        GS_REPLACE => D3D11_STENCIL_OP_REPLACE,
        GS_INCR => D3D11_STENCIL_OP_INCR,
        GS_DECR => D3D11_STENCIL_OP_DECR,
        GS_INVERT => D3D11_STENCIL_OP_INVERT,
        _ => D3D11_STENCIL_OP_KEEP,
    }
}

/// `ConvertGSBlendType` (`d3d11-subsystem.hpp:262-290`).
pub fn convert_gs_blend_type(kind: gs_blend_type) -> i32 {
    match kind {
        GS_BLEND_ZERO => D3D11_BLEND_ZERO,
        GS_BLEND_ONE => D3D11_BLEND_ONE,
        GS_BLEND_SRCCOLOR => D3D11_BLEND_SRC_COLOR,
        GS_BLEND_INVSRCCOLOR => D3D11_BLEND_INV_SRC_COLOR,
        GS_BLEND_SRCALPHA => D3D11_BLEND_SRC_ALPHA,
        GS_BLEND_INVSRCALPHA => D3D11_BLEND_INV_SRC_ALPHA,
        GS_BLEND_DSTCOLOR => D3D11_BLEND_DEST_COLOR,
        GS_BLEND_INVDSTCOLOR => D3D11_BLEND_INV_DEST_COLOR,
        GS_BLEND_DSTALPHA => D3D11_BLEND_DEST_ALPHA,
        GS_BLEND_INVDSTALPHA => D3D11_BLEND_INV_DEST_ALPHA,
        GS_BLEND_SRCALPHASAT => D3D11_BLEND_SRC_ALPHA_SAT,
        _ => D3D11_BLEND_ONE,
    }
}

/// `ConvertGSBlendOpType` (`d3d11-subsystem.hpp:292-308`).
pub fn convert_gs_blend_op_type(kind: gs_blend_op_type) -> i32 {
    match kind {
        GS_BLEND_OP_ADD => D3D11_BLEND_OP_ADD,
        GS_BLEND_OP_SUBTRACT => D3D11_BLEND_OP_SUBTRACT,
        GS_BLEND_OP_REVERSE_SUBTRACT => D3D11_BLEND_OP_REV_SUBTRACT,
        GS_BLEND_OP_MIN => D3D11_BLEND_OP_MIN,
        GS_BLEND_OP_MAX => D3D11_BLEND_OP_MAX,
        _ => D3D11_BLEND_OP_ADD,
    }
}

/// `ConvertGSCullMode` (`d3d11-subsystem.hpp:310-322`).
pub fn convert_gs_cull_mode(mode: gs_cull_mode) -> i32 {
    match mode {
        GS_BACK => D3D11_CULL_BACK,
        GS_FRONT => D3D11_CULL_FRONT,
        GS_NEITHER => D3D11_CULL_NONE,
        _ => D3D11_CULL_BACK,
    }
}

/// `ConvertGSTopology` (`d3d11-subsystem.hpp:324-340`). No scoped export
/// calls it: `device_draw` and `IASetPrimitiveTopology` are later slices.
#[allow(
    dead_code,
    reason = "the draw slice calls this; Tier 1 characterizes it now"
)]
pub fn convert_gs_topology(mode: gs_draw_mode) -> i32 {
    match mode {
        GS_POINTS => D3D11_PRIMITIVE_TOPOLOGY_POINTLIST,
        GS_LINES => D3D11_PRIMITIVE_TOPOLOGY_LINELIST,
        GS_LINESTRIP => D3D11_PRIMITIVE_TOPOLOGY_LINESTRIP,
        GS_TRIS => D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
        GS_TRISTRIP => D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
        _ => D3D11_PRIMITIVE_TOPOLOGY_POINTLIST,
    }
}

/// `ConvertGSAddressMode` (`d3d11-samplerstate.cpp.hpp:20-36`).
pub fn convert_gs_address_mode(mode: gs_address_mode) -> i32 {
    match mode {
        GS_ADDRESS_WRAP => D3D11_TEXTURE_ADDRESS_WRAP,
        GS_ADDRESS_CLAMP => D3D11_TEXTURE_ADDRESS_CLAMP,
        GS_ADDRESS_MIRROR => D3D11_TEXTURE_ADDRESS_MIRROR,
        GS_ADDRESS_BORDER => D3D11_TEXTURE_ADDRESS_BORDER,
        GS_ADDRESS_MIRRORONCE => D3D11_TEXTURE_ADDRESS_MIRROR_ONCE,
        _ => D3D11_TEXTURE_ADDRESS_WRAP,
    }
}

/// `ConvertGSFilter` (`d3d11-samplerstate.cpp.hpp:38-62`).
pub fn convert_gs_filter(filter: gs_sample_filter) -> i32 {
    match filter {
        GS_FILTER_POINT => D3D11_FILTER_MIN_MAG_MIP_POINT,
        GS_FILTER_LINEAR => D3D11_FILTER_MIN_MAG_MIP_LINEAR,
        GS_FILTER_MIN_MAG_POINT_MIP_LINEAR => D3D11_FILTER_MIN_MAG_POINT_MIP_LINEAR,
        GS_FILTER_MIN_POINT_MAG_LINEAR_MIP_POINT => D3D11_FILTER_MIN_POINT_MAG_LINEAR_MIP_POINT,
        GS_FILTER_MIN_POINT_MAG_MIP_LINEAR => D3D11_FILTER_MIN_POINT_MAG_MIP_LINEAR,
        GS_FILTER_MIN_LINEAR_MAG_MIP_POINT => D3D11_FILTER_MIN_LINEAR_MAG_MIP_POINT,
        GS_FILTER_MIN_LINEAR_MAG_POINT_MIP_LINEAR => D3D11_FILTER_MIN_LINEAR_MAG_POINT_MIP_LINEAR,
        GS_FILTER_MIN_MAG_LINEAR_MIP_POINT => D3D11_FILTER_MIN_MAG_LINEAR_MIP_POINT,
        GS_FILTER_ANISOTROPIC => D3D11_FILTER_ANISOTROPIC,
        _ => D3D11_FILTER_MIN_MAG_MIP_POINT,
    }
}

/// `vec4_from_rgba` (`libobs/graphics/vec4.h:214-219`): the u32's low-to-high
/// bytes are R, G, B, A, each divided by 255.0.
pub fn border_color_rgba(color: u32) -> [f32; 4] {
    [
        (color & 0xff) as f32 / 255.0,
        ((color >> 8) & 0xff) as f32 / 255.0,
        ((color >> 16) & 0xff) as f32 / 255.0,
        ((color >> 24) & 0xff) as f32 / 255.0,
    ]
}

/// `StencilSide` (`d3d11-subsystem.hpp:889-897`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StencilSide {
    pub test: gs_depth_test,
    pub fail: gs_stencil_op_type,
    pub zfail: gs_stencil_op_type,
    pub zpass: gs_stencil_op_type,
}

impl Default for StencilSide {
    fn default() -> Self {
        Self {
            test: GS_ALWAYS,
            fail: GS_KEEP,
            zfail: GS_KEEP,
            zpass: GS_KEEP,
        }
    }
}

/// `ZStencilState` (`d3d11-subsystem.hpp:898-933`), with the C constructor's
/// defaults.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZStencilState {
    pub depth_enabled: bool,
    pub depth_write_enabled: bool,
    pub depth_func: gs_depth_test,
    pub stencil_enabled: bool,
    pub stencil_write_enabled: bool,
    pub stencil_front: StencilSide,
    pub stencil_back: StencilSide,
}

impl Default for ZStencilState {
    fn default() -> Self {
        Self {
            depth_enabled: true,
            depth_write_enabled: true,
            depth_func: GS_LESS,
            stencil_enabled: false,
            stencil_write_enabled: true,
            stencil_front: StencilSide::default(),
            stencil_back: StencilSide::default(),
        }
    }
}

/// `RasterState` (`d3d11-subsystem.hpp:935-942`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RasterState {
    pub cull_mode: gs_cull_mode,
    pub scissor_enabled: bool,
}

impl Default for RasterState {
    fn default() -> Self {
        Self {
            cull_mode: GS_BACK,
            scissor_enabled: false,
        }
    }
}

/// `update_stencilside_test` (`d3d11-subsystem.cpp.hpp:2682-2690`).
pub fn update_stencilside_test(side: &mut StencilSide, test: gs_depth_test) -> bool {
    if side.test == test {
        return false;
    }
    side.test = test;
    true
}

/// `update_stencilside_op` (`d3d11-subsystem.cpp.hpp:2704-2715`).
pub fn update_stencilside_op(
    side: &mut StencilSide,
    fail: gs_stencil_op_type,
    zfail: gs_stencil_op_type,
    zpass: gs_stencil_op_type,
) -> bool {
    if side.fail == fail && side.zfail == zfail && side.zpass == zpass {
        return false;
    }
    side.fail = fail;
    side.zfail = zfail;
    side.zpass = zpass;
    true
}

impl ZStencilState {
    /// `device_enable_depth_test` (`cpp:2589-2597`).
    pub fn set_depth_test(&mut self, enable: bool) -> bool {
        if self.depth_enabled == enable {
            return false;
        }
        self.depth_enabled = enable;
        true
    }

    /// `device_enable_stencil_test` (`cpp:2599-2607`).
    pub fn set_stencil_test(&mut self, enable: bool) -> bool {
        if self.stencil_enabled == enable {
            return false;
        }
        self.stencil_enabled = enable;
        true
    }

    /// `device_enable_stencil_write` (`cpp:2609-2617`).
    pub fn set_stencil_write(&mut self, enable: bool) -> bool {
        if self.stencil_write_enabled == enable {
            return false;
        }
        self.stencil_write_enabled = enable;
        true
    }

    /// `device_depth_function` (`cpp:2672-2680`).
    pub fn set_depth_function(&mut self, test: gs_depth_test) -> bool {
        if self.depth_func == test {
            return false;
        }
        self.depth_func = test;
        true
    }

    /// `device_stencil_function` (`cpp:2692-2702`): the bitwise side test
    /// makes `GS_STENCIL_BOTH` update both sides.
    pub fn set_stencil_function(&mut self, side: gs_stencil_side, test: gs_depth_test) -> bool {
        let mut changed = false;
        if side & GS_STENCIL_FRONT != 0 {
            changed |= update_stencilside_test(&mut self.stencil_front, test);
        }
        if side & GS_STENCIL_BACK != 0 {
            changed |= update_stencilside_test(&mut self.stencil_back, test);
        }
        changed
    }

    /// `device_stencil_op` (`cpp:2717-2728`).
    pub fn set_stencil_op(
        &mut self,
        side: gs_stencil_side,
        fail: gs_stencil_op_type,
        zfail: gs_stencil_op_type,
        zpass: gs_stencil_op_type,
    ) -> bool {
        let mut changed = false;
        if side & GS_STENCIL_FRONT != 0 {
            changed |= update_stencilside_op(&mut self.stencil_front, fail, zfail, zpass);
        }
        if side & GS_STENCIL_BACK != 0 {
            changed |= update_stencilside_op(&mut self.stencil_back, fail, zfail, zpass);
        }
        changed
    }
}

impl RasterState {
    /// `device_set_cull_mode` (`cpp:2564-2572`).
    pub fn set_cull_mode(&mut self, mode: gs_cull_mode) -> bool {
        if self.cull_mode == mode {
            return false;
        }
        self.cull_mode = mode;
        true
    }

    /// `device_set_scissor_rect` (`cpp:2752-2767`) sets `rasterStateChanged`
    /// unconditionally, even for a NULL rect that only clears the flag.
    pub fn set_scissor(&mut self, enabled: bool) -> bool {
        self.scissor_enabled = enabled;
        true
    }
}

/// `ConvertStencilSide` (`d3d11-subsystem.cpp.hpp:684-690`).
pub fn convert_stencil_side(side: &StencilSide) -> D3d11DepthStencilOpDesc {
    D3d11DepthStencilOpDesc {
        stencil_fail_op: convert_gs_stencil_op(side.fail),
        stencil_depth_fail_op: convert_gs_stencil_op(side.zfail),
        stencil_pass_op: convert_gs_stencil_op(side.zpass),
        stencil_func: convert_gs_depth_test(side.test),
    }
}

/// `gs_device::AddZStencilState`'s descriptor (`cpp:692-717`). No D3D state
/// object is created in this slice: `UpdateZStencilState` is draw-time work.
#[allow(
    dead_code,
    reason = "the draw slice creates the state object; Tier 1 checks the desc"
)]
pub fn depth_stencil_desc(state: &ZStencilState) -> D3d11DepthStencilDesc {
    D3d11DepthStencilDesc {
        depth_enable: state.depth_enabled as i32,
        depth_write_mask: if state.depth_write_enabled {
            D3D11_DEPTH_WRITE_MASK_ALL
        } else {
            D3D11_DEPTH_WRITE_MASK_ZERO
        },
        depth_func: convert_gs_depth_test(state.depth_func),
        stencil_enable: state.stencil_enabled as i32,
        stencil_read_mask: D3D11_DEFAULT_STENCIL_READ_MASK,
        stencil_write_mask: if state.stencil_write_enabled {
            D3D11_DEFAULT_STENCIL_WRITE_MASK
        } else {
            0
        },
        pad: [0; 2],
        front_face: convert_stencil_side(&state.stencil_front),
        back_face: convert_stencil_side(&state.stencil_back),
    }
}

/// `gs_device::AddRasterState`'s descriptor (`cpp:719-743`).
#[allow(
    dead_code,
    reason = "the draw slice creates the state object; Tier 1 checks the desc"
)]
pub fn rasterizer_desc(state: &RasterState) -> D3d11RasterizerDesc {
    D3d11RasterizerDesc {
        fill_mode: D3D11_FILL_SOLID,
        cull_mode: convert_gs_cull_mode(state.cull_mode),
        front_counter_clockwise: 1,
        depth_bias: 0,
        depth_bias_clamp: 0.0,
        slope_scaled_depth_bias: 0.0,
        depth_clip_enable: 1,
        scissor_enable: state.scissor_enabled as i32,
        multisample_enable: 0,
        antialiased_line_enable: 0,
    }
}

/// `gs_device::AddBlendState`'s descriptor (`cpp:745-777`). Takes scalars
/// because this pure module cannot import `boot_path_pure::BlendState`.
#[allow(
    dead_code,
    reason = "the draw slice creates the state object; Tier 1 checks the desc"
)]
#[allow(
    clippy::too_many_arguments,
    reason = "mirrors AddBlendState's descriptor inputs one for one"
)]
pub fn blend_desc(
    blend_enabled: bool,
    src_factor_c: gs_blend_type,
    dest_factor_c: gs_blend_type,
    src_factor_a: gs_blend_type,
    dest_factor_a: gs_blend_type,
    blend_op: gs_blend_op_type,
    red: bool,
    green: bool,
    blue: bool,
    alpha: bool,
) -> D3d11BlendDesc {
    let target = D3d11RenderTargetBlendDesc {
        blend_enable: blend_enabled as i32,
        src_blend: convert_gs_blend_type(src_factor_c),
        dest_blend: convert_gs_blend_type(dest_factor_c),
        blend_op: convert_gs_blend_op_type(blend_op),
        src_blend_alpha: convert_gs_blend_type(src_factor_a),
        dest_blend_alpha: convert_gs_blend_type(dest_factor_a),
        blend_op_alpha: convert_gs_blend_op_type(blend_op),
        render_target_write_mask: (if red { D3D11_COLOR_WRITE_ENABLE_RED } else { 0 })
            | (if green {
                D3D11_COLOR_WRITE_ENABLE_GREEN
            } else {
                0
            })
            | (if blue {
                D3D11_COLOR_WRITE_ENABLE_BLUE
            } else {
                0
            })
            | (if alpha {
                D3D11_COLOR_WRITE_ENABLE_ALPHA
            } else {
                0
            }),
        pad: [0; 3],
    };
    D3d11BlendDesc {
        alpha_to_coverage_enable: 0,
        independent_blend_enable: 0,
        render_target: [target; 8],
    }
}

/// `gs_texture_2d::InitTexture`'s `td` (`d3d11-texture2d.cpp.hpp:104-131`),
/// for a plain 2D texture: no cube, two-plane or GDI branch.
pub fn texture2d_desc(
    width: u32,
    height: u32,
    dxgi_format_resource: i32,
    levels: u32,
    flags: u32,
) -> D3d11Texture2DDesc {
    let is_render_target = flags & GS_RENDER_TARGET != 0;
    let is_dynamic = flags & GS_DYNAMIC != 0;
    let gen_mipmaps = flags & GS_BUILD_MIPMAPS != 0;
    let mut bind_flags = D3D11_BIND_SHADER_RESOURCE;
    if is_render_target {
        bind_flags |= D3D11_BIND_RENDER_TARGET;
    }
    D3d11Texture2DDesc {
        width,
        height,
        mip_levels: if gen_mipmaps { 0 } else { levels },
        array_size: 1,
        format: dxgi_format_resource,
        sample_desc: DxgiSampleDesc {
            count: 1,
            quality: 0,
        },
        usage: if is_dynamic {
            D3D11_USAGE_DYNAMIC
        } else {
            D3D11_USAGE_DEFAULT
        },
        bind_flags,
        cpu_access_flags: if is_dynamic {
            D3D11_CPU_ACCESS_WRITE
        } else {
            0
        },
        misc_flags: if flags & GS_SHARED_KM_TEX != 0 {
            D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX
        } else if flags & GS_SHARED_TEX != 0 {
            D3D11_RESOURCE_MISC_SHARED
        } else {
            0
        },
    }
}

/// `gs_stage_surface`'s `td` (`d3d11-stagesurf.cpp.hpp:29-38`): a staging
/// texture with CPU read access and no bind flags.
pub fn staging_texture2d_desc(width: u32, height: u32, dxgi_format: i32) -> D3d11Texture2DDesc {
    D3d11Texture2DDesc {
        width,
        height,
        mip_levels: 1,
        array_size: 1,
        format: dxgi_format,
        sample_desc: DxgiSampleDesc {
            count: 1,
            quality: 0,
        },
        usage: D3D11_USAGE_STAGING,
        bind_flags: 0,
        cpu_access_flags: D3D11_CPU_ACCESS_READ,
        misc_flags: 0,
    }
}

/// The rebuild dispatch of C's object walk
/// (`d3d11-rebuild.cpp.hpp:525-532`): a texture with no paired partner
/// takes the plain `Rebuild`, a paired Y plane rebuilds the shared
/// allocation (which in turn rebuilds the UV plane), and the UV plane
/// itself is skipped because `RebuildPaired_Y` already handled it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairedRebuildAction {
    /// `gs_texture_2d::Rebuild`: no partner, create this texture's own
    /// resource.
    Plain,
    /// The chroma plane of a live pair: nothing to do.
    Skip,
    /// The luma plane of a live pair: `RebuildPaired_Y`.
    RebuildPairedY,
}

/// C's `gs_texture_2d` arm of `gs_device::Rebuild`
/// (`d3d11-rebuild.cpp.hpp:525-532`). An orphaned plane (its partner was
/// destroyed, which clears the back pointer) falls back to the plain path
/// instead of dereferencing a NULL partner.
pub fn paired_rebuild_action(
    chroma: bool,
    two_plane: bool,
    partner_alive: bool,
) -> PairedRebuildAction {
    if !partner_alive {
        return PairedRebuildAction::Plain;
    }
    if chroma {
        return PairedRebuildAction::Skip;
    }
    if two_plane {
        return PairedRebuildAction::RebuildPairedY;
    }
    PairedRebuildAction::Plain
}

/// `gs_texture_2d::InitResourceView`'s `viewDesc`
/// (`d3d11-texture2d.cpp.hpp:184-194`).
pub fn srv_desc(format: i32, levels: u32, gen_mipmaps: bool) -> D3d11ShaderResourceViewDesc {
    D3d11ShaderResourceViewDesc {
        format,
        view_dimension: D3D11_SRV_DIMENSION_TEXTURE2D,
        most_detailed_mip: 0,
        mip_levels: if gen_mipmaps || levels == 0 {
            u32::MAX
        } else {
            levels
        },
        pad: [0; 2],
    }
}

/// `gs_texture_2d::InitRenderTargets`'s `rtv`
/// (`d3d11-texture2d.cpp.hpp:218-221`).
pub fn rtv_desc(format: i32) -> D3d11RenderTargetViewDesc {
    D3d11RenderTargetViewDesc {
        format,
        view_dimension: D3D11_RTV_DIMENSION_TEXTURE2D,
        mip_slice: 0,
        pad: [0; 2],
    }
}

/// The cube arm of `gs_texture_2d` (`d3d11-subsystem.hpp:465-562`): the
/// oracle hard-codes six faces (`hpp:503-504`, `t2d:243`).
pub const CUBE_SIDES: usize = 6;
/// C's `renderTarget[6]` / `renderTargetLinear[6]` arrays
/// (`d3d11-subsystem.hpp:530-531`).
pub const MAX_RENDER_TARGETS: usize = 6;
/// `D3D11_SRV_DIMENSION_TEXTURECUBE` (`um/d3dcommon.h:326`).
pub const D3D11_SRV_DIMENSION_TEXTURECUBE: i32 = 9;
/// `D3D11_RTV_DIMENSION_TEXTURE2DARRAY` (`d3d11.h:1198`).
pub const D3D11_RTV_DIMENSION_TEXTURE2DARRAY: i32 = 5;
/// `D3D11_RESOURCE_MISC_TEXTURECUBE` (`d3d11.h:1253`).
pub const D3D11_RESOURCE_MISC_TEXTURECUBE: u32 = 0x4;

/// Which heap texture kind a `gs_texture_t` token names
/// (`d3d11-subsystem.hpp:350-364`): `GS_TEXTURE_3D` is the volume object,
/// everything else the `gs_texture_2d` object (plain 2D or cube).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureKind {
    TwoD,
    ThreeD,
}

/// `device_get_texture_type`'s dispatch (`cpp:1929-1932`): the stored type
/// selects the heap object behind the handle.
pub fn texture_kind(texture_type: gs_texture_type) -> TextureKind {
    if texture_type == GS_TEXTURE_3D {
        TextureKind::ThreeD
    } else {
        TextureKind::TwoD
    }
}

/// `gs_cubetexture_get_size` (`cpp:2938-2946`): the stored width for a
/// `GS_TEXTURE_CUBE`, `0` for anything else.
pub fn cube_size(texture_type: gs_texture_type, width: u32) -> u32 {
    if texture_type == GS_TEXTURE_CUBE {
        width
    } else {
        0
    }
}

/// `gs_cubetexture_get_color_format` (`cpp:2948-2956`): the stored format
/// for a `GS_TEXTURE_CUBE`, `GS_UNKNOWN` for anything else.
pub fn cube_format(texture_type: gs_texture_type, format: gs_color_format) -> gs_color_format {
    if texture_type == GS_TEXTURE_CUBE {
        format
    } else {
        GS_UNKNOWN
    }
}

/// `gs_texture_2d::InitTexture`'s `td` for a cube
/// (`d3d11-texture2d.cpp.hpp:100-131`): `ArraySize = 6` and
/// `D3D11_RESOURCE_MISC_TEXTURECUBE` on top of the plain 2D flags.
pub fn cube_texture2d_desc(
    size: u32,
    dxgi_format_resource: i32,
    levels: u32,
    flags: u32,
) -> D3d11Texture2DDesc {
    let mut desc = texture2d_desc(size, size, dxgi_format_resource, levels, flags);
    desc.array_size = CUBE_SIDES as u32;
    desc.misc_flags |= D3D11_RESOURCE_MISC_TEXTURECUBE;
    desc
}

/// `gs_texture_2d::InitResourceView`'s cube `viewDesc`
/// (`d3d11-texture2d.cpp.hpp:184-205`): `TEXTURECUBE` with the same
/// mip-count rule as the 2D SRV.
pub fn cube_srv_desc(format: i32, levels: u32, gen_mipmaps: bool) -> D3d11ShaderResourceViewDesc {
    D3d11ShaderResourceViewDesc {
        format,
        view_dimension: D3D11_SRV_DIMENSION_TEXTURECUBE,
        most_detailed_mip: 0,
        mip_levels: if gen_mipmaps || levels == 0 {
            u32::MAX
        } else {
            levels
        },
        pad: [0; 2],
    }
}

/// `gs_texture_2d::InitRenderTargets`'s cube `rtv` for face `face`
/// (`d3d11-texture2d.cpp.hpp:236-260`): `TEXTURE2DARRAY`, `MipSlice 0`,
/// `FirstArraySlice = face`, `ArraySize 1`. The format is the caller's and
/// does not change per face - the oracle loop mutates it and never resets
/// it, which is a bug the port does not reproduce.
pub fn cube_rtv_desc(format: i32, face: usize) -> D3d11RenderTargetViewDesc {
    D3d11RenderTargetViewDesc {
        format,
        view_dimension: D3D11_RTV_DIMENSION_TEXTURE2DARRAY,
        mip_slice: 0,
        pad: [face as u32, 1],
    }
}

/// The `Texture2DArray.FirstArraySlice` of a cube RTV description: the
/// union arm reuses the struct's trailing words.
pub fn rtv_first_array_slice(desc: &D3d11RenderTargetViewDesc) -> u32 {
    desc.pad[0]
}

/// The `Texture2DArray.ArraySize` of a cube RTV description.
pub fn rtv_array_size(desc: &D3d11RenderTargetViewDesc) -> u32 {
    desc.pad[1]
}

/// One level's `(SysMemPitch, SysMemSlicePitch)` pair of
/// `D3D11_SUBRESOURCE_DATA` for a cube face.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CubeSrvPitch {
    pub row: u32,
    pub slice: u32,
}

/// `gs_texture_2d::InitSRD`'s pitch columns for a cube
/// (`d3d11-texture2d.cpp.hpp:20-49`): six faces, face-major
/// (`face * actual_levels + level`), `row /= 2` and `slice /= 4` per level.
/// Products are computed in `u64`; an overflow yields `0`.
pub fn cube_srd_pitches(
    width: u32,
    height: u32,
    bpp: u32,
    actual_levels: u32,
) -> Vec<CubeSrvPitch> {
    let row_bits = u64::from(width)
        .checked_mul(u64::from(bpp))
        .filter(|bits| *bits <= u64::from(u32::MAX))
        .map(|bits| bits as u32)
        .unwrap_or(0);
    let base_row = row_bits / 8;
    let base_slice = u64::from(height)
        .checked_mul(u64::from(base_row))
        .filter(|bytes| *bytes <= u64::from(u32::MAX))
        .map(|bytes| bytes as u32)
        .unwrap_or(0);
    let mut pitches = Vec::with_capacity(CUBE_SIDES * actual_levels as usize);
    for _ in 0..CUBE_SIDES {
        let mut row = base_row;
        let mut slice = base_slice;
        for _ in 0..actual_levels {
            pitches.push(CubeSrvPitch { row, slice });
            row /= 2;
            slice /= 4;
        }
    }
    pitches
}

/// `gs_texture_2d::RebuildSharedTextureFallback`'s `td`
/// (`d3d11-rebuild.cpp.hpp:35-67`) for a plain 2D texture: 2x2 `GS_BGRA`,
/// one mip, shader-resource bind only.
pub fn texture2d_fallback_desc() -> D3d11Texture2DDesc {
    D3d11Texture2DDesc {
        width: 2,
        height: 2,
        mip_levels: 1,
        array_size: 1,
        format: DXGI_FORMAT_B8G8R8A8_UNORM,
        sample_desc: DxgiSampleDesc {
            count: 1,
            quality: 0,
        },
        usage: D3D11_USAGE_DEFAULT,
        bind_flags: D3D11_BIND_SHADER_RESOURCE,
        cpu_access_flags: 0,
        misc_flags: 0,
    }
}

/// The same fallback for a cube: the oracle leaves `ArraySize: 1` and a
/// `TEXTURE2D` SRV behind a `GS_TEXTURE_CUBE` type, so faces 2-6 cannot get
/// render targets. The port uses `ArraySize = 6` and a `TEXTURECUBE` view.
pub fn cube_fallback_desc() -> D3d11Texture2DDesc {
    let mut desc = texture2d_fallback_desc();
    desc.array_size = CUBE_SIDES as u32;
    desc.misc_flags = D3D11_RESOURCE_MISC_TEXTURECUBE;
    desc
}

/// The cube fallback's SRV description (`TEXTURECUBE`, one mip).
pub fn cube_fallback_srv_desc(linear: bool) -> D3d11ShaderResourceViewDesc {
    D3d11ShaderResourceViewDesc {
        format: if linear {
            DXGI_FORMAT_B8G8R8A8_UNORM_SRGB
        } else {
            DXGI_FORMAT_B8G8R8A8_UNORM
        },
        view_dimension: D3D11_SRV_DIMENSION_TEXTURECUBE,
        most_detailed_mip: 0,
        mip_levels: 1,
        pad: [0; 2],
    }
}

/// The plain 2D fallback's SRV description (`TEXTURE2D`, one mip).
pub fn texture2d_fallback_srv_desc(linear: bool) -> D3d11ShaderResourceViewDesc {
    D3d11ShaderResourceViewDesc {
        format: if linear {
            DXGI_FORMAT_B8G8R8A8_UNORM_SRGB
        } else {
            DXGI_FORMAT_B8G8R8A8_UNORM
        },
        view_dimension: D3D11_SRV_DIMENSION_TEXTURE2D,
        most_detailed_mip: 0,
        mip_levels: 1,
        pad: [0; 2],
    }
}

/// `device_set_cube_render_target`'s decision (`cpp:2211-2243`): what the
/// `DeviceCore` transition must do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CubeTargetUpdate {
    /// The requested triple is already bound.
    Unchanged,
    /// A non-NULL texture that is not a cube: log and change nothing.
    NotCube,
    /// NULL texture without a swap chain: unbind, keeping `zs`.
    Unbind { zs: *mut c_void },
    /// Bind the cube at `side` with `zs`.
    Applied { side: c_int, zs: *mut c_void },
}

/// `device_set_cube_render_target`'s rules 1-5 (`cpp:2213-2243`):
/// swap-chain substitution first, then the equal-triple short circuit
/// (before the type check, so a non-cube target short-circuits too), then
/// the not-cube error, then unbind, then the bind.
#[allow(
    clippy::too_many_arguments,
    reason = "the oracle's five inputs plus the substituted swap tokens"
)]
pub fn cube_target_update(
    cur_target: *mut c_void,
    cur_side: c_int,
    cur_zs: *mut c_void,
    mut tex: *mut c_void,
    tex_type: gs_texture_type,
    mut side: c_int,
    mut zs: *mut c_void,
    swap_target: *mut c_void,
    swap_zs: *mut c_void,
    has_swap: bool,
) -> CubeTargetUpdate {
    if has_swap {
        if tex.is_null() {
            tex = swap_target;
            side = 0;
        }
        if zs.is_null() {
            zs = swap_zs;
        }
    }
    if cur_target == tex && cur_side == side && cur_zs == zs {
        return CubeTargetUpdate::Unchanged;
    }
    if !tex.is_null() && tex_type != GS_TEXTURE_CUBE {
        return CubeTargetUpdate::NotCube;
    }
    if tex.is_null() {
        return CubeTargetUpdate::Unbind { zs };
    }
    CubeTargetUpdate::Applied { side, zs }
}

/// `device_set_cube_render_target`'s not-cube error (`cpp:2229-2231`).
pub const LOG_SET_CUBE_NOT_CUBE: &CStr =
    c"device_set_cube_render_target (D3D11): texture is not a cube texture";

/// `device_cubetexture_create`'s catch strings (`cpp:1734,1739`).
pub const LOG_CUBETEXTURE_CREATE_FAILED: &CStr = c"device_cubetexture_create (D3D11): %s (%08lX)";
pub const LOG_CUBETEXTURE_CREATE_FAILED_MESSAGE: &CStr = c"device_cubetexture_create (D3D11): %s";

/// `device_voltexture_create`'s catch strings (`cpp:1753,1756`).
pub const LOG_VOLTEXTURE_CREATE_FAILED: &CStr = c"device_voltexture_create (D3D11): %s (%08lX)";
pub const LOG_VOLTEXTURE_CREATE_FAILED_MESSAGE: &CStr = c"device_voltexture_create (D3D11): %s";

/// `device_timer_create` / `device_timer_range_create` catch strings
/// (`cpp:1909,1922`).
pub const LOG_TIMER_CREATE_FAILED: &CStr = c"device_timer_create (D3D11): %s (%08lX)";
pub const LOG_TIMER_RANGE_CREATE_FAILED: &CStr = c"device_timer_range_create (D3D11): %s (%08lX)";

/// The `HRError` messages of the cube/volume create and rebuild paths
/// (`d3d11-texture2d.cpp.hpp:150`, `d3d11-texture3d.cpp.hpp:93-155`,
/// `d3d11-rebuild.cpp.hpp:76-84,355-377`).
pub const ERR_CREATE_CUBE_RTV: &CStr = c"Failed to create cube RTV";
pub const ERR_CREATE_LINEAR_CUBE_RTV: &CStr = c"Failed to create linear cube RTV";
pub const ERR_CREATE_3D_TEXTURE: &CStr = c"Failed to create 3D texture";
pub const ERR_CREATE_3D_SRV: &CStr = c"Failed to create 3D SRV";
pub const ERR_CREATE_LINEAR_3D_SRV: &CStr = c"Failed to create linear 3D SRV";
pub const ERR_CREATE_TIMER: &CStr = c"Failed to create timer";
pub const LOG_REBUILD_SHARED_TEXTURE_FAILED: &CStr = c"Failed to rebuild shared texture: 0x%08lX";

/// The `gs_sampler_state` constructor's `sd`
/// (`d3d11-samplerstate.cpp.hpp:71-84`).
pub fn sampler_desc(info: &gs_sampler_info) -> D3d11SamplerDesc {
    D3d11SamplerDesc {
        filter: convert_gs_filter(info.filter),
        address_u: convert_gs_address_mode(info.address_u),
        address_v: convert_gs_address_mode(info.address_v),
        address_w: convert_gs_address_mode(info.address_w),
        mip_lod_bias: 0.0,
        max_anisotropy: info.max_anisotropy as u32,
        comparison_func: D3D11_COMPARISON_ALWAYS,
        border_color: border_color_rgba(info.border_color),
        min_lod: 0.0,
        max_lod: f32::MAX,
    }
}

/// `device_set_viewport`'s `D3D11_VIEWPORT` (`cpp:2730-2741`).
pub fn viewport_desc(x: c_int, y: c_int, width: c_int, height: c_int) -> D3d11Viewport {
    D3d11Viewport {
        top_left_x: x as f32,
        top_left_y: y as f32,
        width: width as f32,
        height: height as f32,
        min_depth: 0.0,
        max_depth: 1.0,
    }
}

/// `device_set_scissor_rect`'s `D3D11_RECT` (`cpp:2759-2763`), with the
/// oracle's wrapping i32 additions.
pub fn scissor_rect(rect: &gs_rect) -> D3d11Rect {
    D3d11Rect {
        left: rect.x,
        top: rect.y,
        right: rect.x.wrapping_add(rect.cx),
        bottom: rect.y.wrapping_add(rect.cy),
    }
}

/// The `viewport` value `device_set_viewport` stores after the D3D call.
pub fn stored_viewport(x: c_int, y: c_int, width: c_int, height: c_int) -> gs_rect {
    gs_rect {
        x,
        y,
        cx: width,
        cy: height,
    }
}

/// `device_ortho` (`cpp:2769-2792`) in `mat4float`/`matrix4` row layout.
pub fn ortho(left: f32, right: f32, top: f32, bottom: f32, z_near: f32, z_far: f32) -> [f32; 16] {
    let mut matrix = [0.0f32; 16];
    let rml = right - left;
    let bmt = bottom - top;
    let fmn = z_far - z_near;
    matrix[0] = 2.0 / rml;
    matrix[12] = (left + right) / -rml;
    matrix[5] = 2.0 / -bmt;
    matrix[13] = (bottom + top) / bmt;
    matrix[10] = 1.0 / fmn;
    matrix[14] = z_near / -fmn;
    matrix[15] = 1.0;
    matrix
}

/// `device_frustum` (`cpp:2794-2818`) in the same row layout.
pub fn frustum(left: f32, right: f32, top: f32, bottom: f32, z_near: f32, z_far: f32) -> [f32; 16] {
    let mut matrix = [0.0f32; 16];
    let rml = right - left;
    let bmt = bottom - top;
    let fmn = z_far - z_near;
    let nearx2 = 2.0 * z_near;
    matrix[0] = nearx2 / rml;
    matrix[8] = (left + right) / -rml;
    matrix[5] = nearx2 / -bmt;
    matrix[9] = (bottom + top) / bmt;
    matrix[10] = z_far / fmn;
    matrix[14] = (z_near * z_far) / -fmn;
    matrix[11] = 1.0;
    matrix
}

/// `matrix4_identity` (`libobs/graphics/matrix4.h:44-54`).
pub fn identity_matrix() -> [f32; 16] {
    let mut matrix = [0.0f32; 16];
    matrix[0] = 1.0;
    matrix[5] = 1.0;
    matrix[10] = 1.0;
    matrix[15] = 1.0;
    matrix
}

/// The level count both initial-data helpers use: `levels` unless it is
/// zero, in which case C uses the total mip count; a non-zero `levels`
/// larger than the total mip count is rejected so caller-controlled
/// `levels` cannot drive an unbounded allocation or `data` walk.
fn initial_level_count(width: u32, height: u32, levels: u32) -> Option<u32> {
    let total = gs_get_total_levels(width, height, 1);
    if levels == 0 {
        Some(total)
    } else if levels <= total {
        Some(levels)
    } else {
        None
    }
}

/// `gs_texture_2d::InitSRD`'s pitch columns (`d3d11-texture2d.cpp.hpp:20-49`):
/// one `(SysMemPitch, SysMemSlicePitch)` pair per level. The level count is
/// `levels` unless it is zero, in which case C uses the total mip count.
/// `None` when `levels` exceeds the total mip count or a level's row pitch,
/// slice pitch or `row_pitch * level_height` does not fit in `u32`. The
/// products are computed in `u64` with checked multiplication, so the C
/// `uint32_t` intermediates cannot wrap. This is also the safe result for
/// the `levels == 0` + data C++ UB arm.
pub fn srd_pitches(
    width: u32,
    height: u32,
    format: gs_color_format,
    levels: u32,
) -> Option<Vec<(u32, u32)>> {
    let count = initial_level_count(width, height, levels)?;
    let bpp = u64::from(gs_get_format_bpp(format));
    let width_bits = u64::from(width).checked_mul(bpp)?;
    let mut row = width_bits / 8;
    let mut slice = u64::from(height).checked_mul(width_bits)? / 8;
    let mut height = height;
    let mut result = Vec::with_capacity(count as usize);
    for _ in 0..count {
        if row.checked_mul(u64::from(height))? > u64::from(u32::MAX) {
            return None;
        }
        result.push((u32::try_from(row).ok()?, u32::try_from(slice).ok()?));
        row /= 2;
        slice /= 4;
        if height > 1 {
            height /= 2;
        }
    }
    Some(result)
}

/// `gs_texture_2d::BackupTexture`'s per-level byte counts
/// (`d3d11-texture2d.cpp.hpp:62-80`), using the same safe level count as
/// `srd_pitches`. `None` when `levels` exceeds the total mip count or a
/// level's `bpp * w * h / 8` does not fit in `u32` (and `usize`): computed
/// in `u64` with checked multiplication, so the C `uint32_t` product cannot
/// wrap.
pub fn backup_level_sizes(
    width: u32,
    height: u32,
    format: gs_color_format,
    levels: u32,
) -> Option<Vec<usize>> {
    let count = initial_level_count(width, height, levels)?;
    let bpp = u64::from(gs_get_format_bpp(format));
    let (mut w, mut h) = (width, height);
    let mut result = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let bits = bpp.checked_mul(u64::from(w))?.checked_mul(u64::from(h))?;
        result.push(usize::try_from(u32::try_from(bits / 8).ok()?).ok()?);
        if w > 1 {
            w /= 2;
        }
        if h > 1 {
            h /= 2;
        }
    }
    Some(result)
}

/// Whether every level's pitch entry fits inside that level's backup
/// length: the lengths must match and each `row_pitch * level_height` (the
/// span D3D11 may read with that pitch) must not exceed the backup size.
/// The oracle would accept these inputs: it halves `SysMemPitch` while
/// `BackupTexture` halves the mip extents, so an odd mip extent leaves a
/// pitch larger than the level's true byte count, and hands that pitch to
/// D3D11 over the shorter backup (an out-of-bounds read). The port rejects
/// such a pitch instead (the caller fails with `E_INVALIDARG`).
pub fn pitches_covered_by_backups(pitches: &[(u32, u32)], sizes: &[usize], height: u32) -> bool {
    if pitches.len() != sizes.len() {
        return false;
    }
    let mut height = height;
    for (&(row_pitch, _), &size) in pitches.iter().zip(sizes.iter()) {
        if u64::from(row_pitch) * u64::from(height) > size as u64 {
            return false;
        }
        if height > 1 {
            height /= 2;
        }
    }
    true
}

/// The extent and format fields a copy validation reads from either a 2D
/// texture or a destination texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureExtent {
    pub texture_type: gs_texture_type,
    pub format: gs_color_format,
    pub width: u32,
    pub height: u32,
}

/// The fields `device_stage_texture` reads from a destination stage surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StageExtent {
    pub format: gs_color_format,
    pub width: u32,
    pub height: u32,
}

/// `device_copy_texture_region`'s validated plan (`cpp:2307-2352`). A NULL
/// texture is passed as `None`; validation then follows the oracle's exact
/// check order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CopyPlan {
    pub dst_x: u32,
    pub dst_y: u32,
    pub src_x: u32,
    pub src_y: u32,
    pub copy_width: u32,
    pub copy_height: u32,
}

impl CopyPlan {
    /// `CopyTex`'s all-zero test (`cpp:2269`): `CopyResource` instead of
    /// `CopySubresourceRegion`.
    pub fn is_whole_resource_copy(&self) -> bool {
        self.dst_x == 0
            && self.dst_y == 0
            && self.src_x == 0
            && self.src_y == 0
            && self.copy_width == 0
            && self.copy_height == 0
    }
}

/// `CopyTex` (`cpp:2258-2291`): `(whole-resource flag, box)`. The box's
/// `right`/`bottom` use `width - 1` when the requested size is zero, which
/// is the oracle's off-by-one kept verbatim.
#[allow(
    clippy::too_many_arguments,
    reason = "mirrors the C CopyTex parameter list"
)]
pub fn copy_box(
    dst_x: u32,
    dst_y: u32,
    src_x: u32,
    src_y: u32,
    src_w: u32,
    src_h: u32,
    width: u32,
    height: u32,
) -> (bool, D3d11Box) {
    let whole = dst_x == 0 && dst_y == 0 && src_x == 0 && src_y == 0 && src_w == 0 && src_h == 0;
    let region = D3d11Box {
        left: src_x,
        top: src_y,
        front: 0,
        right: if src_w > 0 {
            src_x.wrapping_add(src_w)
        } else {
            width.wrapping_sub(1)
        },
        bottom: if src_h > 0 {
            src_y.wrapping_add(src_h)
        } else {
            height.wrapping_sub(1)
        },
        back: 1,
    };
    (whole, region)
}

/// `device_copy_texture_region`'s validation (`cpp:2307-2352`).
#[allow(
    clippy::too_many_arguments,
    reason = "mirrors device_copy_texture_region's parameter list"
)]
pub fn validate_copy_region(
    dst: Option<TextureExtent>,
    dst_x: u32,
    dst_y: u32,
    src: Option<TextureExtent>,
    src_x: u32,
    src_y: u32,
    src_w: u32,
    src_h: u32,
) -> Result<CopyPlan, &'static CStr> {
    let Some(src) = src else {
        return Err(ERR_COPY_SOURCE_NULL);
    };
    let Some(dst) = dst else {
        return Err(ERR_COPY_DESTINATION_NULL);
    };
    if src.texture_type != GS_TEXTURE_2D || dst.texture_type != GS_TEXTURE_2D {
        return Err(ERR_COPY_NOT_2D);
    }
    if get_copy_compare_format(dst.format) != get_copy_compare_format(src.format) {
        return Err(ERR_FORMATS_DO_NOT_MATCH);
    }
    let copy_width = if src_w != 0 {
        src_w
    } else {
        src.width.wrapping_sub(src_x)
    };
    let copy_height = if src_h != 0 {
        src_h
    } else {
        src.height.wrapping_sub(src_y)
    };
    let dst_width = dst.width.wrapping_sub(dst_x);
    let dst_height = dst.height.wrapping_sub(dst_y);
    if dst_width < copy_width || dst_height < copy_height {
        return Err(ERR_COPY_REGION_TOO_SMALL);
    }
    let (copy_width, copy_height) =
        if dst_x == 0 && dst_y == 0 && src_x == 0 && src_y == 0 && src_w == 0 && src_h == 0 {
            (0, 0)
        } else {
            (copy_width, copy_height)
        };
    Ok(CopyPlan {
        dst_x,
        dst_y,
        src_x,
        src_y,
        copy_width,
        copy_height,
    })
}

/// `device_stage_texture`'s validation (`cpp:2359-2385`).
pub fn stage_texture_validation(
    src: Option<TextureExtent>,
    dst: Option<StageExtent>,
) -> Result<(), &'static CStr> {
    let Some(src) = src else {
        return Err(ERR_COPY_SOURCE_NULL);
    };
    if src.texture_type != GS_TEXTURE_2D {
        return Err(ERR_SOURCE_NOT_2D);
    }
    let Some(dst) = dst else {
        return Err(ERR_STAGE_DESTINATION_NULL);
    };
    if dst.format != GS_UNKNOWN && dst.format != src.format {
        return Err(ERR_FORMATS_DO_NOT_MATCH);
    }
    if dst.width != src.width || dst.height != src.height {
        return Err(ERR_STAGE_DIMENSIONS_MISMATCH);
    }
    Ok(())
}

/// `gs_samplerstate_destroy`'s run splitting (`cpp:914-929`): one
/// `PSSetSamplers(start, count, nulls)` per contiguous mask run, without
/// touching `cur_samplers`.
pub fn unbind_sampler_slots(slot_mask: u32, mut unbind: impl FnMut(u32, u32)) {
    let mut slot = 0u32;
    while slot < GS_MAX_TEXTURES as u32 {
        if slot_mask & (1u32 << slot) == 0 {
            slot += 1;
            continue;
        }
        let start = slot;
        while slot < GS_MAX_TEXTURES as u32 && slot_mask & (1u32 << slot) != 0 {
            slot += 1;
        }
        unbind(start, slot - start);
    }
}

// Error strings thrown as C strings (`const char *`) and caught by the
// exports; the three create catches additionally log the HRESULT with
// `%08lX` and call `LogD3D11ErrorDetails`.
pub const ERR_CREATE_2D_TEXTURE: &CStr = c"Failed to create 2D texture";
pub const ERR_CREATE_GDI_SURFACE: &CStr = c"Failed to create GDI surface";
pub const ERR_QUERY_KEYED_MUTEX: &CStr = c"Failed to query IDXGIKeyedMutex";
pub const ERR_CREATE_SRV: &CStr = c"Failed to create SRV";
pub const ERR_CREATE_LINEAR_SRV: &CStr = c"Failed to create linear SRV";
pub const ERR_CREATE_Y_SRV: &CStr = c"Failed to create Y SRV";
pub const ERR_CREATE_LINEAR_Y_SRV: &CStr = c"Failed to create linear Y SRV";
pub const ERR_CREATE_UV_SRV: &CStr = c"Failed to create UV SRV";
pub const ERR_CREATE_LINEAR_UV_SRV: &CStr = c"Failed to create linear UV SRV";
pub const ERR_CREATE_RTV: &CStr = c"Failed to create RTV";
pub const ERR_CREATE_LINEAR_RTV: &CStr = c"Failed to create linear RTV";
pub const ERR_CREATE_SAMPLER_STATE: &CStr = c"Failed to create sampler state";
pub const ERR_CREATE_STAGING_SURFACE: &CStr = c"Failed to create staging surface";

// Thrown strings for the copy/stage validation failures (`cpp:2307-2385`).
pub const ERR_COPY_SOURCE_NULL: &CStr = c"Source texture is NULL";
pub const ERR_COPY_DESTINATION_NULL: &CStr = c"Destination texture is NULL";
pub const ERR_COPY_NOT_2D: &CStr = c"Source and destination textures must be a 2D textures";
pub const ERR_FORMATS_DO_NOT_MATCH: &CStr = c"Source and destination formats do not match";
pub const ERR_COPY_REGION_TOO_SMALL: &CStr =
    c"Destination texture region is not big enough to hold the source region";
pub const ERR_SOURCE_NOT_2D: &CStr = c"Source texture must be a 2D texture";
pub const ERR_STAGE_DESTINATION_NULL: &CStr = c"Destination surface is NULL";
pub const ERR_STAGE_DIMENSIONS_MISMATCH: &CStr =
    c"Source and destination must have the same dimensions";

// `blog` formats at LOG_ERROR.
pub const LOG_TEXTURE_CREATE_FAILED: &CStr = c"device_texture_create (D3D11): %s (%08lX)";
pub const LOG_TEXTURE_CREATE_STRING_FAILED: &CStr = c"device_texture_create (D3D11): %s";
pub const LOG_STAGESURFACE_CREATE_FAILED: &CStr = c"device_stagesurface_create (D3D11): %s (%08lX)";
pub const LOG_SAMPLERSTATE_CREATE_FAILED: &CStr = c"device_samplerstate_create (D3D11): %s (%08lX)";
pub const LOG_COPY_TEXTURE_FAILED: &CStr = c"device_copy_texture (D3D11): %s";
pub const LOG_NOT_RENDER_TARGET: &CStr = c"device_draw (D3D11): texture is not a render target";

// `blog` formats at LOG_WARNING (the create-time shared path only).
pub const LOG_QUERY_INTERFACE_FAILED: &CStr = c"InitTexture: Failed to query interface: %08lX";
pub const LOG_GET_SHARED_HANDLE_FAILED: &CStr =
    c"GetSharedHandle: Failed to get shared handle: %08lX";
