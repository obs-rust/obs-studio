//! Pure, device-free helpers of the D3D11 volume (3D) texture exports: the
//! `D3D11_TEXTURE3D_DESC` builder, the SRV description, the per-level SRD
//! pitch columns, the rebuild fallback descriptor and the texture-type
//! accessor gates, verbatim from `libobs-d3d11/d3d11-texture3d.cpp.hpp`
//! (`:20-190`) and `libobs-d3d11/d3d11-rebuild.cpp.hpp:313-390`.
//!
//! Only `core` is used here: no sibling or crate imports, no `#[no_mangle]`
//! and no `unsafe`. `rust/obs-graphics-d3d11/tests/d3d11/pure.rs` includes
//! this exact file with `#[path]` so Tier 1 tests call the production code
//! without linking the crate rlib, whose exports CGU would duplicate the
//! `obs-graphics` and `obs-c-oracle` symbols in `obs-tests-graphics`.

#![allow(non_camel_case_types, reason = "names mirror the C headers verbatim")]

use core::ffi::c_int;

/// `enum gs_color_format` of `libobs/graphics/graphics.h`.
pub type gs_color_format = c_int;
/// `enum gs_texture_type` of `libobs/graphics/graphics.h`.
pub type gs_texture_type = c_int;

/// `GS_UNKNOWN` (`libobs/graphics/graphics.h:57`).
pub const GS_UNKNOWN: gs_color_format = 0;
/// `GS_BGRA` (`libobs/graphics/graphics.h:60`): the fallback format.
pub const GS_BGRA: gs_color_format = 5;
/// `GS_TEXTURE_2D` (`libobs/graphics/graphics.h:186`): the accessor gate
/// that rejects a handle for the 3D-only queries.
pub const GS_TEXTURE_2D: gs_texture_type = 0;
/// `GS_TEXTURE_3D` (`libobs/graphics/graphics.h:187`).
pub const GS_TEXTURE_3D: gs_texture_type = 1;

/// Texture flags (`libobs/graphics/graphics.h:462-470`).
pub const GS_BUILD_MIPMAPS: u32 = 1 << 0;
pub const GS_DYNAMIC: u32 = 1 << 1;
/// `GS_RENDER_TARGET` (`libobs/graphics/graphics.h:464`): recognized by the
/// builder only to prove it is ignored for a volume texture.
pub const GS_RENDER_TARGET: u32 = 1 << 2;
pub const GS_SHARED_TEX: u32 = 1 << 5;
pub const GS_SHARED_KM_TEX: u32 = 1 << 6;

/// `DXGI_FORMAT_B8G8R8A8_UNORM` (`shared/dxgiformat.h`).
pub const DXGI_FORMAT_B8G8R8A8_UNORM: i32 = 87;
/// `DXGI_FORMAT_B8G8R8A8_UNORM_SRGB` (`shared/dxgiformat.h`).
pub const DXGI_FORMAT_B8G8R8A8_UNORM_SRGB: i32 = 91;

/// D3D11 constants (`d3d11.h`) the descriptor builders use.
pub const D3D11_USAGE_DEFAULT: u32 = 0;
pub const D3D11_USAGE_DYNAMIC: u32 = 2;
pub const D3D11_BIND_SHADER_RESOURCE: u32 = 0x8;
pub const D3D11_CPU_ACCESS_WRITE: u32 = 0x1_0000;
pub const D3D11_RESOURCE_MISC_SHARED: u32 = 0x2;
pub const D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX: u32 = 0x100;
/// `D3D11_SRV_DIMENSION_TEXTURE3D` (`um/d3dcommon.h:323`).
pub const D3D11_SRV_DIMENSION_TEXTURE3D: i32 = 8;

/// `D3D11_TEXTURE3D_DESC` (d3d11.h): 36 bytes, no `ArraySize` and no
/// `SampleDesc` (`d3d11-subsystem.hpp:3030-3041`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct D3d11Texture3DDesc {
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub mip_levels: u32,
    pub format: i32,
    pub usage: u32,
    pub bind_flags: u32,
    pub cpu_access_flags: u32,
    pub misc_flags: u32,
}

/// `D3D11_SHADER_RESOURCE_VIEW_DESC` (d3d11.h) with its `Texture3D` union
/// arm (`MostDetailedMip`, `MipLevels`). Layout-identical to the 2D SRV
/// description in `textures_pure.rs`; each pure module is included
/// standalone, so the 24-byte layout is restated here rather than imported.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct D3d11VolumeSrvDesc {
    pub format: i32,
    pub view_dimension: i32,
    pub most_detailed_mip: u32,
    pub mip_levels: u32,
    pub pad: [u32; 2],
}

/// One level's `(SysMemPitch, SysMemSlicePitch)` pair of
/// `D3D11_SUBRESOURCE_DATA`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SrvPitch {
    pub row: u32,
    pub slice: u32,
}

const _: () = {
    assert!(core::mem::size_of::<D3d11Texture3DDesc>() == 36);
    assert!(core::mem::size_of::<D3d11VolumeSrvDesc>() == 24);
};

/// `gs_texture_3d::InitTexture`'s `td` (`d3d11-texture3d.cpp.hpp:93-155`):
/// a 3D texture with `D3D11_BIND_SHADER_RESOURCE` and no cube/array bits.
/// `GS_RENDER_TARGET` is deliberately ignored - the oracle never adds
/// `D3D11_BIND_RENDER_TARGET` for a volume texture.
pub fn texture3d_desc(
    width: u32,
    height: u32,
    depth: u32,
    dxgi_format_resource: i32,
    levels: u32,
    flags: u32,
) -> D3d11Texture3DDesc {
    let is_dynamic = flags & GS_DYNAMIC != 0;
    let gen_mipmaps = flags & GS_BUILD_MIPMAPS != 0;
    D3d11Texture3DDesc {
        width,
        height,
        depth,
        mip_levels: if gen_mipmaps { 0 } else { levels },
        format: dxgi_format_resource,
        usage: if is_dynamic {
            D3D11_USAGE_DYNAMIC
        } else {
            D3D11_USAGE_DEFAULT
        },
        bind_flags: D3D11_BIND_SHADER_RESOURCE,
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

/// `gs_texture_3d::InitResourceView`'s `viewDesc`
/// (`d3d11-texture3d.cpp.hpp:157-185`): `TEXTURE3D`, `MostDetailedMip = 0`
/// and the same mip-count rule as the 2D SRV.
pub fn volume_srv_desc(format: i32, levels: u32, gen_mipmaps: bool) -> D3d11VolumeSrvDesc {
    D3d11VolumeSrvDesc {
        format,
        view_dimension: D3D11_SRV_DIMENSION_TEXTURE3D,
        most_detailed_mip: 0,
        mip_levels: if gen_mipmaps || levels == 0 {
            u32::MAX
        } else {
            levels
        },
        pad: [0; 2],
    }
}

/// `gs_texture_3d::InitSRD`'s pitch columns (`d3d11-texture3d.cpp.hpp:20-43`):
/// `row = width * bpp / 8`, `slice = height * row`, then `row /= 2` and
/// `slice /= 4` per level. Products are computed in `u64`; an overflow
/// yields `0` (D3D rejects the descriptor instead of the port wrapping).
pub fn volume_srd_pitches(width: u32, height: u32, bpp: u32, actual_levels: u32) -> Vec<SrvPitch> {
    let row_bits = u64::from(width)
        .checked_mul(u64::from(bpp))
        .filter(|bits| *bits <= u64::from(u32::MAX))
        .map(|bits| bits as u32)
        .unwrap_or(0);
    let row = row_bits / 8;
    let mut slice = u64::from(height)
        .checked_mul(u64::from(row))
        .filter(|bytes| *bytes <= u64::from(u32::MAX))
        .map(|bytes| bytes as u32)
        .unwrap_or(0);
    let mut row = row;
    let mut pitches = Vec::with_capacity(actual_levels as usize);
    for _ in 0..actual_levels {
        pitches.push(SrvPitch { row, slice });
        row /= 2;
        slice /= 4;
    }
    pitches
}

/// `gs_texture_3d::RebuildSharedTextureFallback`'s `td`
/// (`d3d11-rebuild.cpp.hpp:313-347`): a 2x2x2 `GS_BGRA` volume with one
/// mip, no misc flags and a shader-resource bind.
pub fn fallback_desc() -> D3d11Texture3DDesc {
    D3d11Texture3DDesc {
        width: 2,
        height: 2,
        depth: 2,
        mip_levels: 1,
        format: DXGI_FORMAT_B8G8R8A8_UNORM,
        usage: D3D11_USAGE_DEFAULT,
        bind_flags: D3D11_BIND_SHADER_RESOURCE,
        cpu_access_flags: 0,
        misc_flags: 0,
    }
}

/// The fallback's SRV description: `TEXTURE3D`, one mip, and the linear
/// (`_SRGB`) view format when `linear` is set.
pub fn fallback_srv_desc(linear: bool) -> D3d11VolumeSrvDesc {
    D3d11VolumeSrvDesc {
        format: if linear {
            DXGI_FORMAT_B8G8R8A8_UNORM_SRGB
        } else {
            DXGI_FORMAT_B8G8R8A8_UNORM
        },
        view_dimension: D3D11_SRV_DIMENSION_TEXTURE3D,
        most_detailed_mip: 0,
        mip_levels: 1,
        pad: [0; 2],
    }
}

/// `gs_voltexture_get_width/_height/_depth`
/// (`d3d11-subsystem.cpp.hpp:2966-2985`): the stored extent for a
/// `GS_TEXTURE_3D`, `0` for anything else (including NULL, which the export
/// maps to the `GS_TEXTURE_2D` type).
pub fn volume_extent(texture_type: gs_texture_type, extent: u32) -> u32 {
    if texture_type == GS_TEXTURE_3D {
        extent
    } else {
        0
    }
}

/// `gs_voltexture_get_color_format`
/// (`d3d11-subsystem.cpp.hpp:2987-2997`): the stored format for a
/// `GS_TEXTURE_3D`, `GS_UNKNOWN` for anything else.
pub fn volume_format(texture_type: gs_texture_type, format: gs_color_format) -> gs_color_format {
    if texture_type == GS_TEXTURE_3D {
        format
    } else {
        GS_UNKNOWN
    }
}
