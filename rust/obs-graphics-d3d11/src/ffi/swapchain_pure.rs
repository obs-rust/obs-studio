//! Pure, device-free helpers of the D3D11 swap-chain, render-target and
//! frame-lifecycle exports: the format converters, color-space / monitor
//! mapping, swap-chain descriptor and state bookkeeping, pipeline-state
//! subset, render-target transitions, resize bookkeeping and verbatim log
//! strings from `libobs-d3d11/d3d11-subsystem.hpp`,
//! `libobs-d3d11/d3d11-subsystem.cpp.hpp`,
//! `libobs-d3d11/d3d11-zstencilbuffer.cpp.hpp` and
//! `libobs-d3d11/d3d11-pipeline-state.hpp`.
//!
//! Only `core` is used here: no sibling or crate imports, no `#[no_mangle]`
//! and no `unsafe`. `rust/obs-graphics-d3d11/tests/d3d11/pure.rs` includes
//! this exact file with `#[path]` so Tier 1 tests call the production code
//! without linking the crate rlib, whose exports CGU would duplicate the
//! `obs-graphics` and `obs-c-oracle` symbols in `obs-tests-graphics`.
#![allow(non_camel_case_types, reason = "names mirror the C headers verbatim")]

use core::ffi::{CStr, c_int, c_void};

/// `GS_MAX_TEXTURES` (`libobs/graphics/graphics.h:37`).
pub const GS_MAX_TEXTURES: usize = 8;

/// `enum gs_color_format` of `libobs/graphics/graphics.h`.
pub type gs_color_format = c_int;
/// `enum gs_color_space` of `libobs/graphics/graphics.h`.
pub type gs_color_space = c_int;
/// `enum gs_zstencil_format` of `libobs/graphics/graphics.h`.
pub type gs_zstencil_format = c_int;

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

/// `enum gs_color_space` values (`libobs/graphics/graphics.h:82-87`).
pub const GS_CS_SRGB: gs_color_space = 0;
pub const GS_CS_SRGB_16F: gs_color_space = 1;
pub const GS_CS_709_EXTENDED: gs_color_space = 2;
pub const GS_CS_709_SCRGB: gs_color_space = 3;

/// `enum gs_zstencil_format` values (`libobs/graphics/graphics.h:89-95`).
pub const GS_ZS_NONE: gs_zstencil_format = 0;
pub const GS_Z16: gs_zstencil_format = 1;
pub const GS_Z24_S8: gs_zstencil_format = 2;
pub const GS_Z32F: gs_zstencil_format = 3;
pub const GS_Z32F_S8X24: gs_zstencil_format = 4;

/// `GS_CLEAR_*` (`libobs/graphics/graphics.h:687-689`).
pub const GS_CLEAR_COLOR: u32 = 1;
pub const GS_CLEAR_DEPTH: u32 = 2;
pub const GS_CLEAR_STENCIL: u32 = 4;

/// `DXGI_FORMAT` values (dxgi.h, `shared/dxgiformat.h`).
pub const DXGI_FORMAT_UNKNOWN: i32 = 0;
pub const DXGI_FORMAT_R32G32B32A32_FLOAT: i32 = 2;
pub const DXGI_FORMAT_R16G16B16A16_FLOAT: i32 = 10;
pub const DXGI_FORMAT_R16G16B16A16_UNORM: i32 = 11;
pub const DXGI_FORMAT_R32G32_FLOAT: i32 = 16;
pub const DXGI_FORMAT_D32_FLOAT_S8X24_UINT: i32 = 20;
pub const DXGI_FORMAT_R10G10B10A2_UNORM: i32 = 24;
pub const DXGI_FORMAT_R8G8B8A8_TYPELESS: i32 = 27;
pub const DXGI_FORMAT_R8G8B8A8_UNORM: i32 = 28;
pub const DXGI_FORMAT_R8G8B8A8_UNORM_SRGB: i32 = 29;
pub const DXGI_FORMAT_R16G16_FLOAT: i32 = 34;
pub const DXGI_FORMAT_R16G16_UNORM: i32 = 35;
pub const DXGI_FORMAT_D32_FLOAT: i32 = 40;
pub const DXGI_FORMAT_R32_FLOAT: i32 = 41;
pub const DXGI_FORMAT_D24_UNORM_S8_UINT: i32 = 45;
pub const DXGI_FORMAT_R8G8_UNORM: i32 = 49;
pub const DXGI_FORMAT_R16_FLOAT: i32 = 54;
pub const DXGI_FORMAT_D16_UNORM: i32 = 55;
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

/// DXGI swap-chain constants (dxgi.h).
pub const DXGI_SWAP_EFFECT_DISCARD: i32 = 0;
pub const DXGI_SWAP_EFFECT_FLIP_DISCARD: i32 = 4;
pub const DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT: u32 = 0x40;
pub const DXGI_USAGE_RENDER_TARGET_OUTPUT: u32 = 0x20;
pub const DXGI_MWA_NO_ALT_ENTER: u32 = 2;
pub const DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709: i32 = 0;
pub const DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709: i32 = 1;
pub const DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020: i32 = 12;

/// DXGI device-loss status codes (winerror.h).
pub const DXGI_ERROR_DEVICE_REMOVED: i32 = 0x887a_0005u32 as i32;
pub const DXGI_ERROR_DEVICE_RESET: i32 = 0x887a_0007u32 as i32;

/// D3D11 constants (d3d11.h).
pub const D3D11_USAGE_DEFAULT: u32 = 0;
pub const D3D11_BIND_DEPTH_STENCIL: u32 = 0x40;
pub const D3D11_DSV_DIMENSION_TEXTURE2D: i32 = 3;
pub const D3D11_RTV_DIMENSION_TEXTURE2D: i32 = 4;
pub const D3D11_CLEAR_DEPTH: u32 = 1;
pub const D3D11_CLEAR_STENCIL: u32 = 2;

/// `DXGI_RATIONAL` (dxgi.h): a 32-bit numerator over a 32-bit denominator.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DxgiRational {
    pub numerator: u32,
    pub denominator: u32,
}

/// `DXGI_MODE_DESC` (dxgi.h).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DxgiModeDesc {
    pub width: u32,
    pub height: u32,
    pub refresh_rate: DxgiRational,
    pub format: i32,
    pub scanline_ordering: i32,
    pub scaling: i32,
}

/// `DXGI_SAMPLE_DESC` (dxgi.h).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DxgiSampleDesc {
    pub count: u32,
    pub quality: u32,
}

/// `DXGI_SWAP_CHAIN_DESC` (dxgi.h), the layout `IDXGIFactory1::CreateSwapChain`
/// reads.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct DxgiSwapChainDesc {
    pub buffer_desc: DxgiModeDesc,
    pub sample_desc: DxgiSampleDesc,
    pub buffer_usage: u32,
    pub buffer_count: u32,
    pub output_window: *mut c_void,
    pub windowed: i32,
    pub swap_effect: i32,
    pub flags: u32,
}

const _: () = assert!(core::mem::size_of::<DxgiRational>() == 8);
const _: () = assert!(core::mem::size_of::<DxgiModeDesc>() == 28);
const _: () = assert!(core::mem::size_of::<DxgiSampleDesc>() == 8);
#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(core::mem::size_of::<DxgiSwapChainDesc>() == 72);
    assert!(core::mem::offset_of!(DxgiSwapChainDesc, buffer_desc) == 0);
    assert!(core::mem::offset_of!(DxgiSwapChainDesc, sample_desc) == 28);
    assert!(core::mem::offset_of!(DxgiSwapChainDesc, buffer_usage) == 36);
    assert!(core::mem::offset_of!(DxgiSwapChainDesc, buffer_count) == 40);
    assert!(core::mem::offset_of!(DxgiSwapChainDesc, output_window) == 48);
    assert!(core::mem::offset_of!(DxgiSwapChainDesc, windowed) == 56);
    assert!(core::mem::offset_of!(DxgiSwapChainDesc, swap_effect) == 60);
    assert!(core::mem::offset_of!(DxgiSwapChainDesc, flags) == 64);
};

/// `RECT` (windef.h): `left`, `top`, `right`, `bottom`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// `DXGI_OUTPUT_DESC1` (dxgi.h); only `monitor`, `bits_per_color` and
/// `color_space` are read by this slice.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct DxgiOutputDesc1 {
    pub device_name: [u16; 32],
    pub desktop_coordinates: Rect,
    pub attached_to_desktop: i32,
    pub rotation: i32,
    pub monitor: *mut c_void,
    pub bits_per_color: u32,
    pub color_space: i32,
    pub red_primary: DxgiRational,
    pub green_primary: DxgiRational,
    pub blue_primary: DxgiRational,
    pub white_point: DxgiRational,
    pub min_luminance: f32,
    pub max_luminance: f32,
    pub max_full_frame_luminance: f32,
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(core::mem::size_of::<Rect>() == 16);
    assert!(core::mem::size_of::<DxgiOutputDesc1>() == 152);
    assert!(core::mem::offset_of!(DxgiOutputDesc1, desktop_coordinates) == 64);
    assert!(core::mem::offset_of!(DxgiOutputDesc1, attached_to_desktop) == 80);
    assert!(core::mem::offset_of!(DxgiOutputDesc1, monitor) == 88);
    assert!(core::mem::offset_of!(DxgiOutputDesc1, bits_per_color) == 96);
    assert!(core::mem::offset_of!(DxgiOutputDesc1, color_space) == 100);
    assert!(core::mem::offset_of!(DxgiOutputDesc1, red_primary) == 104);
    assert!(core::mem::offset_of!(DxgiOutputDesc1, min_luminance) == 136);
};

/// `D3D11_TEXTURE2D_DESC` (d3d11.h).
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

/// `D3D11_RENDER_TARGET_VIEW_DESC` (d3d11.h): the union at offset 8 is 12
/// bytes; this slice writes only `Texture2D.MipSlice` (offset 8) and leaves
/// the rest zero.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct D3d11RenderTargetViewDesc {
    pub format: i32,
    pub view_dimension: i32,
    pub mip_slice: u32,
    pub pad: [u32; 2],
}

/// `D3D11_DEPTH_STENCIL_VIEW_DESC` (d3d11.h): the union at offset 12 is 12
/// bytes; this slice writes only `Texture2D.MipSlice` (offset 12) and leaves
/// the rest zero.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct D3d11DepthStencilViewDesc {
    pub format: i32,
    pub view_dimension: i32,
    pub flags: u32,
    pub mip_slice: u32,
    pub pad: [u32; 2],
}

const _: () = {
    assert!(core::mem::size_of::<D3d11Texture2DDesc>() == 44);
    assert!(core::mem::offset_of!(D3d11Texture2DDesc, format) == 16);
    assert!(core::mem::offset_of!(D3d11Texture2DDesc, sample_desc) == 20);
    assert!(core::mem::offset_of!(D3d11Texture2DDesc, usage) == 28);
    assert!(core::mem::offset_of!(D3d11Texture2DDesc, bind_flags) == 32);
    assert!(core::mem::size_of::<D3d11RenderTargetViewDesc>() == 20);
    assert!(core::mem::offset_of!(D3d11RenderTargetViewDesc, mip_slice) == 8);
    assert!(core::mem::size_of::<D3d11DepthStencilViewDesc>() == 24);
    assert!(core::mem::offset_of!(D3d11DepthStencilViewDesc, flags) == 8);
    assert!(core::mem::offset_of!(D3d11DepthStencilViewDesc, mip_slice) == 12);
};

/// `struct gs_window` (`libobs/graphics/graphics.h:480-490`), mirroring
/// `exports::gs_window` so pure helpers need no crate import.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Window {
    pub hwnd: *mut c_void,
}

/// `struct gs_init_data` (`libobs/graphics/graphics.h:492-499`), mirroring
/// `exports::gs_init_data` with the same layout.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct InitData {
    pub window: Window,
    pub cx: u32,
    pub cy: u32,
    pub num_backbuffers: u32,
    pub format: gs_color_format,
    pub zsformat: gs_zstencil_format,
    pub adapter: u32,
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(core::mem::size_of::<Window>() == 8);
    assert!(core::mem::size_of::<InitData>() == 32);
    assert!(core::mem::offset_of!(InitData, cx) == 8);
    assert!(core::mem::offset_of!(InitData, num_backbuffers) == 16);
    assert!(core::mem::offset_of!(InitData, format) == 20);
    assert!(core::mem::offset_of!(InitData, zsformat) == 24);
    assert!(core::mem::offset_of!(InitData, adapter) == 28);
};
#[cfg(target_pointer_width = "32")]
const _: () = assert!(core::mem::size_of::<InitData>() == 28);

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

/// `ConvertGSZStencilFormat` (`d3d11-subsystem.hpp:200-216`).
pub fn convert_gs_zstencil_format(format: gs_zstencil_format) -> i32 {
    match format {
        GS_ZS_NONE => DXGI_FORMAT_UNKNOWN,
        GS_Z16 => DXGI_FORMAT_D16_UNORM,
        GS_Z24_S8 => DXGI_FORMAT_D24_UNORM_S8_UINT,
        GS_Z32F => DXGI_FORMAT_D32_FLOAT,
        GS_Z32F_S8X24 => DXGI_FORMAT_D32_FLOAT_S8X24_UINT,
        _ => DXGI_FORMAT_UNKNOWN,
    }
}

/// `gs_monitor_color_info` (`d3d11-subsystem.hpp:959-970`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonitorColorInfo {
    pub hdr: bool,
    pub bits_per_color: u32,
    pub sdr_white_nits: u32,
}

/// The fallback `gs_monitor_color_info(false, 8, 80)` returned when no
/// output matches the monitor (`d3d11-subsystem.cpp.hpp:1345`).
pub const MONITOR_COLOR_INFO_FALLBACK: MonitorColorInfo = MonitorColorInfo {
    hdr: false,
    bits_per_color: 8,
    sdr_white_nits: 80,
};

/// `GetSdrMaxNits`'s default when `GetPathInfo` or the display-config query
/// fails (`d3d11-subsystem.cpp.hpp:1291`).
pub const SDR_MAX_NITS_DEFAULT: u32 = 80;

/// Whether a `DXGI_OUTPUT_DESC1::ColorSpace` is HDR10:
/// `DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020` (12)
/// (`d3d11-subsystem.cpp.hpp:1332`).
pub fn is_hdr_color_space(color_space: i32) -> bool {
    color_space == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020
}

/// Maps a `DXGI_OUTPUT_DESC1`'s color space, bit depth and SDR white level
/// to `gs_monitor_color_info` (`d3d11-subsystem.cpp.hpp:1331-1338`).
pub fn monitor_color_from_desc(
    bits_per_color: u32,
    color_space: i32,
    sdr_white_nits: u32,
) -> MonitorColorInfo {
    MonitorColorInfo {
        hdr: is_hdr_color_space(color_space),
        bits_per_color,
        sdr_white_nits,
    }
}

/// `get_swap_format_from_space` (`d3d11-subsystem.cpp.hpp:75-85`).
pub fn get_swap_format_from_space(
    space: gs_color_space,
    sdr_format: gs_color_format,
) -> gs_color_format {
    match space {
        GS_CS_SRGB_16F | GS_CS_709_SCRGB => GS_RGBA16F,
        _ => sdr_format,
    }
}

/// `get_next_space` (`d3d11-subsystem.cpp.hpp:57-73`), with the monitor
/// query injected as `Option<MonitorColorInfo>` (`None` = no monitor).
pub fn get_next_space(effect: i32, monitor: Option<MonitorColorInfo>) -> gs_color_space {
    let mut next_space = GS_CS_SRGB;
    if effect == DXGI_SWAP_EFFECT_FLIP_DISCARD
        && let Some(info) = monitor
    {
        if info.hdr {
            next_space = GS_CS_709_SCRGB;
        } else if info.bits_per_color > 8 {
            next_space = GS_CS_SRGB_16F;
        }
    }
    next_space
}

/// `gs_swap_chain::Resize`'s `SetColorSpace1` argument
/// (`d3d11-subsystem.cpp.hpp:186-187`): `G10_NONE_P709` for `GS_RGBA16F`,
/// `G22_NONE_P709` otherwise.
pub fn set_color_space_choice(format: gs_color_format) -> i32 {
    if format == GS_RGBA16F {
        DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709
    } else {
        DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709
    }
}

/// The factory5-dependent swap-chain configuration `gs_swap_chain`'s
/// constructor picks (`d3d11-subsystem.cpp.hpp:226-235`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwapChainConfig {
    pub num_backbuffers: u32,
    pub effect: i32,
    pub flags: u32,
}

/// Picks `max(num_backbuffers, 2)` + `FLIP_DISCARD` + waitable flag when
/// `IDXGIFactory5` is present, otherwise the caller's buffer count with
/// `DISCARD` and no flags.
pub fn swapchain_config(data_num_backbuffers: u32, has_factory5: bool) -> SwapChainConfig {
    if has_factory5 {
        SwapChainConfig {
            num_backbuffers: data_num_backbuffers.max(2),
            effect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            flags: DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
        }
    } else {
        SwapChainConfig {
            num_backbuffers: data_num_backbuffers,
            effect: DXGI_SWAP_EFFECT_DISCARD,
            flags: 0,
        }
    }
}

/// `make_swap_desc` (`d3d11-subsystem.cpp.hpp:87-107`): maps the init data
/// to the `DXGI_SWAP_CHAIN_DESC` and returns it with the selected color
/// space. `init_data.num_backbuffers` must already hold the constructor's
/// `SwapChainConfig::num_backbuffers`.
pub fn make_swap_desc(
    init_data: &InitData,
    effect: i32,
    flags: u32,
    monitor: Option<MonitorColorInfo>,
) -> (DxgiSwapChainDesc, gs_color_space) {
    let space = get_next_space(effect, monitor);
    let format = get_swap_format_from_space(space, init_data.format);
    let desc = DxgiSwapChainDesc {
        buffer_desc: DxgiModeDesc {
            width: init_data.cx,
            height: init_data.cy,
            refresh_rate: DxgiRational::default(),
            format: convert_gs_texture_format_view(format),
            scanline_ordering: 0,
            scaling: 0,
        },
        sample_desc: DxgiSampleDesc {
            count: 1,
            quality: 0,
        },
        buffer_usage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        buffer_count: init_data.num_backbuffers,
        output_window: init_data.window.hwnd,
        windowed: 1,
        swap_effect: effect,
        flags,
    };
    (desc, space)
}

/// `InitTarget`'s render-target view description
/// (`d3d11-subsystem.cpp.hpp:120-124`).
pub fn render_target_view_desc(format: i32) -> D3d11RenderTargetViewDesc {
    D3d11RenderTargetViewDesc {
        format,
        view_dimension: D3D11_RTV_DIMENSION_TEXTURE2D,
        mip_slice: 0,
        pad: [0; 2],
    }
}

/// `gs_zstencil_buffer::InitBuffer`'s texture description
/// (`d3d11-zstencilbuffer.cpp.hpp:24-32`).
pub fn zstencil_texture_desc(
    width: u32,
    height: u32,
    format: gs_zstencil_format,
) -> D3d11Texture2DDesc {
    D3d11Texture2DDesc {
        width,
        height,
        mip_levels: 1,
        array_size: 1,
        format: convert_gs_zstencil_format(format),
        sample_desc: DxgiSampleDesc {
            count: 1,
            quality: 0,
        },
        usage: D3D11_USAGE_DEFAULT,
        bind_flags: D3D11_BIND_DEPTH_STENCIL,
        cpu_access_flags: 0,
        misc_flags: 0,
    }
}

/// `gs_zstencil_buffer::InitBuffer`'s depth-stencil view description
/// (`d3d11-zstencilbuffer.cpp.hpp:39-42`).
pub fn zstencil_view_desc(format: gs_zstencil_format) -> D3d11DepthStencilViewDesc {
    D3d11DepthStencilViewDesc {
        format: convert_gs_zstencil_format(format),
        view_dimension: D3D11_DSV_DIMENSION_TEXTURE2D,
        flags: 0,
        mip_slice: 0,
        pad: [0; 2],
    }
}

/// `InitZStencilBuffer`'s guard (`d3d11-subsystem.cpp.hpp:146`): the
/// embedded depth-stencil is initialized only for a real format and
/// non-zero dimensions.
pub fn should_init_zstencil(format: gs_zstencil_format, cx: u32, cy: u32) -> bool {
    format != GS_ZS_NONE && cx != 0 && cy != 0
}

/// The embedded swap-chain render target (`gs_texture_2d target`,
/// `d3d11-subsystem.hpp:500-511`), device-free.
#[derive(Clone, Copy, Debug)]
pub struct SwapTarget {
    pub is_render_target: bool,
    pub format: gs_color_format,
    pub width: u32,
    pub height: u32,
    pub dxgi_format_resource: i32,
    pub dxgi_format_view: i32,
    pub dxgi_format_view_linear: i32,
    pub texture: *mut c_void,
    pub rtv: *mut c_void,
    pub rtv_linear: *mut c_void,
}

impl SwapTarget {
    /// Clears the target's COM handles in C's `Resize` release order
    /// (`d3d11-subsystem.cpp.hpp:159-161`: texture, RTV, linear RTV) and
    /// returns them so the caller releases each reference.
    pub fn release(&mut self) -> [*mut c_void; 3] {
        let refs = [self.texture, self.rtv, self.rtv_linear];
        self.texture = core::ptr::null_mut();
        self.rtv = core::ptr::null_mut();
        self.rtv_linear = core::ptr::null_mut();
        refs
    }

    /// The embedded target as the scalar view [`TargetFields`] that both it
    /// and a heap `Texture2d` project to for `device_clear` and
    /// `FlushOutputViews` (#7423 section 7).
    pub fn fields(&self) -> TargetFields {
        TargetFields {
            texture: self.texture,
            render_target: self.rtv,
            render_target_linear: self.rtv_linear,
            width: self.width,
            height: self.height,
            format: self.format,
            dxgi_format_view: self.dxgi_format_view,
            dxgi_format_view_linear: self.dxgi_format_view_linear,
        }
    }
}

/// The render-target view shape shared by the swap chain's embedded
/// `SwapTarget` and a heap `Texture2d` (`gs_texture_2d` in
/// `d3d11-subsystem.hpp:465-511`).
#[derive(Clone, Copy, Debug)]
pub struct TargetFields {
    pub texture: *mut c_void,
    pub render_target: *mut c_void,
    pub render_target_linear: *mut c_void,
    pub width: u32,
    pub height: u32,
    pub format: gs_color_format,
    pub dxgi_format_view: i32,
    pub dxgi_format_view_linear: i32,
}

/// The embedded swap-chain depth-stencil (`gs_zstencil_buffer zs`,
/// `d3d11-subsystem.hpp:609-615`), device-free.
#[derive(Clone, Copy, Debug)]
pub struct SwapZStencil {
    pub device: *mut c_void,
    pub format: gs_zstencil_format,
    pub dxgi_format: i32,
    pub width: u32,
    pub height: u32,
    pub texture: *mut c_void,
    pub view: *mut c_void,
}

impl SwapZStencil {
    /// Clears the depth-stencil's COM handles in C's `Resize` release order
    /// (`d3d11-subsystem.cpp.hpp:162-163`: texture, view) and returns them
    /// so the caller releases each reference.
    pub fn release(&mut self) -> [*mut c_void; 2] {
        let refs = [self.texture, self.view];
        self.texture = core::ptr::null_mut();
        self.view = core::ptr::null_mut();
        refs
    }
}

/// The COM references `SwapChainState::begin_resize` released, in C's
/// release order, plus the `ResizeBuffers` dimensions.
pub struct ResizeRelease {
    pub target: [*mut c_void; 3],
    pub zs: [*mut c_void; 2],
    pub cx: u32,
    pub cy: u32,
}

/// Pure bookkeeping of a `gs_swap_chain` (`d3d11-subsystem.hpp:815-846`):
/// init data, descriptor, color space and the embedded target/zs scalar
/// state. COM calls stay in `swapchain.rs`.
#[derive(Clone, Copy, Debug)]
pub struct SwapChainState {
    pub init_data: InitData,
    pub swap_desc: DxgiSwapChainDesc,
    pub space: gs_color_space,
    pub target: SwapTarget,
    pub zs: SwapZStencil,
}

impl SwapChainState {
    /// A fresh swap-chain state before `Init()`: all COM handles NULL, both
    /// DXGI formats zero, `space` as `make_swap_desc` selected it.
    pub fn new(init_data: InitData, swap_desc: DxgiSwapChainDesc, space: gs_color_space) -> Self {
        Self {
            init_data,
            swap_desc,
            space,
            target: SwapTarget {
                is_render_target: false,
                format: GS_UNKNOWN,
                width: 0,
                height: 0,
                dxgi_format_resource: DXGI_FORMAT_UNKNOWN,
                dxgi_format_view: DXGI_FORMAT_UNKNOWN,
                dxgi_format_view_linear: DXGI_FORMAT_UNKNOWN,
                texture: core::ptr::null_mut(),
                rtv: core::ptr::null_mut(),
                rtv_linear: core::ptr::null_mut(),
            },
            zs: SwapZStencil {
                device: core::ptr::null_mut(),
                format: GS_ZS_NONE,
                dxgi_format: DXGI_FORMAT_UNKNOWN,
                width: 0,
                height: 0,
                texture: core::ptr::null_mut(),
                view: core::ptr::null_mut(),
            },
        }
    }

    /// `gs_swap_chain::Init`'s bookkeeping (`d3d11-subsystem.cpp.hpp:201-218`):
    /// the target is a render target in `init_data.format` with DXGI formats
    /// for `effective_format`; the embedded zs records its device, format
    /// and DXGI format.
    pub fn init(&mut self, device: *mut c_void, effective_format: gs_color_format) {
        self.target.is_render_target = true;
        self.target.format = self.init_data.format;
        self.commit_formats(effective_format);
        self.zs.device = device;
        self.zs.format = self.init_data.zsformat;
        self.zs.dxgi_format = convert_gs_zstencil_format(self.init_data.zsformat);
    }

    /// `Resize` steps 1-3 (`d3d11-subsystem.cpp.hpp:159-176`): releases the
    /// target and zs handles (returned for the caller to Release), then
    /// stores the unfilled request in `init_data.cx/cy`, then fills zero
    /// dimensions from `client_rect` (`None` = `GetClientRect` failed ->
    /// zeros). The target/zs dimensions, formats, `space` and invalidation
    /// are untouched until the resize succeeds.
    pub fn begin_resize(
        &mut self,
        cx: u32,
        cy: u32,
        client_rect: Option<(u32, u32)>,
    ) -> ResizeRelease {
        let target = self.target.release();
        let zs = self.zs.release();
        self.init_data.cx = cx;
        self.init_data.cy = cy;
        let (filled_cx, filled_cy) = fill_resize_dimensions(cx, cy, client_rect);
        ResizeRelease {
            target,
            zs,
            cx: filled_cx,
            cy: filled_cy,
        }
    }

    /// `Resize` step 6 (`d3d11-subsystem.cpp.hpp:194-196`): the target's
    /// DXGI format triple for `format`.
    pub fn commit_formats(&mut self, format: gs_color_format) {
        self.target.dxgi_format_resource = convert_gs_texture_format_resource(format);
        self.target.dxgi_format_view = convert_gs_texture_format_view(format);
        self.target.dxgi_format_view_linear = convert_gs_texture_format_view_linear(format);
    }

    /// `InitTarget`'s bookkeeping (`d3d11-subsystem.cpp.hpp:113-114`): the
    /// target dimensions change when the new back buffer is created.
    pub fn set_target_size(&mut self, cx: u32, cy: u32) {
        self.target.width = cx;
        self.target.height = cy;
    }

    /// `InitZStencilBuffer`'s bookkeeping (`d3d11-subsystem.cpp.hpp:143-146`):
    /// the zs dimensions change and the returned flag says whether to run
    /// `InitBuffer`.
    pub fn begin_zstencil(&mut self, cx: u32, cy: u32) -> bool {
        self.zs.width = cx;
        self.zs.height = cy;
        should_init_zstencil(self.zs.format, cx, cy)
    }
}

/// `Resize`'s zero-dimension fill (`d3d11-subsystem.cpp.hpp:168-176`):
/// with a zero dimension, the zeroed `RECT`'s right/bottom fill it (zeros
/// when `GetClientRect` failed).
pub fn fill_resize_dimensions(cx: u32, cy: u32, client_rect: Option<(u32, u32)>) -> (u32, u32) {
    if cx != 0 && cy != 0 {
        return (cx, cy);
    }
    let (right, bottom) = client_rect.unwrap_or((0, 0));
    (
        if cx == 0 { right } else { cx },
        if cy == 0 { bottom } else { cy },
    )
}

/// `device_clear`'s depth/stencil flag mapping
/// (`d3d11-subsystem.cpp.hpp:2515-2521`): `GS_CLEAR_DEPTH` ->
/// `D3D11_CLEAR_DEPTH`, `GS_CLEAR_STENCIL` -> `D3D11_CLEAR_STENCIL`.
pub fn depth_stencil_clear_flags(clear_flags: u32) -> u32 {
    let mut flags = 0;
    if clear_flags & GS_CLEAR_DEPTH != 0 {
        flags |= D3D11_CLEAR_DEPTH;
    }
    if clear_flags & GS_CLEAR_STENCIL != 0 {
        flags |= D3D11_CLEAR_STENCIL;
    }
    flags
}

/// `device_clear`'s RTV choice (`d3d11-subsystem.cpp.hpp:2506-2507`): the
/// linear view when framebuffer sRGB is enabled, the regular view otherwise.
pub fn select_target_view(fields: &TargetFields, srgb: bool) -> *mut c_void {
    if srgb {
        fields.render_target_linear
    } else {
        fields.render_target
    }
}

/// `select_target_view` for the swap chain's embedded target (kept for the
/// #7422 pure tests).
pub fn select_render_target_view(target: &SwapTarget, srgb: bool) -> *mut c_void {
    select_target_view(&target.fields(), srgb)
}

/// `D3D11PipelineState::SlotRange` (`d3d11-pipeline-state.hpp:18-21`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SlotRange {
    pub start: u32,
    pub count: u32,
}

/// The render-target/SRV/sampler/shader bookkeeping subset of
/// `D3D11PipelineState` (`d3d11-pipeline-state.hpp:23-37`) with its
/// deferred shader and sampler flush methods
/// (`d3d11-pipeline-state.hpp:57-209`).
#[derive(Clone, Copy, Debug)]
pub struct PipelineState {
    pub cur_vertex_shader: *const c_void,
    pub bound_vertex_shader: *const c_void,
    pub cur_pixel_shader: *const c_void,
    pub bound_pixel_shader: *const c_void,
    pub desired_samplers: [*const c_void; GS_MAX_TEXTURES],
    pub bound_samplers: [*const c_void; GS_MAX_TEXTURES],
    pub sampler_dirty_mask: u32,
    pub bound_textures: [*const c_void; GS_MAX_TEXTURES],
    pub bound_texture_views: [*const c_void; GS_MAX_TEXTURES],
    pub bound_texture_resources: [*const c_void; GS_MAX_TEXTURES],
    pub bound_texture_mask: u32,
    pub bound_render_target_resource: *const c_void,
}

impl Default for PipelineState {
    fn default() -> Self {
        Self {
            cur_vertex_shader: core::ptr::null(),
            bound_vertex_shader: core::ptr::null(),
            cur_pixel_shader: core::ptr::null(),
            bound_pixel_shader: core::ptr::null(),
            desired_samplers: [core::ptr::null(); GS_MAX_TEXTURES],
            bound_samplers: [core::ptr::null(); GS_MAX_TEXTURES],
            sampler_dirty_mask: 0,
            bound_textures: [core::ptr::null(); GS_MAX_TEXTURES],
            bound_texture_views: [core::ptr::null(); GS_MAX_TEXTURES],
            bound_texture_resources: [core::ptr::null(); GS_MAX_TEXTURES],
            bound_texture_mask: 0,
            bound_render_target_resource: core::ptr::null(),
        }
    }
}

impl PipelineState {
    /// `SetVertexShader` (`d3d11-pipeline-state.hpp:59`): updates the
    /// logical VS; hardware binding is deferred to `flush_vertex_shader`.
    pub fn set_vertex_shader(&mut self, vs: *const c_void) {
        self.cur_vertex_shader = vs;
    }

    /// `FlushVertexShader` (`d3d11-pipeline-state.hpp:61-69`): false when
    /// the hardware-bound VS already matches; otherwise records the new
    /// bound shader and returns it in `out_vs`.
    pub fn flush_vertex_shader(&mut self, out_vs: &mut *const c_void) -> bool {
        if self.bound_vertex_shader == self.cur_vertex_shader {
            return false;
        }
        self.bound_vertex_shader = self.cur_vertex_shader;
        *out_vs = self.cur_vertex_shader;
        true
    }

    /// `InvalidateVertexShader` (`d3d11-pipeline-state.hpp:72-85`): clears
    /// a destroyed VS from the logical and bound slots; true when the
    /// caller must unbind VS, input layout and constants on D3D11.
    pub fn invalidate_vertex_shader(&mut self, vs: *const c_void) -> bool {
        if vs.is_null() {
            return false;
        }
        if self.cur_vertex_shader == vs {
            self.cur_vertex_shader = core::ptr::null();
        }
        if self.bound_vertex_shader == vs {
            self.bound_vertex_shader = core::ptr::null();
            return true;
        }
        false
    }

    /// `SetPixelShader` (`d3d11-pipeline-state.hpp:89-103`): updates the
    /// logical PS and, when both `ps` and `default_samplers` are present,
    /// records the desired default samplers and the dirty mask.
    pub fn set_pixel_shader(
        &mut self,
        ps: *const c_void,
        default_samplers: Option<&[*const c_void; GS_MAX_TEXTURES]>,
    ) {
        self.cur_pixel_shader = ps;
        let Some(default_samplers) = default_samplers else {
            return;
        };
        if ps.is_null() {
            return;
        }
        for i in 0..GS_MAX_TEXTURES {
            self.desired_samplers[i] = default_samplers[i];
            if self.desired_samplers[i] != self.bound_samplers[i] {
                self.sampler_dirty_mask |= 1u32 << i;
            } else {
                self.sampler_dirty_mask &= !(1u32 << i);
            }
        }
    }

    /// `FlushPixelShader` (`d3d11-pipeline-state.hpp:105-113`): false when
    /// the hardware-bound PS already matches; otherwise records the new
    /// bound shader and returns it in `out_ps`.
    pub fn flush_pixel_shader(&mut self, out_ps: &mut *const c_void) -> bool {
        if self.bound_pixel_shader == self.cur_pixel_shader {
            return false;
        }
        self.bound_pixel_shader = self.cur_pixel_shader;
        *out_ps = self.cur_pixel_shader;
        true
    }

    /// `InvalidatePixelShader` (`d3d11-pipeline-state.hpp:116-129`): clears
    /// a destroyed PS from the logical and bound slots; true when the
    /// caller must unbind PS and constants on D3D11.
    pub fn invalidate_pixel_shader(&mut self, ps: *const c_void) -> bool {
        if ps.is_null() {
            return false;
        }
        if self.cur_pixel_shader == ps {
            self.cur_pixel_shader = core::ptr::null();
        }
        if self.bound_pixel_shader == ps {
            self.bound_pixel_shader = core::ptr::null();
            return true;
        }
        false
    }

    /// `FlushSamplers` (`d3d11-pipeline-state.hpp:146-168`): when any slot
    /// is dirty, copies the desired states into the bound ones over the
    /// minimal contiguous span and returns that span as `Some(range)`.
    pub fn flush_samplers(&mut self) -> Option<SlotRange> {
        if self.sampler_dirty_mask == 0 {
            return None;
        }
        let mut first = GS_MAX_TEXTURES;
        let mut last = 0usize;
        for i in 0..GS_MAX_TEXTURES {
            if self.sampler_dirty_mask & (1u32 << i) != 0 {
                if first == GS_MAX_TEXTURES {
                    first = i;
                }
                last = i;
            }
        }
        for i in first..=last {
            self.bound_samplers[i] = self.desired_samplers[i];
        }
        self.sampler_dirty_mask = 0;
        Some(SlotRange {
            start: first as u32,
            count: (last - first + 1) as u32,
        })
    }

    /// `SetSamplerImmediate` (`d3d11-pipeline-state.hpp:172-184`): an
    /// immediate override of `desired_samplers`/`bound_samplers` for
    /// `unit`; true only when the hardware slot actually changes.
    pub fn set_sampler_immediate(&mut self, unit: usize, sampler_state: *const c_void) -> bool {
        if unit >= GS_MAX_TEXTURES {
            return false;
        }
        self.desired_samplers[unit] = sampler_state;
        self.sampler_dirty_mask &= !(1u32 << unit);
        if self.bound_samplers[unit] == sampler_state {
            return false;
        }
        self.bound_samplers[unit] = sampler_state;
        true
    }

    /// `UnbindTexture` (`d3d11-pipeline-state.hpp:269-291`): clears every
    /// bound SRV slot whose texture or resource matches and returns the mask
    /// of cleared slots. Zero when both arguments are NULL or nothing is
    /// bound.
    pub fn unbind_texture(&mut self, tex: *const c_void, resource: *const c_void) -> u32 {
        if (tex.is_null() && resource.is_null()) || self.bound_texture_mask == 0 {
            return 0;
        }
        let mut cleared_mask = 0u32;
        for i in 0..GS_MAX_TEXTURES {
            let bit = 1u32 << i;
            if self.bound_texture_mask & bit == 0 {
                continue;
            }
            let tex_matches = !tex.is_null() && self.bound_textures[i] == tex;
            let resource_matches =
                !resource.is_null() && self.bound_texture_resources[i] == resource;
            if tex_matches || resource_matches {
                self.bound_textures[i] = core::ptr::null();
                self.bound_texture_views[i] = core::ptr::null();
                self.bound_texture_resources[i] = core::ptr::null();
                self.bound_texture_mask &= !bit;
                cleared_mask |= bit;
            }
        }
        cleared_mask
    }

    /// `ClearAllBoundTextures` (`d3d11-pipeline-state.hpp:293-319`): false
    /// when nothing is bound; otherwise zeroes the first..=last occupied
    /// span (intermediates included), clears the mask, writes the span to
    /// `range` and returns true.
    pub fn clear_all_bound_textures(&mut self, range: &mut SlotRange) -> bool {
        if self.bound_texture_mask == 0 {
            return false;
        }
        let mut first = GS_MAX_TEXTURES;
        let mut last = 0usize;
        for i in 0..GS_MAX_TEXTURES {
            if self.bound_texture_mask & (1u32 << i) != 0 {
                if first == GS_MAX_TEXTURES {
                    first = i;
                }
                last = i;
            }
        }
        for i in first..=last {
            self.bound_textures[i] = core::ptr::null();
            self.bound_texture_views[i] = core::ptr::null();
            self.bound_texture_resources[i] = core::ptr::null();
        }
        self.bound_texture_mask = 0;
        range.start = first as u32;
        range.count = (last - first + 1) as u32;
        true
    }

    /// `pipelineState.Reset()` (`d3d11-pipeline-state.hpp:26-32`): every
    /// logical and bound slot returns to its default.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// `IsResourceBoundAsRenderTarget` (`d3d11-pipeline-state.hpp:234-237`).
    pub fn is_resource_bound_as_render_target(&self, resource: *const c_void) -> bool {
        !resource.is_null() && self.bound_render_target_resource == resource
    }

    /// `ClearBoundRenderTarget` (`d3d11-pipeline-state.hpp:267`).
    pub fn clear_bound_render_target(&mut self) {
        self.bound_render_target_resource = core::ptr::null();
    }

    /// `SetBoundRenderTarget` (`d3d11-pipeline-state.hpp:265`): stores the
    /// resource (NULL included) `OMSetRenderTargets` was last given.
    pub fn set_bound_render_target(&mut self, resource: *const c_void) {
        self.bound_render_target_resource = resource;
    }

    /// `BindTexture` (`d3d11-pipeline-state.hpp:214-232`): false for an
    /// out-of-range unit or an identical triple (including a NULL `view` on
    /// an already-NULL slot); otherwise stores the triple and tracks the
    /// slot in `bound_texture_mask` only while `view` is non-NULL.
    pub fn bind_texture(
        &mut self,
        unit: usize,
        tex: *const c_void,
        view: *const c_void,
        resource: *const c_void,
    ) -> bool {
        if unit >= GS_MAX_TEXTURES {
            return false;
        }
        if self.bound_textures[unit] == tex
            && self.bound_texture_views[unit] == view
            && self.bound_texture_resources[unit] == resource
        {
            return false;
        }
        self.bound_textures[unit] = tex;
        self.bound_texture_views[unit] = view;
        self.bound_texture_resources[unit] = resource;
        if !view.is_null() && !resource.is_null() && self.bound_render_target_resource == resource {
            self.bound_render_target_resource = core::ptr::null();
        }
        if !view.is_null() {
            self.bound_texture_mask |= 1u32 << unit;
        } else {
            self.bound_texture_mask &= !(1u32 << unit);
        }
        true
    }

    /// `UnbindHazardSRVsForRenderTarget`
    /// (`d3d11-pipeline-state.hpp:243-263`): clears every bound SRV slot
    /// whose resource is `rtv_resource` and returns the mask of cleared
    /// slots.
    pub fn unbind_hazard_srvs_for_render_target(&mut self, rtv_resource: *const c_void) -> u32 {
        if rtv_resource.is_null() || self.bound_texture_mask == 0 {
            return 0;
        }
        let mut cleared_mask = 0u32;
        for i in 0..GS_MAX_TEXTURES {
            let bit = 1u32 << i;
            if self.bound_texture_mask & bit == 0 {
                continue;
            }
            if self.bound_texture_resources[i] == rtv_resource {
                self.bound_textures[i] = core::ptr::null();
                self.bound_texture_views[i] = core::ptr::null();
                self.bound_texture_resources[i] = core::ptr::null();
                self.bound_texture_mask &= !bit;
                cleared_mask |= bit;
            }
        }
        cleared_mask
    }

    /// `SetDesiredSampler` (`d3d11-pipeline-state.hpp:131-142`): records the
    /// desired state and marks the slot dirty only while it differs from
    /// the hardware-bound state.
    pub fn set_desired_sampler(&mut self, unit: usize, sampler_state: *const c_void) {
        if unit >= GS_MAX_TEXTURES {
            return;
        }
        self.desired_samplers[unit] = sampler_state;
        if self.desired_samplers[unit] != self.bound_samplers[unit] {
            self.sampler_dirty_mask |= 1u32 << unit;
        } else {
            self.sampler_dirty_mask &= !(1u32 << unit);
        }
    }

    /// `InvalidateSampler` (`d3d11-pipeline-state.hpp:188-209`): NULL -> 0;
    /// otherwise clears `sampler_state` from every desired and bound slot,
    /// returning the mask of bound slots the caller must unbind.
    pub fn invalidate_sampler(&mut self, sampler_state: *const c_void) -> u32 {
        if sampler_state.is_null() {
            return 0;
        }
        let mut unbound_mask = 0u32;
        for i in 0..GS_MAX_TEXTURES {
            let bit = 1u32 << i;
            if self.desired_samplers[i] == sampler_state {
                self.desired_samplers[i] = core::ptr::null();
            }
            if self.bound_samplers[i] == sampler_state {
                self.bound_samplers[i] = core::ptr::null();
                unbound_mask |= bit;
            }
            if self.desired_samplers[i] != self.bound_samplers[i] {
                self.sampler_dirty_mask |= bit;
            } else {
                self.sampler_dirty_mask &= !bit;
            }
        }
        unbound_mask
    }
}

/// `clear_textures` (`d3d11-subsystem.cpp.hpp:2084-2096`): clears every
/// bound SRV through the pipeline tracker; false when nothing was bound,
/// otherwise `range` holds the span the caller must zero and unbind.
pub fn clear_textures(pipeline: &mut PipelineState, range: &mut SlotRange) -> bool {
    pipeline.clear_all_bound_textures(range)
}

/// `UnbindShaderResourceSlots` (`d3d11-subsystem.cpp.hpp:896-912`): walks
/// `slot_mask` in contiguous runs; for each run calls `clear_slot(slot)` on
/// every slot of the run and then `unbind(start, count)` once.
pub fn unbind_shader_resource_slots(
    slot_mask: u32,
    mut clear_slot: impl FnMut(u32),
    mut unbind: impl FnMut(u32, u32),
) {
    let mut slot = 0u32;
    while slot < GS_MAX_TEXTURES as u32 {
        if slot_mask & (1u32 << slot) == 0 {
            slot += 1;
            continue;
        }
        let start = slot;
        while slot < GS_MAX_TEXTURES as u32 && slot_mask & (1u32 << slot) != 0 {
            clear_slot(slot);
            slot += 1;
        }
        unbind(start, slot - start);
    }
}

/// The pure render-target / sRGB / swap-chain-identity subset of
/// `gs_device` (`d3d11-subsystem.hpp:972-998`). `cur_render_target` and
/// `cur_zstencil_buffer` are identity tokens: NULL, the active swap chain's
/// embedded target/zs addresses, or a standalone `gs_zstencil_buffer`.
#[derive(Clone, Copy, Debug)]
pub struct DeviceCore {
    pub cur_render_target: *mut c_void,
    pub cur_zstencil_buffer: *mut c_void,
    pub cur_render_side: c_int,
    pub cur_color_space: gs_color_space,
    pub cur_framebuffer_srgb: bool,
    pub cur_framebuffer_invalidate: bool,
    /// C's `curTextures`: the texture handles bound per SRV slot.
    pub cur_textures: [*mut c_void; GS_MAX_TEXTURES],
    /// The active swap chain's identity token (NULL when none is loaded).
    pub cur_swap_chain: *mut c_void,
    /// Address of the active swap chain's embedded render target.
    pub swap_target: *mut c_void,
    /// Address of the active swap chain's embedded depth-stencil.
    pub swap_zs: *mut c_void,
    pub pipeline_state: PipelineState,
}

impl Default for DeviceCore {
    fn default() -> Self {
        Self {
            cur_render_target: core::ptr::null_mut(),
            cur_zstencil_buffer: core::ptr::null_mut(),
            cur_render_side: 0,
            cur_color_space: GS_CS_SRGB,
            cur_framebuffer_srgb: false,
            cur_framebuffer_invalidate: false,
            cur_textures: [core::ptr::null_mut(); GS_MAX_TEXTURES],
            cur_swap_chain: core::ptr::null_mut(),
            swap_target: core::ptr::null_mut(),
            swap_zs: core::ptr::null_mut(),
            pipeline_state: PipelineState::default(),
        }
    }
}

/// A swap chain's identity tokens as `device_load_swapchain` needs them:
/// the heap handle, the embedded target/zs addresses and the color space.
#[derive(Clone, Copy, Debug)]
pub struct SwapChainToken {
    pub handle: *mut c_void,
    pub target: *mut c_void,
    pub zs: *mut c_void,
    pub space: gs_color_space,
}

impl DeviceCore {
    /// `device_set_render_target_internal` (`d3d11-subsystem.cpp.hpp:2169-2198`),
    /// in C's order: substitute the active swap chain's embedded objects for
    /// NULLs; an equal pair updates only `cur_color_space`; a non-NULL
    /// texture that is not the active swap chain's embedded target is
    /// rejected (returns false, no state change); a changed tuple assigns
    /// all fields, resets `cur_render_side` and invalidates the framebuffer.
    pub fn set_render_target(
        &mut self,
        tex: *mut c_void,
        zstencil: *mut c_void,
        space: gs_color_space,
    ) -> bool {
        // The identity-only caller cannot see a heap texture's type: the
        // only 2D tokens it can pass are NULL and the swap chain's
        // embedded target.
        let tex_is_2d =
            tex.is_null() || (!self.cur_swap_chain.is_null() && tex == self.swap_target);
        self.set_render_target_with_type(tex, zstencil, space, tex_is_2d)
    }

    /// `device_set_render_target_internal` (`d3d11-subsystem.cpp.hpp:2169-2198`)
    /// with the texture's type supplied by the caller, in C's order:
    /// substitute the active swap chain's embedded objects for NULLs; an
    /// equal pair updates only `cur_color_space`; a non-NULL texture that is
    /// not 2D is rejected (returns false, no state change); a changed tuple
    /// assigns all fields, resets `cur_render_side` and invalidates the
    /// framebuffer.
    pub fn set_render_target_with_type(
        &mut self,
        mut tex: *mut c_void,
        mut zstencil: *mut c_void,
        space: gs_color_space,
        tex_is_2d: bool,
    ) -> bool {
        if !self.cur_swap_chain.is_null() {
            if tex.is_null() {
                tex = self.swap_target;
            }
            if zstencil.is_null() {
                zstencil = self.swap_zs;
            }
        }

        if self.cur_render_target == tex && self.cur_zstencil_buffer == zstencil {
            self.cur_color_space = space;
        }

        // C checks `tex->type != GS_TEXTURE_2D` after the color-space
        // update; the caller resolves the type because these are tokens.
        if !tex.is_null() && !tex_is_2d {
            return false;
        }

        if self.cur_render_target != tex
            || self.cur_render_side != 0
            || self.cur_zstencil_buffer != zstencil
        {
            self.cur_render_target = tex;
            self.cur_zstencil_buffer = zstencil;
            self.cur_render_side = 0;
            self.cur_color_space = space;
            self.cur_framebuffer_invalidate = true;
        }
        true
    }

    /// `device_load_swapchain`'s state transition
    /// (`d3d11-subsystem.cpp.hpp:2475-2498`): translates the old swap
    /// chain's embedded target/zs references to NULL, stores the new swap
    /// chain's identity, then binds `(target, zs, new.space)` (or
    /// `GS_CS_SRGB` when unloading). A cube render target keeps its side
    /// and is re-bound through the cube path.
    pub fn load_swapchain(&mut self, new: Option<SwapChainToken>) -> bool {
        self.load_swapchain_with_cube(new, false)
    }

    /// [`Self::load_swapchain`] with the carried-over render target's type
    /// supplied by the caller, because the identity-only core cannot see a
    /// heap texture's type.
    pub fn load_swapchain_with_cube(
        &mut self,
        new: Option<SwapChainToken>,
        cur_is_cube: bool,
    ) -> bool {
        let mut target = self.cur_render_target;
        let mut zs = self.cur_zstencil_buffer;
        if !self.cur_swap_chain.is_null() {
            if target == self.swap_target {
                target = core::ptr::null_mut();
            }
            if zs == self.swap_zs {
                zs = core::ptr::null_mut();
            }
        }
        if cur_is_cube && !target.is_null() {
            let side = self.cur_render_side;
            match new {
                Some(token) => {
                    self.cur_swap_chain = token.handle;
                    self.swap_target = token.target;
                    self.swap_zs = token.zs;
                    if zs.is_null() {
                        zs = token.zs;
                    }
                    if self.cur_render_target != target
                        || self.cur_zstencil_buffer != zs
                        || self.cur_render_side != side
                    {
                        self.cur_render_target = target;
                        self.cur_zstencil_buffer = zs;
                        self.cur_render_side = side;
                        self.cur_color_space = GS_CS_SRGB;
                        self.cur_framebuffer_invalidate = true;
                    }
                    true
                }
                None => {
                    self.cur_swap_chain = core::ptr::null_mut();
                    self.swap_target = core::ptr::null_mut();
                    self.swap_zs = core::ptr::null_mut();
                    if self.cur_render_target != target
                        || self.cur_zstencil_buffer != zs
                        || self.cur_render_side != side
                    {
                        self.cur_render_target = target;
                        self.cur_zstencil_buffer = zs;
                        self.cur_render_side = side;
                        self.cur_color_space = GS_CS_SRGB;
                        self.cur_framebuffer_invalidate = true;
                    }
                    true
                }
            }
        } else {
            // The carried-over target was accepted when it was bound, so it
            // is a 2D texture (or NULL) by construction.
            match new {
                Some(token) => {
                    self.cur_swap_chain = token.handle;
                    self.swap_target = token.target;
                    self.swap_zs = token.zs;
                    self.set_render_target_with_type(target, zs, token.space, true)
                }
                None => {
                    self.cur_swap_chain = core::ptr::null_mut();
                    self.swap_target = core::ptr::null_mut();
                    self.swap_zs = core::ptr::null_mut();
                    self.set_render_target_with_type(target, zs, GS_CS_SRGB, true)
                }
            }
        }
    }

    /// `device_get_render_target` (`d3d11-subsystem.cpp.hpp:2151-2158`):
    /// hides the active swap chain's embedded target. With no swap chain
    /// the stored pointer is returned unchanged (C's comparison through a
    /// NULL `curSwapChain` is UB).
    pub fn visible_render_target(&self) -> *mut c_void {
        if !self.cur_swap_chain.is_null() && self.cur_render_target == self.swap_target {
            core::ptr::null_mut()
        } else {
            self.cur_render_target
        }
    }

    /// `device_get_zstencil_target` (`d3d11-subsystem.cpp.hpp:2160-2167`).
    pub fn visible_zstencil_target(&self) -> *mut c_void {
        if !self.cur_swap_chain.is_null() && self.cur_zstencil_buffer == self.swap_zs {
            core::ptr::null_mut()
        } else {
            self.cur_zstencil_buffer
        }
    }

    /// `gs_device::UnbindTextureFromDevice` (`d3d11-subsystem.cpp.hpp:931-953`),
    /// pure part: returns the SRV slot mask to unbind and whether
    /// `resource` was the bound render target (so the caller must clear the
    /// OM render targets). Clears `cur_render_target` if it is `tex`.
    pub fn unbind_texture_from_device(
        &mut self,
        tex: *mut c_void,
        resource: *mut c_void,
    ) -> (u32, bool) {
        if tex.is_null() {
            return (0, false);
        }
        let srv_mask = self.pipeline_state.unbind_texture(tex, resource);
        if self.cur_render_target == tex {
            self.cur_render_target = core::ptr::null_mut();
            self.cur_framebuffer_invalidate = true;
        }
        let bound_rt = self
            .pipeline_state
            .is_resource_bound_as_render_target(resource);
        if bound_rt {
            self.pipeline_state.clear_bound_render_target();
            self.cur_framebuffer_invalidate = true;
        }
        (srv_mask, bound_rt)
    }

    /// `device_enable_framebuffer_srgb` (`d3d11-subsystem.cpp.hpp:2245-2251`):
    /// stores only a changed value and invalidates the framebuffer.
    pub fn enable_framebuffer_srgb(&mut self, enable: bool) {
        if self.cur_framebuffer_srgb != enable {
            self.cur_framebuffer_srgb = enable;
            self.cur_framebuffer_invalidate = true;
        }
    }
}

/// `HRESULT_FROM_WIN32` (winerror.h): non-positive values pass through
/// unchanged; positive Win32 error codes gain `FACILITY_WIN32` and the
/// error severity bit.
pub fn hr_from_win32(code: i32) -> i32 {
    if code <= 0 {
        code
    } else {
        (0x8007_0000u32 | (code as u32 & 0xffff)) as i32
    }
}

/// `IsInternalVideoOutput` (`d3d11-subsystem.cpp.hpp:1172-1183`): true for
/// an integrated display panel (`INTERNAL`, `DISPLAYPORT_EMBEDDED`,
/// `UDI_EMBEDDED`).
pub fn is_internal_video_output(technology: i32) -> bool {
    const DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL: i32 = i32::MIN;
    const DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED: i32 = 11;
    const DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED: i32 = 13;
    matches!(
        technology,
        DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL
            | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED
            | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED
    )
}

/// `GetSdrMaxNits`'s conversion (`d3d11-subsystem.cpp.hpp:1306`):
/// `(SDRWhiteLevel * 80) / 1000`.
pub fn sdr_white_level_to_nits(sdr_white_level: u32) -> u32 {
    sdr_white_level.wrapping_mul(80) / 1000
}

/// C's `HRError`: a static message and the failing HRESULT
/// (`d3d11-subsystem.cpp.hpp`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HRError {
    pub message: &'static CStr,
    pub hr: i32,
}

impl HRError {
    pub const fn new(message: &'static CStr, hr: i32) -> Self {
        Self { message, hr }
    }
}

// Thrown `HRError` messages (issue section 14), verbatim from the oracle.
pub const ERR_GET_SWAP_BUFFER_TEXTURE: &CStr = c"Failed to get swap buffer texture";
pub const ERR_CREATE_SWAP_RTV: &CStr = c"Failed to create swap RTV";
pub const ERR_CREATE_LINEAR_SWAP_RTV: &CStr = c"Failed to create linear swap RTV";
pub const ERR_RESIZE_SWAP_BUFFERS: &CStr = c"Failed to resize swap buffers";
pub const ERR_SET_COLOR_SPACE: &CStr = c"Failed to set color space";
pub const ERR_CREATE_SWAP_CHAIN: &CStr = c"Failed to create swap chain";
pub const ERR_GET_FRAME_LATENCY_WAITABLE_OBJECT: &CStr = c"Failed to GetFrameLatencyWaitableObject";
pub const ERR_CREATE_DXGIFACTORY: &CStr = c"Failed to create DXGIFactory";
pub const ERR_CREATE_DEPTH_STENCIL_TEXTURE: &CStr = c"Failed to create depth stencil texture";
pub const ERR_CREATE_DEPTH_STENCIL_VIEW: &CStr = c"Failed to create depth stencil view";

// Catch logs (`<function> (D3D11): %s (%08lX)`), each followed by
// `LogD3D11ErrorDetails`.
pub const LOG_SWAPCHAIN_CREATE_FAILED: &CStr = c"device_swapchain_create (D3D11): %s (%08lX)";
pub const LOG_RESIZE_INTERNAL_FAILED: &CStr = c"device_resize_internal (D3D11): %s (%08lX)";
pub const LOG_ZSTENCIL_CREATE_FAILED: &CStr = c"device_zstencil_create (D3D11): %s (%08lX)";
// C lets the `get_next_space` `HRError` propagate out of the
// `device_resize` / `device_update_color_space` exports before any resize;
// these are the export-level catch tags the Rust arms log it under.
pub const LOG_RESIZE_FAILED: &CStr = c"device_resize (D3D11): %s (%08lX)";
pub const LOG_UPDATE_COLOR_SPACE_FAILED: &CStr = c"device_update_color_space (D3D11): %s (%08lX)";
pub const LOG_DEVICE_REMOVED_REASON: &CStr = c"  Device Removed Reason: %08lX";

// Direct `blog` calls.
pub const LOG_RESIZE_NO_ACTIVE_SWAP: &CStr = c"device_resize (D3D11): No active swap";
pub const LOG_UPDATE_COLOR_SPACE_NO_ACTIVE_SWAP: &CStr =
    c"device_update_color_space (D3D11): No active swap";
pub const LOG_GET_SIZE_NO_ACTIVE_SWAP: &CStr = c"device_get_size (D3D11): no active swap";
pub const LOG_RENDER_TARGET_NOT_2D: &CStr =
    c"device_set_render_target_internal (D3D11): texture is not a 2D texture";
pub const LOG_IS_PRESENT_READY_NO_ACTIVE_SWAP: &CStr =
    c"device_is_present_ready (D3D11): No active swap";
pub const LOG_PRESENT_NO_ACTIVE_SWAP: &CStr = c"device_present (D3D11): No active swap";
