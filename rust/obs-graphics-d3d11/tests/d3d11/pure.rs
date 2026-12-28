//! Tier 1 tests for the device-free pure helpers: the `gs_create` boot
//! path and the swap-chain / render-target / frame-lifecycle state.
//!
//! The module below is the production source file, included by path exactly
//! as `rust/obs-build/tests/locale_manifest_contract.rs` includes its pure
//! module. Linking the `obs-graphics-d3d11` rlib instead would pull its
//! exports CGU into `obs-tests-graphics`, whose `#[no_mangle]` symbols
//! duplicate `obs-graphics`'s and `obs-c-oracle`'s (`LNK2005`).

#[path = "../../src/ffi/boot_path_pure.rs"]
#[allow(
    dead_code,
    reason = "the production module defines the whole gs_blend_* enum surface; \
              these tests exercise the subset they assert"
)]
mod boot_path_pure;

#[path = "../../src/ffi/shaders_pure.rs"]
#[allow(
    dead_code,
    reason = "the production module defines the whole shader-pure surface; \
              these tests exercise the subset they assert"
)]
mod shaders_pure;
#[path = "../../src/ffi/swapchain_pure.rs"]
#[allow(
    dead_code,
    reason = "the production module defines the whole swapchain-pure surface; \
              these tests exercise the subset they assert"
)]
mod swapchain_pure;
#[path = "../../src/ffi/textures_pure.rs"]
#[allow(
    dead_code,
    reason = "the production module defines the whole texture-pure surface; \
              these tests exercise the subset they assert"
)]
mod textures_pure;

use shaders_pure as sp;
use textures_pure as tp;

use swapchain_pure as sc;

use std::ffi::c_void;

use boot_path_pure::{
    BlendState, BufferDesc, GS_BLEND_INVSRCALPHA, GS_BLEND_ONE, GS_BLEND_OP_ADD, GS_BLEND_OP_MAX,
    GS_BLEND_SRCALPHA, GS_BLEND_ZERO, ValidationError, buffer_desc, free_vb_data_with,
    gs_tvertarray, gs_vb_data, texture_vertex_stride, validate_header, validate_texture_vertex,
};

/// A recognisable, never-dereferenced pointer for the recording callbacks.
fn ptr(value: usize) -> *mut c_void {
    std::ptr::without_provenance_mut(value)
}

#[test]
fn free_order_matches_gs_vbdata_destroy() {
    let mut freed = Vec::new();
    // SAFETY: NULL data returns before touching any pointer.
    unsafe { free_vb_data_with(std::ptr::null_mut(), |p| freed.push(p)) };
    assert!(freed.is_empty(), "NULL data must make no free calls");

    let (points, tangents, colors) = (ptr(0x10), ptr(0x30), ptr(0x40));
    let (uv0, uv2) = (ptr(0x50), ptr(0x70));
    let mut tvarray = [
        gs_tvertarray {
            width: 2,
            array: uv0,
        },
        gs_tvertarray {
            width: 4,
            array: std::ptr::null_mut(),
        },
        gs_tvertarray {
            width: 2,
            array: uv2,
        },
    ];
    let tvarray_ptr = tvarray.as_mut_ptr();
    let mut data = gs_vb_data {
        num: 3,
        points,
        normals: std::ptr::null_mut(),
        tangents,
        colors,
        num_tex: tvarray.len(),
        tvarray: tvarray_ptr,
    };
    let data_ptr: *mut gs_vb_data = &mut data;
    // SAFETY: the structs are live for the call, and the callback only records
    // the pointers it is handed.
    unsafe { free_vb_data_with(data_ptr, |p| freed.push(p)) };

    assert_eq!(
        freed,
        vec![
            points,
            std::ptr::null_mut(),
            tangents,
            colors,
            uv0,
            std::ptr::null_mut(),
            uv2,
            tvarray_ptr.cast(),
            data_ptr.cast(),
        ],
        "gs_vbdata_destroy order: points, normals, tangents, colors, each \
         tvarray[i].array (NULL slots included), tvarray, data"
    );
}

#[test]
fn header_validation_matches_the_constructor_order() {
    let mut data = gs_vb_data {
        num: 0,
        points: ptr(0x10),
        normals: std::ptr::null_mut(),
        tangents: std::ptr::null_mut(),
        colors: std::ptr::null_mut(),
        num_tex: 0,
        tvarray: std::ptr::null_mut(),
    };
    // Zero vertices wins over the rest, and `num == 0` with NULL points still
    // reports the vertex count first (C's order).
    assert_eq!(validate_header(&data), Err(ValidationError::ZeroVertices));
    data.points = std::ptr::null_mut();
    assert_eq!(validate_header(&data), Err(ValidationError::ZeroVertices));

    data.num = 4;
    assert_eq!(validate_header(&data), Err(ValidationError::NoPoints));
    data.points = ptr(0x10);
    assert_eq!(validate_header(&data), Ok(()));
}

#[test]
fn texture_validation_matches_the_constructor_order() {
    let null = std::ptr::null_mut();
    for width in [0, 1, 3, 5] {
        assert_eq!(
            validate_texture_vertex(width, null),
            Err(ValidationError::InvalidTextureVertexSize),
            "width {width} must be rejected before the NULL array"
        );
    }
    for width in [2, 4] {
        assert_eq!(
            validate_texture_vertex(width, null),
            Err(ValidationError::NoTextureVertices)
        );
        assert_eq!(validate_texture_vertex(width, ptr(0x10)), Ok(()));
    }
}

#[test]
fn validation_messages_are_the_c_strings() {
    assert_eq!(
        ValidationError::ZeroVertices.message(),
        c"Cannot initialize vertex buffer with 0 vertices"
    );
    assert_eq!(
        ValidationError::NoPoints.message(),
        c"No points specified for vertex buffer"
    );
    assert_eq!(
        ValidationError::InvalidTextureVertexSize.message(),
        c"Invalid texture vertex size specified"
    );
    assert_eq!(
        ValidationError::NoTextureVertices.message(),
        c"No texture vertices specified"
    );
}

#[test]
fn c_abi_layouts_match_graphics_h_and_d3d11_h() {
    let word = std::mem::size_of::<usize>();
    assert_eq!(std::mem::offset_of!(gs_vb_data, num), 0);
    assert_eq!(std::mem::offset_of!(gs_vb_data, points), word);
    assert_eq!(std::mem::offset_of!(gs_vb_data, normals), 2 * word);
    assert_eq!(std::mem::offset_of!(gs_vb_data, tangents), 3 * word);
    assert_eq!(std::mem::offset_of!(gs_vb_data, colors), 4 * word);
    assert_eq!(std::mem::offset_of!(gs_vb_data, num_tex), 5 * word);
    assert_eq!(std::mem::offset_of!(gs_vb_data, tvarray), 6 * word);
    assert_eq!(std::mem::size_of::<gs_vb_data>(), 7 * word);
    assert_eq!(std::mem::offset_of!(gs_tvertarray, width), 0);
    assert_eq!(std::mem::offset_of!(gs_tvertarray, array), word);
    assert_eq!(std::mem::size_of::<gs_tvertarray>(), 2 * word);
    assert_eq!(std::mem::size_of::<BufferDesc>(), 24);
}

#[test]
fn buffer_desc_maps_usage_and_sizes() {
    let dynamic = buffer_desc(boot_path_pure::VEC3_SIZE, 512, true);
    assert_eq!(dynamic.byte_width, 16 * 512);
    assert_eq!(dynamic.usage, 2, "D3D11_USAGE_DYNAMIC");
    assert_eq!(dynamic.bind_flags, 1, "D3D11_BIND_VERTEX_BUFFER");
    assert_eq!(dynamic.cpu_access_flags, 0x1_0000, "D3D11_CPU_ACCESS_WRITE");
    assert_eq!(dynamic.misc_flags, 0);
    assert_eq!(dynamic.structure_byte_stride, 0);

    let static_desc = buffer_desc(boot_path_pure::COLOR_SIZE, 3, false);
    assert_eq!(static_desc.byte_width, 12);
    assert_eq!(static_desc.usage, 0, "D3D11_USAGE_DEFAULT");
    assert_eq!(static_desc.bind_flags, 1);
    assert_eq!(static_desc.cpu_access_flags, 0);
    assert_eq!(static_desc.misc_flags, 0);
    assert_eq!(static_desc.structure_byte_stride, 0);

    assert_eq!(texture_vertex_stride(2), 8);
    assert_eq!(texture_vertex_stride(4), 16);
    assert_eq!(
        buffer_desc(texture_vertex_stride(2), 4, true).byte_width,
        32
    );
    assert_eq!(
        buffer_desc(texture_vertex_stride(4), 3, false).byte_width,
        48
    );
    assert_eq!(
        buffer_desc(usize::MAX, 2, false).byte_width,
        u32::MAX,
        "byte width saturates where D3D11 rejects oversized buffers"
    );
}

#[test]
fn blend_state_defaults_and_transitions_match_c() {
    let defaults = BlendState {
        blend_enabled: true,
        src_factor_c: GS_BLEND_SRCALPHA,
        dest_factor_c: GS_BLEND_INVSRCALPHA,
        src_factor_a: GS_BLEND_ONE,
        dest_factor_a: GS_BLEND_INVSRCALPHA,
        op: GS_BLEND_OP_ADD,
        red_enabled: true,
        green_enabled: true,
        blue_enabled: true,
        alpha_enabled: true,
    };
    assert_eq!(BlendState::default(), defaults);

    let mut state = BlendState::default();
    assert!(
        !state.set_function_separate(
            GS_BLEND_SRCALPHA,
            GS_BLEND_INVSRCALPHA,
            GS_BLEND_ONE,
            GS_BLEND_INVSRCALPHA,
        ),
        "the default separate quad is a no-change call"
    );
    assert_eq!(
        state, defaults,
        "a no-change call leaves the state untouched"
    );

    assert!(
        state.set_function(GS_BLEND_ONE, GS_BLEND_ONE),
        "a changed pair stores both color and alpha factors"
    );
    assert_eq!(
        (
            state.src_factor_c,
            state.dest_factor_c,
            state.src_factor_a,
            state.dest_factor_a,
        ),
        (GS_BLEND_ONE, GS_BLEND_ONE, GS_BLEND_ONE, GS_BLEND_ONE)
    );

    assert!(
        !state.set_function(GS_BLEND_ONE, GS_BLEND_ONE),
        "a matching factor pair is a no-change call"
    );

    assert!(!state.set_op(GS_BLEND_OP_ADD), "ADD is the default op");
    assert!(state.set_op(GS_BLEND_OP_MAX));
    assert_eq!(state.op, GS_BLEND_OP_MAX);
    assert!(
        !state.set_op(GS_BLEND_OP_MAX),
        "the same op is a no-change call"
    );
}

const SDR8: sc::MonitorColorInfo = sc::MonitorColorInfo {
    hdr: false,
    bits_per_color: 8,
    sdr_white_nits: 80,
};
const SDR10: sc::MonitorColorInfo = sc::MonitorColorInfo {
    hdr: false,
    bits_per_color: 10,
    sdr_white_nits: 300,
};
const HDR8: sc::MonitorColorInfo = sc::MonitorColorInfo {
    hdr: true,
    bits_per_color: 8,
    sdr_white_nits: 80,
};
const HDR10: sc::MonitorColorInfo = sc::MonitorColorInfo {
    hdr: true,
    bits_per_color: 10,
    sdr_white_nits: 400,
};

#[test]
fn swap_format_from_space_matches_c() {
    for format in [
        sc::GS_UNKNOWN,
        sc::GS_RGBA,
        sc::GS_RGBA16F,
        sc::GS_BGRA_UNORM,
        sc::GS_BGRA,
    ] {
        assert_eq!(
            sc::get_swap_format_from_space(sc::GS_CS_SRGB, format),
            format
        );
        assert_eq!(
            sc::get_swap_format_from_space(sc::GS_CS_709_EXTENDED, format),
            format
        );
        assert_eq!(
            sc::get_swap_format_from_space(sc::GS_CS_SRGB_16F, format),
            sc::GS_RGBA16F
        );
        assert_eq!(
            sc::get_swap_format_from_space(sc::GS_CS_709_SCRGB, format),
            sc::GS_RGBA16F
        );
    }
}

#[test]
fn next_space_decision_table_matches_c() {
    for monitor in [
        None,
        Some(SDR8),
        Some(SDR10),
        Some(HDR8),
        Some(HDR10),
        Some(sc::MonitorColorInfo {
            sdr_white_nits: 1000,
            ..HDR10
        }),
    ] {
        assert_eq!(
            sc::get_next_space(sc::DXGI_SWAP_EFFECT_DISCARD, monitor),
            sc::GS_CS_SRGB,
            "DISCARD never looks at the monitor"
        );
        assert_eq!(
            sc::get_next_space(-1, monitor),
            sc::GS_CS_SRGB,
            "only FLIP_DISCARD arms the HDR path"
        );
    }

    let flip = sc::DXGI_SWAP_EFFECT_FLIP_DISCARD;
    assert_eq!(sc::get_next_space(flip, None), sc::GS_CS_SRGB);
    assert_eq!(sc::get_next_space(flip, Some(SDR8)), sc::GS_CS_SRGB);
    assert_eq!(sc::get_next_space(flip, Some(SDR10)), sc::GS_CS_SRGB_16F);
    assert_eq!(sc::get_next_space(flip, Some(HDR8)), sc::GS_CS_709_SCRGB);
    assert_eq!(sc::get_next_space(flip, Some(HDR10)), sc::GS_CS_709_SCRGB);
    assert_eq!(
        sc::get_next_space(
            flip,
            Some(sc::MonitorColorInfo {
                sdr_white_nits: 1000,
                ..HDR10
            })
        ),
        sc::GS_CS_709_SCRGB,
        "SDR white level does not select the color space"
    );
}

#[test]
fn monitor_color_info_and_color_space_choice_match_c() {
    assert!(sc::is_hdr_color_space(
        sc::DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020
    ));
    for color_space in [-1, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 14, 15, 16] {
        assert!(!sc::is_hdr_color_space(color_space));
    }

    let hdr = sc::monitor_color_from_desc(10, sc::DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020, 320);
    assert_eq!(
        hdr,
        sc::MonitorColorInfo {
            hdr: true,
            bits_per_color: 10,
            sdr_white_nits: 320,
        }
    );
    let sdr = sc::monitor_color_from_desc(8, sc::DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, 200);
    assert_eq!(
        sdr,
        sc::MonitorColorInfo {
            hdr: false,
            bits_per_color: 8,
            sdr_white_nits: 200,
        }
    );
    assert_eq!(sc::MONITOR_COLOR_INFO_FALLBACK, SDR8);
    const { assert!(!sc::MONITOR_COLOR_INFO_FALLBACK.hdr) };
    assert_eq!(sc::MONITOR_COLOR_INFO_FALLBACK.bits_per_color, 8);
    assert_eq!(sc::MONITOR_COLOR_INFO_FALLBACK.sdr_white_nits, 80);
    assert_eq!(sc::SDR_MAX_NITS_DEFAULT, 80);

    assert_eq!(
        sc::set_color_space_choice(sc::GS_RGBA16F),
        sc::DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709
    );
    assert_eq!(sc::set_color_space_choice(sc::GS_RGBA16F), 1);
    for format in [
        sc::GS_UNKNOWN,
        sc::GS_RGBA,
        sc::GS_BGRA,
        sc::GS_RGBA16,
        sc::GS_BGRA_UNORM,
        sc::GS_RGBA16F + 1,
        sc::GS_RGBA32F,
    ] {
        assert_eq!(
            sc::set_color_space_choice(format),
            sc::DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
            "format {format}"
        );
        assert_eq!(sc::set_color_space_choice(format), 0);
    }
}

#[test]
fn swap_desc_field_mapping_matches_c() {
    let hwnd = ptr(0x1234);
    let init = sc::InitData {
        window: sc::Window { hwnd },
        cx: 640,
        cy: 360,
        num_backbuffers: 3,
        format: sc::GS_BGRA_UNORM,
        zsformat: sc::GS_Z24_S8,
        adapter: 1,
    };

    let flip = sc::swapchain_config(init.num_backbuffers, true);
    assert_eq!(
        flip,
        sc::SwapChainConfig {
            num_backbuffers: 3,
            effect: sc::DXGI_SWAP_EFFECT_FLIP_DISCARD,
            flags: sc::DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
        }
    );
    assert_eq!(flip.flags, 0x40);
    assert_eq!(sc::swapchain_config(0, true).num_backbuffers, 2);
    assert_eq!(sc::swapchain_config(1, true).num_backbuffers, 2);
    assert_eq!(sc::swapchain_config(2, true).num_backbuffers, 2);
    assert_eq!(sc::swapchain_config(5, true).num_backbuffers, 5);

    let mut flip_init = init;
    flip_init.num_backbuffers = flip.num_backbuffers;
    let (desc, space) = sc::make_swap_desc(&flip_init, flip.effect, flip.flags, None);
    assert_eq!(space, sc::GS_CS_SRGB);
    assert_eq!(desc.buffer_desc.width, 640);
    assert_eq!(desc.buffer_desc.height, 360);
    assert_eq!(
        desc.buffer_desc.refresh_rate,
        sc::DxgiRational {
            numerator: 0,
            denominator: 0
        }
    );
    assert_eq!(desc.buffer_desc.format, sc::DXGI_FORMAT_B8G8R8A8_UNORM);
    assert_eq!(desc.buffer_desc.format, 87);
    assert_eq!(desc.buffer_desc.scanline_ordering, 0);
    assert_eq!(desc.buffer_desc.scaling, 0);
    assert_eq!(
        desc.sample_desc,
        sc::DxgiSampleDesc {
            count: 1,
            quality: 0
        }
    );
    assert_eq!(desc.buffer_usage, sc::DXGI_USAGE_RENDER_TARGET_OUTPUT);
    assert_eq!(desc.buffer_usage, 0x20);
    assert_eq!(desc.buffer_count, 3);
    assert_eq!(desc.output_window, hwnd);
    assert_eq!(desc.windowed, 1);
    assert_eq!(desc.swap_effect, sc::DXGI_SWAP_EFFECT_FLIP_DISCARD);
    assert_eq!(desc.flags, 0x40);

    let legacy = sc::swapchain_config(1, false);
    assert_eq!(
        legacy,
        sc::SwapChainConfig {
            num_backbuffers: 1,
            effect: sc::DXGI_SWAP_EFFECT_DISCARD,
            flags: 0,
        }
    );
    let mut legacy_init = init;
    legacy_init.num_backbuffers = legacy.num_backbuffers;
    let (legacy_desc, legacy_space) =
        sc::make_swap_desc(&legacy_init, legacy.effect, legacy.flags, Some(HDR10));
    assert_eq!(
        legacy_space,
        sc::GS_CS_SRGB,
        "the DISCARD path ignores the monitor's HDR color space"
    );
    assert_eq!(legacy_desc.buffer_count, 1);
    assert_eq!(legacy_desc.swap_effect, sc::DXGI_SWAP_EFFECT_DISCARD);
    assert_eq!(legacy_desc.flags, 0);
    assert_eq!(legacy_desc.buffer_desc.width, 640);
    assert_eq!(legacy_desc.buffer_desc.height, 360);
    assert_eq!(
        legacy_desc.buffer_desc.format,
        sc::DXGI_FORMAT_B8G8R8A8_UNORM
    );
    assert_eq!(legacy_desc.output_window, hwnd);
    assert_eq!(legacy_desc.windowed, 1);

    swap_desc_hdr_and_ten_bit_choices_match_c(init, hwnd, flip, legacy);
}

fn swap_desc_hdr_and_ten_bit_choices_match_c(
    init: sc::InitData,
    hwnd: *mut c_void,
    flip: sc::SwapChainConfig,
    legacy: sc::SwapChainConfig,
) {
    let hdr_init = sc::InitData {
        cx: 1920,
        cy: 1080,
        num_backbuffers: 2,
        ..init
    };
    let (hdr_desc, hdr_space) = sc::make_swap_desc(&hdr_init, flip.effect, flip.flags, Some(HDR10));
    assert_eq!(hdr_space, sc::GS_CS_709_SCRGB);
    assert_eq!(
        hdr_desc.buffer_desc.format,
        sc::DXGI_FORMAT_R16G16B16A16_FLOAT
    );
    assert_eq!(hdr_desc.buffer_desc.width, 1920);
    assert_eq!(hdr_desc.buffer_desc.height, 1080);
    assert_eq!(hdr_desc.buffer_count, 2);
    assert_eq!(hdr_desc.output_window, hwnd);

    let ten_bit_init = sc::InitData {
        format: sc::GS_RGBA_UNORM,
        ..init
    };
    let (ten_bit_desc, ten_bit_space) =
        sc::make_swap_desc(&ten_bit_init, flip.effect, flip.flags, Some(SDR10));
    assert_eq!(ten_bit_space, sc::GS_CS_SRGB_16F);
    assert_eq!(
        ten_bit_desc.buffer_desc.format,
        sc::DXGI_FORMAT_R16G16B16A16_FLOAT
    );

    let bgrx_init = sc::InitData {
        format: sc::GS_BGRX,
        ..init
    };
    let (bgrx_desc, bgrx_space) = sc::make_swap_desc(&bgrx_init, legacy.effect, legacy.flags, None);
    assert_eq!(bgrx_space, sc::GS_CS_SRGB);
    assert_eq!(bgrx_desc.buffer_desc.format, sc::DXGI_FORMAT_B8G8R8X8_UNORM);
    assert_eq!(bgrx_desc.buffer_desc.format, 88);
}

#[test]
fn texture_format_converters_cover_every_gs_value() {
    let resource: [(sc::gs_color_format, i32); 23] = [
        (sc::GS_UNKNOWN, 0),
        (sc::GS_A8, 65),
        (sc::GS_R8, 61),
        (sc::GS_RGBA, 27),
        (sc::GS_BGRX, 92),
        (sc::GS_BGRA, 90),
        (sc::GS_R10G10B10A2, 24),
        (sc::GS_RGBA16, 11),
        (sc::GS_R16, 56),
        (sc::GS_RGBA16F, 10),
        (sc::GS_RGBA32F, 2),
        (sc::GS_RG16F, 34),
        (sc::GS_RG32F, 16),
        (sc::GS_R16F, 54),
        (sc::GS_R32F, 41),
        (sc::GS_DXT1, 71),
        (sc::GS_DXT3, 74),
        (sc::GS_DXT5, 77),
        (sc::GS_R8G8, 49),
        (sc::GS_RGBA_UNORM, 28),
        (sc::GS_BGRX_UNORM, 88),
        (sc::GS_BGRA_UNORM, 87),
        (sc::GS_RG16, 35),
    ];
    for (index, (format, dxgi)) in resource.iter().copied().enumerate() {
        assert_eq!(
            sc::convert_gs_texture_format_resource(format),
            dxgi,
            "resource format {index}"
        );
        let expected_view = match format {
            sc::GS_RGBA => 28,
            sc::GS_BGRX => 88,
            sc::GS_BGRA => 87,
            _ => dxgi,
        };
        assert_eq!(
            sc::convert_gs_texture_format_view(format),
            expected_view,
            "view format {index}"
        );
        let expected_linear = match format {
            sc::GS_RGBA => 29,
            sc::GS_BGRX => 93,
            sc::GS_BGRA => 91,
            _ => dxgi,
        };
        assert_eq!(
            sc::convert_gs_texture_format_view_linear(format),
            expected_linear,
            "linear view format {index}"
        );
    }
    for unknown in [23, 24, 99, -1] {
        assert_eq!(sc::convert_gs_texture_format_resource(unknown), 0);
        assert_eq!(sc::convert_gs_texture_format_view(unknown), 0);
        assert_eq!(sc::convert_gs_texture_format_view_linear(unknown), 0);
    }
    assert_eq!(
        sc::convert_gs_texture_format_view_linear(sc::GS_RGBA16F),
        sc::DXGI_FORMAT_R16G16B16A16_FLOAT
    );

    let zstencil: [(sc::gs_zstencil_format, i32); 5] = [
        (sc::GS_ZS_NONE, 0),
        (sc::GS_Z16, 55),
        (sc::GS_Z24_S8, 45),
        (sc::GS_Z32F, 40),
        (sc::GS_Z32F_S8X24, 20),
    ];
    for (format, dxgi) in zstencil {
        assert_eq!(sc::convert_gs_zstencil_format(format), dxgi);
    }
    for unknown in [5, 6, 99, -1] {
        assert_eq!(sc::convert_gs_zstencil_format(unknown), 0);
    }
}

#[test]
fn render_target_and_zstencil_descriptors_match_c() {
    let rtv = sc::render_target_view_desc(sc::DXGI_FORMAT_B8G8R8A8_UNORM);
    assert_eq!(rtv.format, 87);
    assert_eq!(rtv.view_dimension, sc::D3D11_RTV_DIMENSION_TEXTURE2D);
    assert_eq!(rtv.view_dimension, 4);
    assert_eq!(rtv.mip_slice, 0);
    assert_eq!(rtv.pad, [0; 2]);

    let texture = sc::zstencil_texture_desc(1280, 720, sc::GS_Z24_S8);
    assert_eq!(texture.width, 1280);
    assert_eq!(texture.height, 720);
    assert_eq!(texture.mip_levels, 1);
    assert_eq!(texture.array_size, 1);
    assert_eq!(texture.format, 45);
    assert_eq!(
        texture.sample_desc,
        sc::DxgiSampleDesc {
            count: 1,
            quality: 0
        }
    );
    assert_eq!(texture.usage, sc::D3D11_USAGE_DEFAULT);
    assert_eq!(texture.usage, 0);
    assert_eq!(texture.bind_flags, sc::D3D11_BIND_DEPTH_STENCIL);
    assert_eq!(texture.bind_flags, 0x40);
    assert_eq!(texture.cpu_access_flags, 0);
    assert_eq!(texture.misc_flags, 0);

    for (format, dxgi) in [
        (sc::GS_ZS_NONE, 0),
        (sc::GS_Z16, 55),
        (sc::GS_Z24_S8, 45),
        (sc::GS_Z32F, 40),
        (sc::GS_Z32F_S8X24, 20),
    ] {
        assert_eq!(sc::zstencil_texture_desc(2, 3, format).format, dxgi);
        let view = sc::zstencil_view_desc(format);
        assert_eq!(view.format, dxgi);
        assert_eq!(view.view_dimension, sc::D3D11_DSV_DIMENSION_TEXTURE2D);
        assert_eq!(view.view_dimension, 3);
        assert_eq!(view.flags, 0);
        assert_eq!(view.mip_slice, 0);
        assert_eq!(view.pad, [0; 2]);
        assert_eq!(
            sc::should_init_zstencil(format, 10, 12),
            format != sc::GS_ZS_NONE
        );
    }
    for (format, dxgi) in [(sc::GS_ZS_NONE, 0), (sc::GS_Z16, 55), (sc::GS_Z24_S8, 45)] {
        assert_eq!(sc::convert_gs_zstencil_format(format), dxgi);
    }
    for (cx, cy) in [(0, 0), (0, 10), (10, 0)] {
        assert!(!sc::should_init_zstencil(sc::GS_Z24_S8, cx, cy));
        assert!(!sc::should_init_zstencil(sc::GS_Z16, cx, cy));
    }
    assert!(sc::should_init_zstencil(sc::GS_Z16, 1, 1));
    assert!(sc::should_init_zstencil(sc::GS_Z24_S8, 10, 12));
    assert!(sc::should_init_zstencil(sc::GS_Z32F, 10, 12));
    assert!(sc::should_init_zstencil(sc::GS_Z32F_S8X24, 10, 12));
}

#[test]
fn clear_flags_fill_and_srgb_transitions_match_c() {
    assert_eq!(sc::depth_stencil_clear_flags(0), 0);
    assert_eq!(sc::depth_stencil_clear_flags(sc::GS_CLEAR_COLOR), 0);
    assert_eq!(
        sc::depth_stencil_clear_flags(sc::GS_CLEAR_DEPTH),
        sc::D3D11_CLEAR_DEPTH
    );
    assert_eq!(sc::depth_stencil_clear_flags(sc::GS_CLEAR_DEPTH), 1);
    assert_eq!(
        sc::depth_stencil_clear_flags(sc::GS_CLEAR_STENCIL),
        sc::D3D11_CLEAR_STENCIL
    );
    assert_eq!(sc::depth_stencil_clear_flags(sc::GS_CLEAR_STENCIL), 2);
    assert_eq!(
        sc::depth_stencil_clear_flags(sc::GS_CLEAR_DEPTH | sc::GS_CLEAR_STENCIL),
        3
    );
    assert_eq!(
        sc::depth_stencil_clear_flags(
            sc::GS_CLEAR_COLOR | sc::GS_CLEAR_DEPTH | sc::GS_CLEAR_STENCIL
        ),
        3
    );
    assert_eq!(sc::depth_stencil_clear_flags(u32::MAX), 3);

    assert_eq!(sc::fill_resize_dimensions(10, 20, None), (10, 20));
    assert_eq!(sc::fill_resize_dimensions(10, 20, Some((30, 40))), (10, 20));
    assert_eq!(sc::fill_resize_dimensions(0, 20, Some((30, 40))), (30, 20));
    assert_eq!(sc::fill_resize_dimensions(10, 0, Some((30, 40))), (10, 40));
    assert_eq!(sc::fill_resize_dimensions(0, 0, Some((30, 40))), (30, 40));
    assert_eq!(sc::fill_resize_dimensions(0, 0, None), (0, 0));
    assert_eq!(sc::fill_resize_dimensions(0, 7, None), (0, 7));
    assert_eq!(sc::fill_resize_dimensions(7, 0, None), (7, 0));

    let target = sc::SwapTarget {
        is_render_target: true,
        format: sc::GS_BGRA,
        width: 10,
        height: 20,
        dxgi_format_resource: 90,
        dxgi_format_view: 87,
        dxgi_format_view_linear: 91,
        texture: ptr(0x11),
        rtv: ptr(0x22),
        rtv_linear: ptr(0x33),
    };
    assert_eq!(sc::select_render_target_view(&target, false), ptr(0x22));
    assert_eq!(sc::select_render_target_view(&target, true), ptr(0x33));

    let mut core = sc::DeviceCore::default();
    assert!(!core.cur_framebuffer_srgb);
    assert!(!core.cur_framebuffer_invalidate);
    assert_eq!(core.cur_color_space, sc::GS_CS_SRGB);
    core.enable_framebuffer_srgb(true);
    assert!(core.cur_framebuffer_srgb);
    assert!(core.cur_framebuffer_invalidate);
    core.cur_framebuffer_invalidate = false;
    core.enable_framebuffer_srgb(true);
    assert!(core.cur_framebuffer_srgb);
    assert!(
        !core.cur_framebuffer_invalidate,
        "an unchanged enable does not invalidate"
    );
    core.enable_framebuffer_srgb(false);
    assert!(!core.cur_framebuffer_srgb);
    assert!(core.cur_framebuffer_invalidate);
}

#[test]
fn render_target_and_swapchain_state_machine_matches_c() {
    let t1 = ptr(0x1000);
    let z1 = ptr(0x2000);
    let other_tex = ptr(0x3000);
    let other_zs = ptr(0x4000);
    let sc1 = sc::SwapChainToken {
        handle: ptr(0x5000),
        target: t1,
        zs: z1,
        space: sc::GS_CS_709_EXTENDED,
    };
    let sc2 = sc::SwapChainToken {
        handle: ptr(0x6000),
        target: ptr(0x7000),
        zs: ptr(0x8000),
        space: sc::GS_CS_709_SCRGB,
    };

    // Fresh device: no swap chain, binding NULL/NULL only updates the space.
    let mut core = sc::DeviceCore::default();
    assert_eq!(core.visible_render_target(), std::ptr::null_mut());
    assert_eq!(core.visible_zstencil_target(), std::ptr::null_mut());
    assert!(core.set_render_target(
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        sc::GS_CS_709_EXTENDED
    ));
    assert_eq!(core.cur_color_space, sc::GS_CS_709_EXTENDED);
    assert!(!core.cur_framebuffer_invalidate);
    assert!(core.cur_render_target.is_null());
    assert!(core.cur_zstencil_buffer.is_null());

    // A non-embedded texture token is rejected without any state change.
    let before = (
        core.cur_render_target,
        core.cur_zstencil_buffer,
        core.cur_render_side,
        core.cur_color_space,
        core.cur_framebuffer_invalidate,
    );
    assert!(!core.set_render_target(other_tex, other_zs, sc::GS_CS_709_SCRGB));
    assert_eq!(
        (
            core.cur_render_target,
            core.cur_zstencil_buffer,
            core.cur_render_side,
            core.cur_color_space,
            core.cur_framebuffer_invalidate,
        ),
        before
    );

    // Activating a swap chain from (NULL, NULL) substitutes and binds the
    // embedded target/zs, records the chain identity and invalidates.
    assert!(core.load_swapchain(Some(sc1)));
    assert_eq!(core.cur_swap_chain, sc1.handle);
    assert_eq!(core.swap_target, t1);
    assert_eq!(core.swap_zs, z1);
    assert_eq!(core.cur_render_target, t1);
    assert_eq!(core.cur_zstencil_buffer, z1);
    assert_eq!(core.cur_color_space, sc::GS_CS_709_EXTENDED);
    assert_eq!(core.cur_render_side, 0);
    assert!(core.cur_framebuffer_invalidate);
    assert_eq!(
        core.visible_render_target(),
        std::ptr::null_mut(),
        "the embedded render target is hidden"
    );
    assert_eq!(
        core.visible_zstencil_target(),
        std::ptr::null_mut(),
        "the embedded depth-stencil is hidden"
    );

    render_target_state_rebind_matches_c(&mut core, other_tex, other_zs);
    render_target_state_load_second_chain_matches_c(&mut core, sc2, other_zs);
    render_target_state_unload_and_visibility_matches_c(&mut core, sc1, t1, z1, other_zs);
}

fn render_target_state_rebind_matches_c(
    core: &mut sc::DeviceCore,
    other_tex: *mut c_void,
    other_zs: *mut c_void,
) {
    // Re-binding the same pair changes only the color space.
    core.cur_framebuffer_invalidate = false;
    assert!(core.set_render_target(std::ptr::null_mut(), std::ptr::null_mut(), sc::GS_CS_SRGB));
    assert_eq!(core.cur_color_space, sc::GS_CS_SRGB);
    assert!(!core.cur_framebuffer_invalidate);
    assert!(core.set_render_target(
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        sc::GS_CS_709_SCRGB
    ));
    assert_eq!(core.cur_color_space, sc::GS_CS_709_SCRGB);
    assert!(!core.cur_framebuffer_invalidate);

    // NULL tex with an explicit zstencil keeps zstencil and binds the
    // embedded target.
    assert!(core.set_render_target(std::ptr::null_mut(), other_zs, sc::GS_CS_709_EXTENDED));
    assert_eq!(core.cur_render_target, core.swap_target);
    assert_eq!(core.cur_zstencil_buffer, other_zs);
    assert_eq!(core.cur_color_space, sc::GS_CS_709_EXTENDED);
    assert!(core.cur_framebuffer_invalidate);
    assert_eq!(core.visible_render_target(), std::ptr::null_mut());
    assert_eq!(core.visible_zstencil_target(), other_zs);

    // An explicit non-embedded texture fails even with a different space.
    core.cur_framebuffer_invalidate = false;
    assert!(!core.set_render_target(other_tex, other_zs, sc::GS_CS_SRGB));
    assert_eq!(core.cur_render_target, core.swap_target);
    assert_eq!(core.cur_zstencil_buffer, other_zs);
    assert_eq!(core.cur_color_space, sc::GS_CS_709_EXTENDED);
    assert!(!core.cur_framebuffer_invalidate);

    // A non-zero cube side forces a full bind and resets the side.
    core.cur_render_side = 2;
    assert!(core.set_render_target(std::ptr::null_mut(), other_zs, sc::GS_CS_SRGB));
    assert_eq!(core.cur_render_side, 0);
    assert!(core.cur_framebuffer_invalidate);
    assert_eq!(core.cur_color_space, sc::GS_CS_SRGB);
}

fn render_target_state_load_second_chain_matches_c(
    core: &mut sc::DeviceCore,
    sc2: sc::SwapChainToken,
    other_zs: *mut c_void,
) {
    // Loading a different swap chain translates the old embedded target to
    // NULL before binding, while a standalone zstencil stays bound. The new
    // chain's embedded target then substitutes for the NULL texture.
    core.cur_framebuffer_invalidate = false;
    assert!(core.load_swapchain(Some(sc2)));
    assert_eq!(core.cur_swap_chain, sc2.handle);
    assert_eq!(core.swap_target, sc2.target);
    assert_eq!(core.swap_zs, sc2.zs);
    assert_eq!(core.cur_render_target, sc2.target);
    assert_eq!(core.cur_zstencil_buffer, other_zs);
    assert_eq!(core.cur_color_space, sc2.space);
    assert!(core.cur_framebuffer_invalidate);

    assert_eq!(core.visible_render_target(), std::ptr::null_mut());
    assert_eq!(core.visible_zstencil_target(), other_zs);
}

fn render_target_state_unload_and_visibility_matches_c(
    core: &mut sc::DeviceCore,
    sc1: sc::SwapChainToken,
    t1: *mut c_void,
    z1: *mut c_void,
    other_zs: *mut c_void,
) {
    // Bind a standalone zstencil, then unload the chain: the embedded
    // target is dropped, the standalone zs is kept, space resets to SRGB.
    assert!(core.set_render_target(std::ptr::null_mut(), other_zs, sc::GS_CS_709_EXTENDED));
    core.cur_framebuffer_invalidate = false;
    assert!(core.load_swapchain(None));
    assert!(core.cur_swap_chain.is_null());
    assert!(core.swap_target.is_null());
    assert!(core.swap_zs.is_null());
    assert!(core.cur_render_target.is_null());
    assert_eq!(core.cur_zstencil_buffer, other_zs);
    assert_eq!(core.cur_color_space, sc::GS_CS_SRGB);
    assert!(core.cur_framebuffer_invalidate);
    assert_eq!(core.visible_render_target(), std::ptr::null_mut());
    assert_eq!(core.visible_zstencil_target(), other_zs);

    // Unloading with no active chain at (NULL, zs) only sets the space.
    core.cur_framebuffer_invalidate = false;
    assert!(core.load_swapchain(None));
    assert_eq!(core.cur_color_space, sc::GS_CS_SRGB);
    assert!(!core.cur_framebuffer_invalidate);
    assert_eq!(core.cur_zstencil_buffer, other_zs);

    // Visible target hiding is guarded by an active swap chain.
    core.cur_render_target = t1;
    core.swap_target = t1;
    assert_eq!(
        core.visible_render_target(),
        t1,
        "without an active chain the stored pointer is returned as-is"
    );
    core.cur_swap_chain = sc1.handle;
    assert_eq!(core.visible_render_target(), std::ptr::null_mut());
    core.cur_zstencil_buffer = z1;
    core.swap_zs = z1;
    assert_eq!(core.visible_zstencil_target(), std::ptr::null_mut());
    core.swap_zs = other_zs;
    assert_eq!(core.visible_zstencil_target(), z1);
    core.cur_swap_chain = std::ptr::null_mut();
    core.swap_zs = z1;
    assert_eq!(core.visible_zstencil_target(), z1);
}

#[test]
fn pipeline_state_tracker_matches_c() {
    let mut pipeline = sc::PipelineState::default();
    assert_eq!(pipeline.bound_texture_mask, 0);
    assert!(pipeline.bound_render_target_resource.is_null());
    for i in 0..sc::GS_MAX_TEXTURES {
        assert!(pipeline.bound_textures[i].is_null());
        assert!(pipeline.bound_texture_views[i].is_null());
        assert!(pipeline.bound_texture_resources[i].is_null());
    }
    assert_eq!(pipeline.unbind_texture(ptr(1), std::ptr::null()), 0);
    assert_eq!(
        pipeline.unbind_texture(std::ptr::null(), std::ptr::null()),
        0
    );

    let t0 = ptr(0x1001);
    let r0 = ptr(0x3001);
    let t3 = ptr(0x1004);
    let t6 = ptr(0x1001);
    let v0 = ptr(0x2001);
    let v3 = ptr(0x2004);
    let v6 = ptr(0x2007);
    pipeline.bound_textures[0] = t0;
    pipeline.bound_texture_views[0] = v0;
    pipeline.bound_texture_resources[0] = r0;
    pipeline.bound_textures[3] = t3;
    pipeline.bound_texture_views[3] = v3;
    pipeline.bound_texture_resources[3] = ptr(0x3004);
    pipeline.bound_textures[6] = t6;
    pipeline.bound_texture_views[6] = v6;
    pipeline.bound_texture_resources[6] = r0;
    pipeline.bound_texture_mask = (1 << 0) | (1 << 3) | (1 << 6);

    assert_eq!(
        pipeline.unbind_texture(std::ptr::null(), r0),
        (1 << 0) | (1 << 6),
        "resource match clears every slot sharing the resource"
    );
    assert_eq!(pipeline.bound_texture_mask, 1 << 3);
    for slot in [0, 6] {
        assert!(pipeline.bound_textures[slot].is_null());
        assert!(pipeline.bound_texture_views[slot].is_null());
        assert!(pipeline.bound_texture_resources[slot].is_null());
    }
    assert_eq!(pipeline.bound_textures[3], t3);
    assert_eq!(pipeline.bound_texture_views[3], v3);
    assert_eq!(pipeline.bound_texture_resources[3], ptr(0x3004));

    assert_eq!(pipeline.unbind_texture(t3, std::ptr::null()), 1 << 3);
    assert_eq!(pipeline.bound_texture_mask, 0);
    assert!(pipeline.bound_textures[3].is_null());
    assert!(pipeline.bound_texture_views[3].is_null());
    assert!(pipeline.bound_texture_resources[3].is_null());

    pipeline_unbind_and_clear_matches_c(&mut pipeline);
    pipeline_render_target_resource_tracking_matches_c(&mut pipeline);
}

fn pipeline_unbind_and_clear_matches_c(pipeline: &mut sc::PipelineState) {
    // Both NULL returns zero even when slots are bound.
    pipeline.bound_textures[1] = ptr(0x11);
    pipeline.bound_texture_views[1] = ptr(0x12);
    pipeline.bound_texture_resources[1] = ptr(0x13);
    pipeline.bound_texture_mask = 1 << 1;
    assert_eq!(
        pipeline.unbind_texture(std::ptr::null(), std::ptr::null()),
        0
    );
    assert_eq!(pipeline.bound_texture_mask, 1 << 1);
    assert_eq!(pipeline.unbind_texture(ptr(0x9999), ptr(0x8888)), 0);
    assert_eq!(pipeline.bound_texture_mask, 1 << 1);

    // ClearAllBoundTextures spans first..=last, including intermediate
    // slots, clears the mask and leaves outside slots untouched.
    pipeline.bound_textures[0] = ptr(0xA0);
    pipeline.bound_texture_views[0] = ptr(0xA1);
    pipeline.bound_texture_resources[0] = ptr(0xA2);
    pipeline.bound_texture_mask = (1 << 1) | (1 << 4) | (1 << 6);
    pipeline.bound_textures[4] = ptr(0x40);
    pipeline.bound_texture_views[4] = ptr(0x41);
    pipeline.bound_texture_resources[4] = ptr(0x42);
    pipeline.bound_textures[6] = ptr(0x60);
    pipeline.bound_texture_views[6] = ptr(0x61);
    pipeline.bound_texture_resources[6] = ptr(0x62);
    pipeline.bound_textures[7] = ptr(0x70);
    pipeline.bound_texture_views[7] = ptr(0x71);
    pipeline.bound_texture_resources[7] = ptr(0x72);
    let mut range = sc::SlotRange::default();
    assert!(pipeline.clear_all_bound_textures(&mut range));
    assert_eq!(range, sc::SlotRange { start: 1, count: 6 });
    assert_eq!(pipeline.bound_texture_mask, 0);
    for slot in 1..=6 {
        assert!(pipeline.bound_textures[slot].is_null());
        assert!(pipeline.bound_texture_views[slot].is_null());
        assert!(pipeline.bound_texture_resources[slot].is_null());
    }
    assert_eq!(pipeline.bound_textures[0], ptr(0xA0));
    assert_eq!(pipeline.bound_texture_views[0], ptr(0xA1));
    assert_eq!(pipeline.bound_texture_resources[0], ptr(0xA2));
    assert_eq!(pipeline.bound_textures[7], ptr(0x70));
    assert_eq!(pipeline.bound_texture_views[7], ptr(0x71));
    assert_eq!(pipeline.bound_texture_resources[7], ptr(0x72));
    assert!(!pipeline.clear_all_bound_textures(&mut range));
    assert_eq!(
        range,
        sc::SlotRange { start: 1, count: 6 },
        "an empty clear leaves the range untouched"
    );
}

fn pipeline_render_target_resource_tracking_matches_c(pipeline: &mut sc::PipelineState) {
    // Render-target resource tracking.
    let rt = ptr(0x5000);
    assert!(!pipeline.is_resource_bound_as_render_target(rt));
    assert!(!pipeline.is_resource_bound_as_render_target(std::ptr::null()));
    pipeline.bound_render_target_resource = rt;
    assert!(pipeline.is_resource_bound_as_render_target(rt));
    assert!(!pipeline.is_resource_bound_as_render_target(ptr(0x5001)));
    assert!(!pipeline.is_resource_bound_as_render_target(std::ptr::null()));
    pipeline.clear_bound_render_target();
    assert!(pipeline.bound_render_target_resource.is_null());
    assert!(!pipeline.is_resource_bound_as_render_target(rt));
}

fn recorded_unbind(mask: u32) -> Vec<String> {
    let events = std::cell::RefCell::new(Vec::new());
    sc::unbind_shader_resource_slots(
        mask,
        |slot| events.borrow_mut().push(format!("clear {slot}")),
        |start, count| {
            events.borrow_mut().push(format!("unbind {start} {count}"));
        },
    );
    events.into_inner()
}

#[test]
fn unbind_shader_resource_slots_splits_runs_like_c() {
    assert_eq!(
        recorded_unbind(0b0101_0011),
        [
            "clear 0",
            "clear 1",
            "unbind 0 2",
            "clear 4",
            "unbind 4 1",
            "clear 6",
            "unbind 6 1",
        ]
    );
    assert!(recorded_unbind(0).is_empty());

    let full = recorded_unbind(0xFF);
    assert_eq!(full.len(), 9);
    assert_eq!(full[0], "clear 0");
    assert_eq!(full[7], "clear 7");
    assert_eq!(full[8], "unbind 0 8");
    assert_eq!(
        recorded_unbind(u32::MAX),
        [
            "clear 0",
            "clear 1",
            "clear 2",
            "clear 3",
            "clear 4",
            "clear 5",
            "clear 6",
            "clear 7",
            "unbind 0 8",
        ]
    );
    assert_eq!(
        recorded_unbind(0b1100_0110),
        [
            "clear 1",
            "clear 2",
            "unbind 1 2",
            "clear 6",
            "clear 7",
            "unbind 6 2",
        ]
    );
    assert_eq!(recorded_unbind(1 << 7), ["clear 7", "unbind 7 1"]);

    let mut pipeline = sc::PipelineState::default();
    let mut range = sc::SlotRange::default();
    assert!(!sc::clear_textures(&mut pipeline, &mut range));
    pipeline.bound_textures[2] = ptr(0x20);
    pipeline.bound_texture_views[2] = ptr(0x21);
    pipeline.bound_texture_resources[2] = ptr(0x22);
    pipeline.bound_textures[5] = ptr(0x50);
    pipeline.bound_texture_views[5] = ptr(0x51);
    pipeline.bound_texture_resources[5] = ptr(0x52);
    pipeline.bound_texture_mask = (1 << 2) | (1 << 5);
    assert!(sc::clear_textures(&mut pipeline, &mut range));
    assert_eq!(range, sc::SlotRange { start: 2, count: 4 });
    assert_eq!(pipeline.bound_texture_mask, 0);
}

#[test]
fn unbind_texture_from_device_matches_c() {
    let target = ptr(0x1000);
    let zs = ptr(0x2000);
    let resource = ptr(0x9000);
    let swap = sc::SwapChainToken {
        handle: ptr(0x5000),
        target,
        zs,
        space: sc::GS_CS_709_EXTENDED,
    };
    let mut core = sc::DeviceCore::default();
    assert!(core.load_swapchain(Some(swap)));
    core.pipeline_state.bound_textures[0] = target;
    core.pipeline_state.bound_texture_views[0] = ptr(0x9100);
    core.pipeline_state.bound_texture_resources[0] = resource;
    core.pipeline_state.bound_texture_mask = 1;
    core.pipeline_state.bound_render_target_resource = resource;
    core.cur_framebuffer_invalidate = false;
    let (mask, bound_rt) = core.unbind_texture_from_device(target, resource);
    assert_eq!(mask, 1);
    assert!(bound_rt);
    assert_eq!(core.pipeline_state.bound_texture_mask, 0);
    assert!(core.pipeline_state.bound_textures[0].is_null());
    assert!(core.pipeline_state.bound_texture_views[0].is_null());
    assert!(core.pipeline_state.bound_texture_resources[0].is_null());
    assert!(core.pipeline_state.bound_render_target_resource.is_null());
    assert!(core.cur_render_target.is_null());
    assert_eq!(core.cur_zstencil_buffer, zs);
    assert!(core.cur_framebuffer_invalidate);

    // Only the render-target resource matches: the target stays bound but
    // the framebuffer is invalidated.
    core.cur_render_target = target;
    core.pipeline_state.bound_render_target_resource = resource;
    core.cur_framebuffer_invalidate = false;
    let (mask, bound_rt) = core.unbind_texture_from_device(ptr(0x7777), resource);
    assert_eq!(mask, 0);
    assert!(bound_rt);
    assert_eq!(core.cur_render_target, target);
    assert!(core.pipeline_state.bound_render_target_resource.is_null());
    assert!(core.cur_framebuffer_invalidate);

    // A NULL texture is an early return that leaves the bound-RT tracker alone.
    core.pipeline_state.bound_render_target_resource = resource;
    core.cur_framebuffer_invalidate = false;
    let (mask, bound_rt) = core.unbind_texture_from_device(std::ptr::null_mut(), resource);
    assert_eq!(mask, 0);
    assert!(!bound_rt);
    assert_eq!(core.cur_render_target, target);
    assert_eq!(core.pipeline_state.bound_render_target_resource, resource);
    assert!(!core.cur_framebuffer_invalidate);
}

#[test]
fn win32_helpers_match_c() {
    assert_eq!(sc::hr_from_win32(0), 0);
    for negative in [-1, -5, i32::MIN, 0x8007_0005u32 as i32] {
        assert_eq!(sc::hr_from_win32(negative), negative);
    }
    assert_eq!(sc::hr_from_win32(5), 0x8007_0005u32 as i32);
    assert_eq!(sc::hr_from_win32(87), 0x8007_0057u32 as i32);
    assert_eq!(sc::hr_from_win32(0xffff), 0x8007_ffffu32 as i32);
    assert_eq!(sc::hr_from_win32(0x0001_0005), 0x8007_0005u32 as i32);
    assert_eq!(sc::hr_from_win32(i32::MAX), 0x8007_ffffu32 as i32);

    assert!(sc::is_internal_video_output(i32::MIN));
    assert!(sc::is_internal_video_output(11));
    assert!(sc::is_internal_video_output(13));
    for technology in -2..=17 {
        assert_eq!(
            sc::is_internal_video_output(technology),
            technology == 11 || technology == 13,
            "technology {technology}"
        );
    }
    assert!(!sc::is_internal_video_output(-1));
    assert!(!sc::is_internal_video_output(i32::MAX));

    assert_eq!(sc::sdr_white_level_to_nits(0), 0);
    assert_eq!(sc::sdr_white_level_to_nits(12), 0);
    assert_eq!(sc::sdr_white_level_to_nits(100), 8);
    assert_eq!(sc::sdr_white_level_to_nits(400), 32);
    assert_eq!(sc::sdr_white_level_to_nits(1000), 80);
    assert_eq!(sc::sdr_white_level_to_nits(1250), 100);
    assert_eq!(sc::sdr_white_level_to_nits(2500), 200);
    assert_eq!(sc::sdr_white_level_to_nits(10000), 800);
    assert_eq!(sc::sdr_white_level_to_nits(u32::MAX), 4_294_967);
}

#[test]
fn swapchain_init_and_resize_bookkeeping_matches_c() {
    let device = ptr(0xD001);
    let mut init = sc::InitData {
        window: sc::Window { hwnd: ptr(0x1234) },
        cx: 800,
        cy: 600,
        num_backbuffers: 2,
        format: sc::GS_BGRA_UNORM,
        zsformat: sc::GS_Z24_S8,
        adapter: 0,
    };
    let cfg = sc::swapchain_config(init.num_backbuffers, true);
    assert_eq!(cfg.num_backbuffers, 2);
    init.num_backbuffers = cfg.num_backbuffers;
    let (desc, space) = sc::make_swap_desc(&init, cfg.effect, cfg.flags, None);
    assert_eq!(space, sc::GS_CS_SRGB);

    let mut state = sc::SwapChainState::new(init, desc, space);
    assert_eq!(state.space, sc::GS_CS_SRGB);
    assert_eq!(state.init_data.cx, 800);
    assert_eq!(state.init_data.cy, 600);
    assert_eq!(state.init_data.num_backbuffers, 2);
    assert_eq!(state.init_data.format, sc::GS_BGRA_UNORM);
    assert_eq!(state.init_data.zsformat, sc::GS_Z24_S8);
    assert_eq!(state.swap_desc.buffer_count, 2);
    assert_eq!(state.swap_desc.buffer_desc.width, 800);
    assert_eq!(state.swap_desc.buffer_desc.height, 600);
    assert!(!state.target.is_render_target);
    assert_eq!(state.target.format, sc::GS_UNKNOWN);
    assert_eq!((state.target.width, state.target.height), (0, 0));
    assert_eq!(state.target.dxgi_format_resource, sc::DXGI_FORMAT_UNKNOWN);
    assert_eq!(state.target.dxgi_format_view, sc::DXGI_FORMAT_UNKNOWN);
    assert_eq!(
        state.target.dxgi_format_view_linear,
        sc::DXGI_FORMAT_UNKNOWN
    );
    assert!(state.target.texture.is_null());
    assert!(state.target.rtv.is_null());
    assert!(state.target.rtv_linear.is_null());
    assert!(state.zs.device.is_null());
    assert_eq!(state.zs.format, sc::GS_ZS_NONE);
    assert_eq!(state.zs.dxgi_format, sc::DXGI_FORMAT_UNKNOWN);
    assert_eq!((state.zs.width, state.zs.height), (0, 0));
    assert!(state.zs.texture.is_null());
    assert!(state.zs.view.is_null());

    // Init records the target/embedded-zs scalar state; COM handles stay
    // NULL until the caller initializes the objects. With GS_BGRA_UNORM as
    // the effective format the resource, view and linear view are all the
    // non-typeless BGRA8 UNORM format (87).
    state.init(device, sc::GS_BGRA_UNORM);
    assert!(state.target.is_render_target);
    assert_eq!(state.target.format, sc::GS_BGRA_UNORM);
    assert_eq!(state.target.dxgi_format_resource, 87);
    assert_eq!(state.target.dxgi_format_view, 87);
    assert_eq!(state.target.dxgi_format_view_linear, 87);

    // COM handles stay NULL until InitTarget/InitZStencilBuffer create them.
    assert_eq!((state.target.width, state.target.height), (0, 0));
    assert!(state.target.texture.is_null());
    assert!(state.target.rtv.is_null());
    assert!(state.target.rtv_linear.is_null());
    assert_eq!(state.zs.device, device);
    assert_eq!(state.zs.format, sc::GS_Z24_S8);
    assert_eq!(state.zs.dxgi_format, sc::DXGI_FORMAT_D24_UNORM_S8_UINT);
    assert_eq!(state.zs.dxgi_format, 45);
    assert_eq!((state.zs.width, state.zs.height), (0, 0));
    assert!(state.zs.texture.is_null());
    assert!(state.zs.view.is_null());

    state.set_target_size(1024, 768);
    assert_eq!((state.target.width, state.target.height), (1024, 768));
    assert!(state.begin_zstencil(1024, 768));
    assert_eq!((state.zs.width, state.zs.height), (1024, 768));
    assert!(
        !state.begin_zstencil(0, 768),
        "a zero width skips InitBuffer even with a format"
    );
    assert_eq!((state.zs.width, state.zs.height), (0, 768));
    assert!(!state.begin_zstencil(1024, 0));
    assert_eq!((state.zs.width, state.zs.height), (1024, 0));
    state.zs.format = sc::GS_ZS_NONE;
    assert!(!state.begin_zstencil(1024, 768));
    assert_eq!(
        (state.zs.width, state.zs.height),
        (1024, 768),
        "the dimensions are stored before the guard rejects GS_ZS_NONE"
    );

    swapchain_release_order_matches_c(&mut state, device);
    swapchain_begin_resize_matches_c(&mut state, device);
    swapchain_resize_tail_and_commit_formats_match_c(&mut state);
}

fn swapchain_release_order_matches_c(state: &mut sc::SwapChainState, device: *mut c_void) {
    // Release returns the handles in C's Resize release order and clears
    // them.
    let mut target = state.target;
    target.texture = ptr(0xA1);
    target.rtv = ptr(0xA2);
    target.rtv_linear = ptr(0xA3);
    assert_eq!(target.release(), [ptr(0xA1), ptr(0xA2), ptr(0xA3)]);
    assert!(target.texture.is_null());
    assert!(target.rtv.is_null());
    assert!(target.rtv_linear.is_null());
    assert_eq!(target.format, sc::GS_BGRA_UNORM);
    assert_eq!((target.width, target.height), (1024, 768));
    let mut zs = state.zs;
    zs.texture = ptr(0xB1);
    zs.view = ptr(0xB2);
    assert_eq!(zs.release(), [ptr(0xB1), ptr(0xB2)]);
    assert!(zs.texture.is_null());
    assert!(zs.view.is_null());
    assert_eq!(zs.device, device);
    assert_eq!((zs.width, zs.height), (1024, 768));
}

fn swapchain_begin_resize_matches_c(state: &mut sc::SwapChainState, device: *mut c_void) {
    // begin_resize releases the handles, stores the request, fills zeros
    // from the client rect, and leaves the live target/zs state unchanged.
    state.target.texture = ptr(0xC1);
    state.target.rtv = ptr(0xC2);
    state.target.rtv_linear = ptr(0xC3);
    state.zs.texture = ptr(0xD1);
    state.zs.view = ptr(0xD2);
    let released = state.begin_resize(1280, 720, None);
    assert_eq!(
        released.target,
        [ptr(0xC1), ptr(0xC2), ptr(0xC3)],
        "release order is texture, RTV, linear RTV"
    );
    assert_eq!(
        released.zs,
        [ptr(0xD1), ptr(0xD2)],
        "release order is texture, view"
    );
    assert_eq!((released.cx, released.cy), (1280, 720));
    assert!(state.target.texture.is_null());
    assert!(state.target.rtv.is_null());
    assert!(state.target.rtv_linear.is_null());
    assert!(state.zs.texture.is_null());
    assert!(state.zs.view.is_null());
    assert_eq!((state.init_data.cx, state.init_data.cy), (1280, 720));
    assert_eq!((state.target.width, state.target.height), (1024, 768));
    assert_eq!(state.target.format, sc::GS_BGRA_UNORM);
    assert_eq!(state.target.dxgi_format_resource, 87);
    assert_eq!(state.zs.device, device);
    assert_eq!(state.zs.format, sc::GS_ZS_NONE);
    assert_eq!(state.zs.dxgi_format, 45);
    assert_eq!((state.zs.width, state.zs.height), (1024, 768));
    assert_eq!(state.space, sc::GS_CS_SRGB);
    assert_eq!(state.init_data.num_backbuffers, 2);
}

fn swapchain_resize_tail_and_commit_formats_match_c(state: &mut sc::SwapChainState) {
    state.target.texture = ptr(0xE1);
    state.target.rtv = ptr(0xE2);
    state.target.rtv_linear = ptr(0xE3);
    state.zs.texture = ptr(0xF1);
    state.zs.view = ptr(0xF2);
    let released = state.begin_resize(0, 0, Some((1440, 900)));
    assert_eq!(released.target, [ptr(0xE1), ptr(0xE2), ptr(0xE3)]);
    assert_eq!(released.zs, [ptr(0xF1), ptr(0xF2)]);
    assert_eq!((released.cx, released.cy), (1440, 900));
    assert_eq!(
        (state.init_data.cx, state.init_data.cy),
        (0, 0),
        "the unfilled request is stored before the client-rect fill"
    );
    let released = state.begin_resize(0, 480, None);
    assert_eq!(
        (released.cx, released.cy),
        (0, 480),
        "a failed client rect fills only zero dimensions"
    );
    let released = state.begin_resize(320, 0, Some((1440, 900)));
    assert_eq!((released.cx, released.cy), (320, 900));

    // Format commits used after a successful ResizeBuffers.
    state.commit_formats(sc::GS_RGBA);
    assert_eq!(
        (
            state.target.dxgi_format_resource,
            state.target.dxgi_format_view,
            state.target.dxgi_format_view_linear
        ),
        (27, 28, 29)
    );
    state.commit_formats(sc::GS_RGBA16F);
    assert_eq!(
        (
            state.target.dxgi_format_resource,
            state.target.dxgi_format_view,
            state.target.dxgi_format_view_linear
        ),
        (10, 10, 10)
    );
    state.commit_formats(sc::GS_RGBA_UNORM);
    assert_eq!(
        (
            state.target.dxgi_format_resource,
            state.target.dxgi_format_view,
            state.target.dxgi_format_view_linear
        ),
        (28, 28, 28)
    );
}

#[test]
fn textures_pure_abi_sizes() {
    assert_eq!(core::mem::size_of::<tp::gs_sampler_info>(), 24);
    assert_eq!(core::mem::size_of::<tp::gs_rect>(), 16);
    assert_eq!(core::mem::size_of::<tp::D3d11Texture2DDesc>(), 44);
    assert_eq!(core::mem::size_of::<tp::D3d11ShaderResourceViewDesc>(), 24);
    assert_eq!(core::mem::size_of::<tp::D3d11RenderTargetViewDesc>(), 20);
    assert_eq!(core::mem::size_of::<tp::D3d11SamplerDesc>(), 52);
    assert_eq!(core::mem::size_of::<tp::D3d11DepthStencilOpDesc>(), 16);
    assert_eq!(core::mem::size_of::<tp::D3d11DepthStencilDesc>(), 52);
    assert_eq!(core::mem::size_of::<tp::D3d11RasterizerDesc>(), 40);
    assert_eq!(core::mem::size_of::<tp::D3d11RenderTargetBlendDesc>(), 32);
    assert_eq!(core::mem::size_of::<tp::D3d11BlendDesc>(), 264);
    assert_eq!(core::mem::size_of::<tp::D3d11Viewport>(), 24);
    assert_eq!(core::mem::size_of::<tp::D3d11Box>(), 24);
    assert_eq!(core::mem::size_of::<tp::D3d11Rect>(), 16);
    assert_eq!(core::mem::size_of::<tp::DxgiSampleDesc>(), 8);
    #[cfg(target_pointer_width = "64")]
    {
        assert_eq!(core::mem::size_of::<tp::D3d11SubresourceData>(), 16);
        assert_eq!(core::mem::size_of::<tp::D3d11MappedSubresource>(), 16);
    }
    assert_eq!(core::mem::offset_of!(tp::D3d11Texture2DDesc, format), 16);
    assert_eq!(
        core::mem::offset_of!(tp::D3d11Texture2DDesc, sample_desc),
        20
    );
    assert_eq!(core::mem::offset_of!(tp::D3d11Texture2DDesc, usage), 28);
    assert_eq!(
        core::mem::offset_of!(tp::D3d11Texture2DDesc, bind_flags),
        32
    );
    assert_eq!(
        core::mem::offset_of!(tp::D3d11Texture2DDesc, cpu_access_flags),
        36
    );
    assert_eq!(
        core::mem::offset_of!(tp::D3d11Texture2DDesc, misc_flags),
        40
    );
    assert_eq!(
        core::mem::offset_of!(tp::D3d11SamplerDesc, border_color),
        28
    );
    assert_eq!(core::mem::offset_of!(tp::D3d11SamplerDesc, max_lod), 48);
    assert_eq!(
        core::mem::offset_of!(tp::D3d11DepthStencilDesc, stencil_read_mask),
        16
    );
    assert_eq!(
        core::mem::offset_of!(tp::D3d11DepthStencilDesc, front_face),
        20
    );
    assert_eq!(
        core::mem::offset_of!(tp::D3d11DepthStencilDesc, back_face),
        36
    );
    assert_eq!(
        core::mem::offset_of!(tp::D3d11RenderTargetBlendDesc, render_target_write_mask),
        28
    );
    assert_eq!(core::mem::offset_of!(tp::D3d11BlendDesc, render_target), 8);
    assert_eq!(core::mem::offset_of!(tp::gs_sampler_info, border_color), 20);
    assert_eq!(core::mem::offset_of!(tp::gs_rect, cy), 12);
    assert_eq!(tp::GS_MAX_TEXTURES, 8);
}

#[test]
fn texture_format_converters_match_oracle() {
    use tp::*;
    let triples: [(gs_color_format, i32, i32, i32); 23] = [
        (GS_UNKNOWN, 0, 0, 0),
        (GS_A8, 65, 65, 65),
        (GS_R8, 61, 61, 61),
        (GS_RGBA, 27, 28, 29),
        (GS_BGRX, 92, 88, 93),
        (GS_BGRA, 90, 87, 91),
        (GS_R10G10B10A2, 24, 24, 24),
        (GS_RGBA16, 11, 11, 11),
        (GS_R16, 56, 56, 56),
        (GS_RGBA16F, 10, 10, 10),
        (GS_RGBA32F, 2, 2, 2),
        (GS_RG16F, 34, 34, 34),
        (GS_RG32F, 16, 16, 16),
        (GS_R16F, 54, 54, 54),
        (GS_R32F, 41, 41, 41),
        (GS_DXT1, 71, 71, 71),
        (GS_DXT3, 74, 74, 74),
        (GS_DXT5, 77, 77, 77),
        (GS_R8G8, 49, 49, 49),
        (GS_RGBA_UNORM, 28, 28, 28),
        (GS_BGRX_UNORM, 88, 88, 88),
        (GS_BGRA_UNORM, 87, 87, 87),
        (GS_RG16, 35, 35, 35),
    ];
    for (format, resource, view, linear) in triples {
        assert_eq!(
            convert_gs_texture_format_resource(format),
            resource,
            "resource {format}"
        );
        assert_eq!(
            convert_gs_texture_format_view(format),
            view,
            "view {format}"
        );
        assert_eq!(
            convert_gs_texture_format_view_linear(format),
            linear,
            "linear {format}"
        );
    }
    assert_eq!(convert_gs_texture_format_resource(23), 0);
    assert_eq!(convert_gs_texture_format_view(-1), 0);
    assert_eq!(convert_gs_texture_format_view_linear(99), 0);
}

#[test]
fn dxgi_and_copy_compare_formats_match_oracle() {
    use tp::*;
    let expected: &[(i32, gs_color_format)] = &[
        (65, GS_A8),
        (61, GS_R8),
        (49, GS_R8G8),
        (27, GS_RGBA),
        (92, GS_BGRX),
        (90, GS_BGRA),
        (24, GS_R10G10B10A2),
        (11, GS_RGBA16),
        (56, GS_R16),
        (10, GS_RGBA16F),
        (2, GS_RGBA32F),
        (34, GS_RG16F),
        (16, GS_RG32F),
        (54, GS_R16F),
        (41, GS_R32F),
        (71, GS_DXT1),
        (74, GS_DXT3),
        (77, GS_DXT5),
        (28, GS_RGBA_UNORM),
        (88, GS_BGRX_UNORM),
        (87, GS_BGRA_UNORM),
        (35, GS_RG16),
        (29, GS_UNKNOWN),
        (91, GS_UNKNOWN),
        (93, GS_UNKNOWN),
        (0, GS_UNKNOWN),
        (999, GS_UNKNOWN),
    ];
    for &(dxgi, gs) in expected {
        assert_eq!(convert_dxgi_texture_format(dxgi), gs, "DXGI {dxgi}");
    }
    assert_eq!(get_copy_compare_format(GS_RGBA), 27);
    assert_eq!(get_copy_compare_format(GS_RGBA_UNORM), 27);
    assert_eq!(get_copy_compare_format(GS_BGRX), 92);
    assert_eq!(get_copy_compare_format(GS_BGRX_UNORM), 92);
    assert_eq!(get_copy_compare_format(GS_BGRA), 90);
    assert_eq!(get_copy_compare_format(GS_BGRA_UNORM), 90);
    assert_eq!(get_copy_compare_format(GS_A8), 65);
    assert_eq!(get_copy_compare_format(GS_UNKNOWN), 0);
}

#[test]
fn format_bpp_levels_and_compression_match_graphics_h() {
    use tp::*;
    let expected: [u32; 23] = [
        0, 8, 8, 32, 32, 32, 32, 64, 16, 64, 128, 32, 64, 16, 32, 4, 8, 8, 16, 32, 32, 32, 32,
    ];
    for (format, bpp) in expected.iter().enumerate() {
        assert_eq!(
            gs_get_format_bpp(format as gs_color_format),
            *bpp,
            "bpp {format}"
        );
    }
    assert_eq!(gs_get_format_bpp(99), 0);
    assert_eq!(gs_get_format_bpp(-1), 0);
    assert!(gs_is_compressed_format(GS_DXT1));
    assert!(gs_is_compressed_format(GS_DXT3));
    assert!(gs_is_compressed_format(GS_DXT5));
    assert!(!gs_is_compressed_format(GS_RGBA));
    assert!(!gs_is_compressed_format(GS_UNKNOWN));
    assert_eq!(gs_get_total_levels(8, 8, 1), 4);
    assert_eq!(gs_get_total_levels(1, 1, 1), 1);
    assert_eq!(gs_get_total_levels(7, 3, 1), 3);
    assert_eq!(gs_get_total_levels(16, 4, 1), 5);
    assert_eq!(gs_get_total_levels(0, 0, 0), 1);
    assert_eq!(gs_get_total_levels(0, 8, 0), 4);
    assert_eq!(gs_get_total_levels(4, 4, 8), 4);
}

#[allow(
    clippy::too_many_lines,
    reason = "one assertion table per gs_* state converter"
)]
#[test]
fn state_converters_match_oracle() {
    use tp::*;
    let depth: &[(gs_depth_test, i32)] = &[
        (GS_NEVER, 1),
        (GS_LESS, 2),
        (GS_LEQUAL, 4),
        (GS_EQUAL, 3),
        (GS_GEQUAL, 7),
        (GS_GREATER, 5),
        (GS_NOTEQUAL, 6),
        (GS_ALWAYS, 8),
    ];
    for &(test, d3d) in depth {
        assert_eq!(convert_gs_depth_test(test), d3d, "depth {test}");
    }
    assert_eq!(convert_gs_depth_test(99), 1);
    let stencil_ops: &[(gs_stencil_op_type, i32)] = &[
        (GS_KEEP, 1),
        (GS_ZERO, 2),
        (GS_REPLACE, 3),
        (GS_INCR, 7),
        (GS_DECR, 8),
        (GS_INVERT, 6),
    ];
    for &(op, d3d) in stencil_ops {
        assert_eq!(convert_gs_stencil_op(op), d3d, "stencil {op}");
    }
    assert_eq!(convert_gs_stencil_op(99), 1);
    // Values from `ConvertGSBlendType` (`d3d11-subsystem.hpp:262-290`),
    // which win over the issue's section 8 table where they differ.
    let blend: &[(gs_blend_type, i32)] = &[
        (GS_BLEND_ZERO, 1),
        (GS_BLEND_ONE, 2),
        (GS_BLEND_SRCCOLOR, 3),
        (GS_BLEND_INVSRCCOLOR, 4),
        (GS_BLEND_SRCALPHA, 5),
        (GS_BLEND_INVSRCALPHA, 6),
        (GS_BLEND_DSTALPHA, 7),
        (GS_BLEND_INVDSTALPHA, 8),
        (GS_BLEND_DSTCOLOR, 9),
        (GS_BLEND_INVDSTCOLOR, 10),
        (GS_BLEND_SRCALPHASAT, 11),
    ];
    for &(kind, d3d) in blend {
        assert_eq!(convert_gs_blend_type(kind), d3d, "blend {kind}");
    }
    assert_eq!(convert_gs_blend_type(99), 2);
    let blend_ops: &[(gs_blend_op_type, i32)] = &[
        (GS_BLEND_OP_ADD, 1),
        (GS_BLEND_OP_SUBTRACT, 2),
        (GS_BLEND_OP_REVERSE_SUBTRACT, 3),
        (GS_BLEND_OP_MIN, 4),
        (GS_BLEND_OP_MAX, 5),
    ];
    for &(op, d3d) in blend_ops {
        assert_eq!(convert_gs_blend_op_type(op), d3d, "blend op {op}");
    }
    assert_eq!(convert_gs_blend_op_type(99), 1);
    assert_eq!(convert_gs_cull_mode(GS_BACK), 3);
    assert_eq!(convert_gs_cull_mode(GS_FRONT), 2);
    assert_eq!(convert_gs_cull_mode(GS_NEITHER), 1);
    assert_eq!(convert_gs_cull_mode(99), 3);
    let topo: &[(gs_draw_mode, i32)] = &[
        (GS_POINTS, 1),
        (GS_LINES, 2),
        (GS_LINESTRIP, 3),
        (GS_TRIS, 4),
        (GS_TRISTRIP, 5),
    ];
    for &(mode, d3d) in topo {
        assert_eq!(convert_gs_topology(mode), d3d, "topology {mode}");
    }
    assert_eq!(convert_gs_topology(99), 1);
    let addresses: &[(gs_address_mode, i32)] = &[
        (GS_ADDRESS_CLAMP, 3),
        (GS_ADDRESS_WRAP, 1),
        (GS_ADDRESS_MIRROR, 2),
        (GS_ADDRESS_BORDER, 4),
        (GS_ADDRESS_MIRRORONCE, 5),
    ];
    for &(mode, d3d) in addresses {
        assert_eq!(convert_gs_address_mode(mode), d3d, "address {mode}");
    }
    assert_eq!(convert_gs_address_mode(99), 1);
    let filters: &[(gs_sample_filter, i32)] = &[
        (GS_FILTER_POINT, 0),
        (GS_FILTER_LINEAR, 21),
        (GS_FILTER_ANISOTROPIC, 85),
        (GS_FILTER_MIN_MAG_POINT_MIP_LINEAR, 1),
        (GS_FILTER_MIN_POINT_MAG_LINEAR_MIP_POINT, 4),
        (GS_FILTER_MIN_POINT_MAG_MIP_LINEAR, 5),
        (GS_FILTER_MIN_LINEAR_MAG_MIP_POINT, 16),
        (GS_FILTER_MIN_LINEAR_MAG_POINT_MIP_LINEAR, 17),
        (GS_FILTER_MIN_MAG_LINEAR_MIP_POINT, 20),
    ];
    for &(filter, d3d) in filters {
        assert_eq!(convert_gs_filter(filter), d3d, "filter {filter}");
    }
    assert_eq!(convert_gs_filter(99), 0);
    let side = StencilSide {
        test: GS_LESS,
        fail: GS_ZERO,
        zfail: GS_REPLACE,
        zpass: GS_INVERT,
    };
    assert_eq!(
        convert_stencil_side(&side),
        D3d11DepthStencilOpDesc {
            stencil_fail_op: 2,
            stencil_depth_fail_op: 3,
            stencil_pass_op: 6,
            stencil_func: 2,
        }
    );
}

#[test]
fn state_bags_defaults_and_transitions_match_cpp() {
    use tp::*;
    assert_eq!(
        RasterState::default(),
        RasterState {
            cull_mode: GS_BACK,
            scissor_enabled: false,
        }
    );
    assert_eq!(
        StencilSide::default(),
        StencilSide {
            test: GS_ALWAYS,
            fail: GS_KEEP,
            zfail: GS_KEEP,
            zpass: GS_KEEP,
        }
    );
    assert_eq!(
        ZStencilState::default(),
        ZStencilState {
            depth_enabled: true,
            depth_write_enabled: true,
            depth_func: GS_LESS,
            stencil_enabled: false,
            stencil_write_enabled: true,
            stencil_front: StencilSide::default(),
            stencil_back: StencilSide::default(),
        }
    );
    let mut raster = RasterState::default();
    assert!(!raster.set_cull_mode(GS_BACK));
    assert!(raster.set_cull_mode(GS_FRONT));
    assert_eq!(raster.cull_mode, GS_FRONT);
    assert!(!raster.set_cull_mode(GS_FRONT));
    assert!(raster.set_cull_mode(77));
    assert_eq!(raster.cull_mode, 77);
    assert!(raster.set_scissor(true));
    assert!(raster.scissor_enabled);
    assert!(raster.set_scissor(true));
    assert!(raster.set_scissor(false));
    assert!(!raster.scissor_enabled);
    let mut zs = ZStencilState::default();
    assert!(!zs.set_depth_test(true));
    assert!(zs.set_depth_test(false));
    assert!(!zs.depth_enabled);
    assert!(!zs.set_depth_test(false));
    assert!(!zs.set_stencil_test(false));
    assert!(zs.set_stencil_test(true));
    assert!(zs.stencil_enabled);
    assert!(!zs.set_stencil_write(true));
    assert!(zs.set_stencil_write(false));
    assert!(!zs.stencil_write_enabled);
    assert!(!zs.set_depth_function(GS_LESS));
    assert!(zs.set_depth_function(GS_ALWAYS));
    assert_eq!(zs.depth_func, GS_ALWAYS);
    assert!(!zs.set_stencil_function(0, GS_LESS));
    assert!(!zs.set_stencil_function(0xff, GS_ALWAYS));
    assert!(zs.set_stencil_function(GS_STENCIL_FRONT, GS_LESS));
    assert_eq!(zs.stencil_front.test, GS_LESS);
    assert_eq!(zs.stencil_back.test, GS_ALWAYS);
    assert!(zs.set_stencil_function(GS_STENCIL_BOTH, GS_NEVER));
    assert_eq!(zs.stencil_front.test, GS_NEVER);
    assert_eq!(zs.stencil_back.test, GS_NEVER);
    assert!(!zs.set_stencil_op(GS_STENCIL_FRONT, GS_KEEP, GS_KEEP, GS_KEEP));
    assert!(zs.set_stencil_op(GS_STENCIL_FRONT, GS_ZERO, GS_REPLACE, GS_INVERT));
    assert_eq!(zs.stencil_front.fail, GS_ZERO);
    assert_eq!(zs.stencil_back.fail, GS_KEEP);
    assert!(zs.set_stencil_op(GS_STENCIL_BACK, GS_ZERO, GS_REPLACE, GS_INVERT));
    assert_eq!(zs.stencil_back.fail, GS_ZERO);
    assert!(!zs.set_stencil_op(GS_STENCIL_BOTH, GS_ZERO, GS_REPLACE, GS_INVERT));
    let mut side = StencilSide::default();
    assert!(!update_stencilside_test(&mut side, GS_ALWAYS));
    assert!(update_stencilside_test(&mut side, GS_LESS));
    assert!(!update_stencilside_op(&mut side, GS_KEEP, GS_KEEP, GS_KEEP));
    assert!(update_stencilside_op(&mut side, GS_KEEP, GS_ZERO, GS_KEEP));
    assert_eq!(side.zfail, GS_ZERO);
}

#[test]
fn blend_state_enable_color_and_factor_transitions_match_cpp() {
    let mut state = BlendState::default();
    assert_eq!(
        state,
        BlendState {
            blend_enabled: true,
            src_factor_c: GS_BLEND_SRCALPHA,
            dest_factor_c: GS_BLEND_INVSRCALPHA,
            src_factor_a: GS_BLEND_ONE,
            dest_factor_a: GS_BLEND_INVSRCALPHA,
            op: GS_BLEND_OP_ADD,
            red_enabled: true,
            green_enabled: true,
            blue_enabled: true,
            alpha_enabled: true,
        }
    );
    assert!(!state.set_enabled(true));
    assert!(state.set_enabled(false));
    assert!(!state.blend_enabled);
    assert!(!state.set_color_enabled(true, true, true, true));
    assert!(state.set_color_enabled(true, false, true, true));
    assert!(!state.green_enabled);
    assert!(!state.set_color_enabled(true, false, true, true));
    // Default `src_factor_a` is ONE, so `set_function` still differs here.
    assert!(state.set_function(GS_BLEND_SRCALPHA, GS_BLEND_INVSRCALPHA));
    assert!(!state.set_function(GS_BLEND_SRCALPHA, GS_BLEND_INVSRCALPHA));
    assert!(state.set_function(GS_BLEND_ONE, GS_BLEND_ZERO));
    assert_eq!(state.src_factor_c, GS_BLEND_ONE);
    assert_eq!(state.dest_factor_a, GS_BLEND_ZERO);
    assert!(!state.set_function_separate(GS_BLEND_ONE, GS_BLEND_ZERO, GS_BLEND_ONE, GS_BLEND_ZERO));
    assert!(state.set_function_separate(
        GS_BLEND_SRCALPHA,
        GS_BLEND_INVSRCALPHA,
        GS_BLEND_ONE,
        GS_BLEND_INVSRCALPHA
    ));
    assert!(!state.set_op(GS_BLEND_OP_ADD));
    assert!(state.set_op(GS_BLEND_OP_MAX));
    assert_eq!(state.op, GS_BLEND_OP_MAX);
}

#[allow(
    clippy::too_many_lines,
    reason = "one assertion table per descriptor builder"
)]
#[test]
fn state_descriptor_builders_match_cpp() {
    use tp::*;
    let default_desc = depth_stencil_desc(&ZStencilState::default());
    assert_eq!(default_desc.depth_enable, 1);
    assert_eq!(default_desc.depth_write_mask, D3D11_DEPTH_WRITE_MASK_ALL);
    assert_eq!(default_desc.depth_func, 2);
    assert_eq!(default_desc.stencil_enable, 0);
    assert_eq!(default_desc.stencil_read_mask, 0xff);
    assert_eq!(default_desc.stencil_write_mask, 0xff);
    let default_side = D3d11DepthStencilOpDesc {
        stencil_fail_op: 1,
        stencil_depth_fail_op: 1,
        stencil_pass_op: 1,
        stencil_func: 8,
    };
    assert_eq!(default_desc.front_face, default_side);
    assert_eq!(default_desc.back_face, default_side);
    let custom = ZStencilState {
        depth_enabled: false,
        depth_write_enabled: false,
        depth_func: GS_ALWAYS,
        stencil_enabled: true,
        stencil_write_enabled: false,
        stencil_front: StencilSide {
            test: GS_NEVER,
            fail: GS_ZERO,
            zfail: GS_INCR,
            zpass: GS_DECR,
        },
        stencil_back: StencilSide {
            test: GS_EQUAL,
            fail: GS_INVERT,
            zfail: GS_REPLACE,
            zpass: GS_KEEP,
        },
    };
    let desc = depth_stencil_desc(&custom);
    assert_eq!(desc.depth_enable, 0);
    assert_eq!(desc.depth_write_mask, D3D11_DEPTH_WRITE_MASK_ZERO);
    assert_eq!(desc.depth_func, 8);
    assert_eq!(desc.stencil_enable, 1);
    assert_eq!(desc.stencil_write_mask, 0);
    assert_eq!(
        desc.front_face,
        D3d11DepthStencilOpDesc {
            stencil_fail_op: 2,
            stencil_depth_fail_op: 7,
            stencil_pass_op: 8,
            stencil_func: 1,
        }
    );
    assert_eq!(
        desc.back_face,
        D3d11DepthStencilOpDesc {
            stencil_fail_op: 6,
            stencil_depth_fail_op: 3,
            stencil_pass_op: 1,
            stencil_func: 3,
        }
    );
    let raster = RasterState {
        cull_mode: GS_NEITHER,
        scissor_enabled: true,
    };
    assert_eq!(
        rasterizer_desc(&raster),
        D3d11RasterizerDesc {
            fill_mode: 3,
            cull_mode: 1,
            front_counter_clockwise: 1,
            depth_bias: 0,
            depth_bias_clamp: 0.0,
            slope_scaled_depth_bias: 0.0,
            depth_clip_enable: 1,
            scissor_enable: 1,
            multisample_enable: 0,
            antialiased_line_enable: 0,
        }
    );
    let blend = blend_desc(
        true,
        GS_BLEND_SRCALPHA,
        GS_BLEND_INVSRCALPHA,
        GS_BLEND_ONE,
        GS_BLEND_INVSRCALPHA,
        GS_BLEND_OP_ADD,
        true,
        false,
        true,
        false,
    );
    let target = D3d11RenderTargetBlendDesc {
        blend_enable: 1,
        src_blend: 5,
        dest_blend: 6,
        blend_op: 1,
        src_blend_alpha: 2,
        dest_blend_alpha: 6,
        blend_op_alpha: 1,
        render_target_write_mask: 1 | 4,
        pad: [0; 3],
    };
    assert_eq!(blend.alpha_to_coverage_enable, 0);
    assert_eq!(blend.independent_blend_enable, 0);
    assert_eq!(blend.render_target, [target; 8]);
    let off = blend_desc(
        false,
        GS_BLEND_ZERO,
        GS_BLEND_SRCALPHASAT,
        GS_BLEND_DSTCOLOR,
        GS_BLEND_INVDSTALPHA,
        GS_BLEND_OP_MIN,
        false,
        false,
        false,
        false,
    );
    let t0 = off.render_target[0];
    assert_eq!(t0.blend_enable, 0);
    assert_eq!(t0.src_blend, 1);
    assert_eq!(t0.dest_blend, 11);
    assert_eq!(t0.src_blend_alpha, 9);
    assert_eq!(t0.dest_blend_alpha, 8);
    assert_eq!(t0.blend_op, 4);
    assert_eq!(t0.blend_op_alpha, 4);
    assert_eq!(t0.render_target_write_mask, 0);
    assert_eq!(off.render_target[1..], [t0; 7]);
}

#[allow(
    clippy::too_many_lines,
    reason = "one assertion table for the texture, SRV, RTV and sampler descriptors"
)]
#[test]
fn texture_and_sampler_descriptors_match_cpp() {
    use tp::*;
    assert_eq!(
        texture2d_desc(8, 4, 28, 3, 0),
        D3d11Texture2DDesc {
            width: 8,
            height: 4,
            mip_levels: 3,
            array_size: 1,
            format: 28,
            sample_desc: DxgiSampleDesc {
                count: 1,
                quality: 0
            },
            usage: 0,
            bind_flags: 0x8,
            cpu_access_flags: 0,
            misc_flags: 0,
        }
    );
    assert_eq!(
        texture2d_desc(8, 4, 28, 3, GS_RENDER_TARGET).bind_flags,
        0x28
    );
    let dynamic = texture2d_desc(8, 4, 28, 3, GS_DYNAMIC | GS_RENDER_TARGET);
    assert_eq!(dynamic.usage, 2);
    assert_eq!(dynamic.cpu_access_flags, 0x1_0000);
    assert_eq!(dynamic.bind_flags, 0x28);
    assert_eq!(dynamic.mip_levels, 3);
    assert_eq!(texture2d_desc(8, 4, 28, 3, GS_SHARED_TEX).misc_flags, 0x2);
    assert_eq!(
        texture2d_desc(8, 4, 28, 3, GS_SHARED_KM_TEX).misc_flags,
        0x100
    );
    assert_eq!(
        texture2d_desc(8, 4, 28, 3, GS_SHARED_TEX | GS_SHARED_KM_TEX).misc_flags,
        0x100
    );
    assert_eq!(texture2d_desc(8, 4, 28, 3, GS_BUILD_MIPMAPS).mip_levels, 0);
    assert_eq!(staging_texture2d_desc(8, 4, 28).usage, 3);
    assert_eq!(staging_texture2d_desc(8, 4, 28).mip_levels, 1);
    assert_eq!(staging_texture2d_desc(8, 4, 28).bind_flags, 0);
    assert_eq!(staging_texture2d_desc(8, 4, 28).cpu_access_flags, 0x2_0000);
    assert_eq!(staging_texture2d_desc(8, 4, 28).misc_flags, 0);
    assert_eq!(srv_desc(28, 3, false).mip_levels, 3);
    assert_eq!(srv_desc(28, 0, false).mip_levels, u32::MAX);
    assert_eq!(srv_desc(28, 3, true).mip_levels, u32::MAX);
    assert_eq!(srv_desc(28, 3, false).most_detailed_mip, 0);
    assert_eq!(srv_desc(28, 3, false).view_dimension, 4);
    assert_eq!(
        rtv_desc(28),
        D3d11RenderTargetViewDesc {
            format: 28,
            view_dimension: 4,
            mip_slice: 0,
            pad: [0; 2],
        }
    );
    assert_eq!(border_color_rgba(0xff00_00ff), [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(border_color_rgba(0), [0.0; 4]);
    assert_eq!(
        border_color_rgba(0x8001_02ff),
        [1.0, 2.0 / 255.0, 1.0 / 255.0, 128.0 / 255.0]
    );
    let info = gs_sampler_info {
        filter: GS_FILTER_ANISOTROPIC,
        address_u: GS_ADDRESS_WRAP,
        address_v: GS_ADDRESS_CLAMP,
        address_w: GS_ADDRESS_BORDER,
        max_anisotropy: -2,
        border_color: 0xff00_00ff,
    };
    let desc = sampler_desc(&info);
    assert_eq!(desc.filter, 85);
    assert_eq!(desc.address_u, 1);
    assert_eq!(desc.address_v, 3);
    assert_eq!(desc.address_w, 4);
    assert_eq!(desc.mip_lod_bias, 0.0);
    assert_eq!(desc.max_anisotropy, u32::MAX - 1);
    assert_eq!(desc.comparison_func, 8);
    assert_eq!(desc.border_color, [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(desc.min_lod, 0.0);
    assert_eq!(desc.max_lod, f32::MAX);
    let defaults = sampler_desc(&gs_sampler_info::default());
    assert_eq!(defaults.filter, 0);
    assert_eq!(defaults.address_u, 3);
    assert_eq!(defaults.address_v, 3);
    assert_eq!(defaults.address_w, 3);
    assert_eq!(defaults.max_anisotropy, 0);
    let unknown = gs_sampler_info {
        filter: 99,
        address_u: 99,
        address_v: 99,
        address_w: 99,
        max_anisotropy: 8,
        border_color: 0,
    };
    let desc = sampler_desc(&unknown);
    assert_eq!(desc.filter, 0);
    assert_eq!(desc.address_u, 1);
    assert_eq!(desc.address_v, 1);
    assert_eq!(desc.address_w, 1);
    assert_eq!(desc.max_anisotropy, 8);
}

#[test]
fn pitch_and_level_size_math_matches_cpp() {
    use tp::*;
    assert_eq!(
        srd_pitches(8, 8, GS_RGBA, 4),
        Some(vec![(32, 256), (16, 64), (8, 16), (4, 4)])
    );
    assert_eq!(
        srd_pitches(8, 8, GS_RGBA, 0),
        Some(vec![(32, 256), (16, 64), (8, 16), (4, 4)]),
        "zero levels falls back to the total mip count"
    );
    // 1x1 has a single mip level; a larger non-zero level count is rejected.
    assert_eq!(srd_pitches(1, 1, GS_RGBA, 3), None);
    assert_eq!(
        backup_level_sizes(8, 8, GS_RGBA, 4),
        Some(vec![256, 64, 16, 4])
    );
    assert_eq!(
        backup_level_sizes(8, 8, GS_RGBA, 0),
        Some(vec![256, 64, 16, 4])
    );
    assert_eq!(backup_level_sizes(1, 1, GS_RGBA, 3), None);
}

#[test]
fn pitch_math_matches_true_u64_values_without_wrapping() {
    use tp::*;
    // Auditor trigger 1: 8192x4096 GS_RGBA32F. The C `uint32_t` slice
    // product (4096 * 8192 * 128 = 2^32) wraps to 0; the true values fit in
    // u32.
    let pitches = srd_pitches(8192, 4096, GS_RGBA32F, 1).unwrap_or_default();
    assert_eq!(pitches, vec![(131_072, 536_870_912)]);
    let sizes = backup_level_sizes(8192, 4096, GS_RGBA32F, 1).unwrap_or_default();
    assert_eq!(sizes, vec![536_870_912]);
    assert!(pitches_covered_by_backups(&pitches, &sizes, 4096));

    // Auditor trigger 2: 16384x8193 GS_RGBA. The C product wraps to a small
    // non-zero value (524288 / 8 = 65536); the true values fit in u32.
    let pitches = srd_pitches(16384, 8193, GS_RGBA, 1).unwrap_or_default();
    assert_eq!(pitches, vec![(65_536, 536_936_448)]);
    let sizes = backup_level_sizes(16384, 8193, GS_RGBA, 1).unwrap_or_default();
    assert_eq!(sizes, vec![536_936_448]);
    assert!(pitches_covered_by_backups(&pitches, &sizes, 8193));

    // Largest row that still fits with its height: 65536x8192 GS_RGBA has
    // row 262144 and size 2^31.
    assert_eq!(
        srd_pitches(65536, 8192, GS_RGBA, 1),
        Some(vec![(262_144, 2_147_483_648)])
    );
    assert_eq!(
        backup_level_sizes(65536, 8192, GS_RGBA, 1),
        Some(vec![2_147_483_648])
    );
}

#[test]
fn pitch_math_rejects_values_that_do_not_fit_u32() {
    use tp::*;
    // 65536x65536 GS_RGBA32F: slice size 2^36, row pitch 2^20.
    assert_eq!(srd_pitches(65536, 65536, GS_RGBA32F, 1), None);
    assert_eq!(backup_level_sizes(65536, 65536, GS_RGBA32F, 1), None);
    // 65536x16384 GS_RGBA: row pitch 262144, slice size 2^32.
    assert_eq!(srd_pitches(65536, 16384, GS_RGBA, 1), None);
    assert_eq!(backup_level_sizes(65536, 16384, GS_RGBA, 1), None);
    // Row pitch alone exceeds u32::MAX even though the u64 product fits.
    assert_eq!(srd_pitches(u32::MAX, 1, GS_RGBA, 1), None);
    assert_eq!(srd_pitches(u32::MAX, 1, GS_RGBA32F, 1), None);
    // The u64 products themselves overflow checked_mul.
    assert_eq!(srd_pitches(u32::MAX, u32::MAX, GS_RGBA32F, 1), None);
    assert_eq!(backup_level_sizes(u32::MAX, u32::MAX, GS_RGBA32F, 1), None);
    assert_eq!(srd_pitches(u32::MAX, u32::MAX, GS_RGBA, 1), None);
    assert_eq!(backup_level_sizes(u32::MAX, u32::MAX, GS_RGBA, 1), None);
}

#[test]
fn pitch_math_rejects_levels_above_total() {
    use tp::*;
    // 8x8 has 4 mip levels; 5 or u32::MAX must be rejected, not allocated.
    assert_eq!(srd_pitches(8, 8, GS_RGBA, 5), None);
    assert_eq!(srd_pitches(8, 8, GS_RGBA, u32::MAX), None);
    assert_eq!(backup_level_sizes(8, 8, GS_RGBA, 5), None);
    assert_eq!(backup_level_sizes(8, 8, GS_RGBA, u32::MAX), None);
    // 4x1 has 3 levels; the total mip count is accepted, one more is not.
    assert_eq!(
        srd_pitches(4, 1, GS_RGBA, 3),
        Some(vec![(16, 16), (8, 4), (4, 1)])
    );
    assert_eq!(backup_level_sizes(4, 1, GS_RGBA, 3), Some(vec![16, 8, 4]));
    assert_eq!(srd_pitches(4, 1, GS_RGBA, 4), None);
    assert_eq!(backup_level_sizes(4, 1, GS_RGBA, 4), None);
    // 0x0 has a single level (`gs_get_total_levels(0, 0, 1) == 1`).
    assert_eq!(srd_pitches(0, 0, GS_RGBA, 1), Some(vec![(0, 0)]));
    assert_eq!(backup_level_sizes(0, 0, GS_RGBA, 1), Some(vec![0]));
    assert_eq!(srd_pitches(0, 0, GS_RGBA, 2), None);
    assert_eq!(srd_pitches(1, 1, GS_RGBA, 2), None);
}

#[test]
fn backup_coverage_checks_each_level_row_span() {
    use tp::*;
    let pitches = srd_pitches(8, 8, GS_RGBA, 4).unwrap_or_default();
    let sizes = backup_level_sizes(8, 8, GS_RGBA, 4).unwrap_or_default();
    assert!(pitches_covered_by_backups(&pitches, &sizes, 8));

    // 8x6 with all four mip levels: the oracle's slice pitch of level 2
    // (12) exceeds that level's backup (8), but D3D11 ignores
    // SysMemSlicePitch for 2D textures and `row_pitch * level_height` fits.
    let pitches = srd_pitches(8, 6, GS_RGBA, 4).unwrap_or_default();
    let sizes = backup_level_sizes(8, 6, GS_RGBA, 4).unwrap_or_default();
    assert_eq!(pitches.get(2), Some(&(8, 12)));
    assert_eq!(sizes.get(2), Some(&8));
    assert!(pitches_covered_by_backups(&pitches, &sizes, 6));

    // 6x6 level 2: row pitch 6 over a 1-row backup of 4 bytes is uncovered.
    let pitches = srd_pitches(6, 6, GS_RGBA, 3).unwrap_or_default();
    let sizes = backup_level_sizes(6, 6, GS_RGBA, 3).unwrap_or_default();
    assert_eq!(pitches.last(), Some(&(6, 9)));
    assert_eq!(sizes.last(), Some(&4));
    assert!(!pitches_covered_by_backups(&pitches, &sizes, 6));
    assert!(!pitches_covered_by_backups(&[(6, 9)], &[4], 1));

    // Length mismatch is never covered; a zero-length backup only covers a
    // zero row pitch.
    assert!(!pitches_covered_by_backups(&[(4, 4), (2, 1)], &[4], 1));
    assert!(pitches_covered_by_backups(&[(0, 0)], &[0], 1));
    assert!(!pitches_covered_by_backups(&[(4, 4)], &[0], 1));
}

#[test]
fn copy_validation_errors_in_oracle_order() {
    use tp::*;
    let src = TextureExtent {
        texture_type: GS_TEXTURE_2D,
        format: GS_RGBA,
        width: 8,
        height: 8,
    };
    let dst = TextureExtent {
        texture_type: GS_TEXTURE_2D,
        format: GS_RGBA_UNORM,
        width: 8,
        height: 8,
    };
    let bgra = TextureExtent {
        format: GS_BGRA,
        ..dst
    };
    let cube = TextureExtent {
        texture_type: GS_TEXTURE_CUBE,
        ..src
    };
    assert_eq!(
        validate_copy_region(None, 0, 0, None, 0, 0, 0, 0).unwrap_err(),
        ERR_COPY_SOURCE_NULL
    );
    // The oracle checks `src` before `dst`.
    assert_eq!(
        validate_copy_region(Some(dst), 0, 0, None, 0, 0, 0, 0).unwrap_err(),
        ERR_COPY_SOURCE_NULL
    );
    assert_eq!(
        validate_copy_region(None, 0, 0, Some(src), 0, 0, 0, 0).unwrap_err(),
        ERR_COPY_DESTINATION_NULL
    );
    assert_eq!(
        validate_copy_region(Some(dst), 0, 0, Some(cube), 0, 0, 0, 0).unwrap_err(),
        ERR_COPY_NOT_2D
    );
    assert_eq!(
        validate_copy_region(Some(cube), 0, 0, Some(src), 0, 0, 0, 0).unwrap_err(),
        ERR_COPY_NOT_2D
    );
    assert_eq!(
        validate_copy_region(Some(bgra), 0, 0, Some(src), 0, 0, 0, 0).unwrap_err(),
        ERR_FORMATS_DO_NOT_MATCH
    );
    // RGBA and RGBA_UNORM share the compare format.
    let whole = validate_copy_region(Some(dst), 0, 0, Some(src), 0, 0, 0, 0).unwrap();
    assert_eq!(
        whole,
        CopyPlan {
            dst_x: 0,
            dst_y: 0,
            src_x: 0,
            src_y: 0,
            copy_width: 0,
            copy_height: 0,
        }
    );
    assert!(whole.is_whole_resource_copy());
    let sub = validate_copy_region(Some(dst), 2, 2, Some(src), 1, 1, 4, 4).unwrap();
    assert_eq!(
        sub,
        CopyPlan {
            dst_x: 2,
            dst_y: 2,
            src_x: 1,
            src_y: 1,
            copy_width: 4,
            copy_height: 4,
        }
    );
    assert!(!sub.is_whole_resource_copy());
    let implicit = validate_copy_region(Some(dst), 0, 0, Some(src), 2, 4, 0, 0).unwrap();
    assert_eq!((implicit.copy_width, implicit.copy_height), (6, 4));
    assert!(!implicit.is_whole_resource_copy());
    assert_eq!(
        validate_copy_region(Some(dst), 0, 0, Some(src), 0, 0, 4, 9).unwrap_err(),
        ERR_COPY_REGION_TOO_SMALL
    );
    assert!(validate_copy_region(Some(dst), 4, 4, Some(src), 4, 4, 4, 4).is_ok());
    assert_eq!(
        validate_copy_region(Some(dst), 4, 4, Some(src), 4, 4, 5, 4).unwrap_err(),
        ERR_COPY_REGION_TOO_SMALL
    );
    let wrapped = TextureExtent {
        width: 4,
        height: 4,
        ..src
    };
    assert_eq!(
        validate_copy_region(Some(dst), 0, 0, Some(wrapped), 9, 0, 0, 0).unwrap_err(),
        ERR_COPY_REGION_TOO_SMALL
    );
    assert!(
        validate_copy_region(Some(dst), 0, 0, Some(wrapped), 0, 0, 0, 0)
            .unwrap()
            .is_whole_resource_copy()
    );
}

#[test]
fn copy_box_and_stage_validation_match_oracle() {
    use tp::*;
    let (whole, region) = copy_box(0, 0, 0, 0, 0, 0, 4, 5);
    assert!(whole);
    assert_eq!(
        region,
        D3d11Box {
            left: 0,
            top: 0,
            front: 0,
            right: 3,
            bottom: 4,
            back: 1,
        }
    );
    let (whole, region) = copy_box(2, 2, 9, 8, 0, 0, 4, 5);
    assert!(!whole);
    assert_eq!(
        region,
        D3d11Box {
            left: 9,
            top: 8,
            front: 0,
            right: 3,
            bottom: 4,
            back: 1,
        }
    );
    let (whole, region) = copy_box(1, 1, 1, 1, 3, 4, 10, 10);
    assert!(!whole);
    assert_eq!((region.left, region.right), (1, 4));
    assert_eq!((region.top, region.bottom), (1, 5));
    assert_eq!((region.front, region.back), (0, 1));
    let (whole, region) = copy_box(1, 1, u32::MAX, 3, 2, 4, 4, 4);
    assert!(!whole);
    assert_eq!(region.right, 1);
    assert_eq!(region.bottom, 7);
    let src = TextureExtent {
        texture_type: GS_TEXTURE_2D,
        format: GS_RGBA,
        width: 8,
        height: 8,
    };
    let stage = StageExtent {
        format: GS_RGBA,
        width: 8,
        height: 8,
    };
    assert_eq!(
        stage_texture_validation(None, None).unwrap_err(),
        ERR_COPY_SOURCE_NULL
    );
    assert_eq!(
        stage_texture_validation(
            Some(TextureExtent {
                texture_type: GS_TEXTURE_3D,
                ..src
            }),
            None,
        )
        .unwrap_err(),
        ERR_SOURCE_NOT_2D
    );
    assert_eq!(
        stage_texture_validation(Some(src), None).unwrap_err(),
        ERR_STAGE_DESTINATION_NULL
    );
    assert_eq!(
        stage_texture_validation(
            Some(src),
            Some(StageExtent {
                format: GS_BGRA,
                ..stage
            }),
        )
        .unwrap_err(),
        ERR_FORMATS_DO_NOT_MATCH
    );
    assert!(
        stage_texture_validation(
            Some(src),
            Some(StageExtent {
                format: GS_UNKNOWN,
                ..stage
            }),
        )
        .is_ok()
    );
    assert_eq!(
        stage_texture_validation(Some(src), Some(StageExtent { width: 7, ..stage }),).unwrap_err(),
        ERR_STAGE_DIMENSIONS_MISMATCH
    );
    assert!(stage_texture_validation(Some(src), Some(stage)).is_ok());
}

#[test]
fn viewport_scissor_and_projection_match_cpp() {
    use tp::*;
    assert_eq!(
        viewport_desc(1, 2, 64, 32),
        D3d11Viewport {
            top_left_x: 1.0,
            top_left_y: 2.0,
            width: 64.0,
            height: 32.0,
            min_depth: 0.0,
            max_depth: 1.0,
        }
    );
    assert_eq!(
        stored_viewport(-1, -2, 0, 64),
        gs_rect {
            x: -1,
            y: -2,
            cx: 0,
            cy: 64,
        }
    );
    assert_eq!(
        scissor_rect(&gs_rect {
            x: 1,
            y: 2,
            cx: 64,
            cy: 32,
        }),
        D3d11Rect {
            left: 1,
            top: 2,
            right: 65,
            bottom: 34,
        }
    );
    assert_eq!(
        scissor_rect(&gs_rect {
            x: i32::MAX,
            y: -5,
            cx: 10,
            cy: 5,
        }),
        D3d11Rect {
            left: i32::MAX,
            top: -5,
            right: i32::MIN + 9,
            bottom: 0,
        }
    );
    let matrix = ortho(-3.0, 5.0, -2.0, 4.0, 0.5, 100.0);
    assert_eq!(matrix[0], 0.25);
    assert_eq!(matrix[12], -0.25);
    assert_eq!(matrix[5], 2.0 / -6.0);
    assert_eq!(matrix[13], 2.0 / 6.0);
    assert_eq!(matrix[10], 1.0 / 99.5);
    assert_eq!(matrix[14], 0.5 / -99.5);
    assert_eq!(matrix[15], 1.0);
    for i in [1, 2, 3, 4, 6, 7, 8, 9, 11] {
        assert_eq!(matrix[i], 0.0, "ortho zero entry {i}");
    }
    let degenerate = ortho(1.0, 1.0, 0.0, 0.0, 2.0, 2.0);
    assert_eq!(degenerate[0], f32::INFINITY);
    assert_eq!(degenerate[5], f32::NEG_INFINITY);
    assert_eq!(degenerate[10], f32::INFINITY);
    assert_eq!(degenerate[12], f32::NEG_INFINITY);
    assert!(degenerate[13].is_nan());
    assert_eq!(degenerate[14], f32::NEG_INFINITY);
    let matrix = frustum(-3.0, 5.0, -2.0, 4.0, 0.5, 100.0);
    assert_eq!(matrix[0], 0.125);
    assert_eq!(matrix[8], -0.25);
    assert_eq!(matrix[5], 1.0 / -6.0);
    assert_eq!(matrix[9], 2.0 / 6.0);
    assert_eq!(matrix[10], 100.0 / 99.5);
    assert_eq!(matrix[14], 50.0 / -99.5);
    assert_eq!(matrix[11], 1.0);
    for i in [1, 2, 3, 4, 6, 7, 12, 13, 15] {
        assert_eq!(matrix[i], 0.0, "frustum zero entry {i}");
    }
    assert_eq!(
        identity_matrix(),
        [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ]
    );
}

#[test]
fn texture_pipeline_tracker_and_sampler_rules_match_cpp() {
    let mut tracker = sc::PipelineState::default();
    let (tex, view, resource) = (ptr(0x1000), ptr(0x2000), ptr(0x3000));
    let (tex2, view2, resource2) = (ptr(0x1100), ptr(0x2100), ptr(0x3100));
    assert!(!tracker.bind_texture(8, tex, view, resource));
    assert!(tracker.bind_texture(0, tex, view, resource));
    assert_eq!(tracker.bound_texture_mask, 1);
    assert!(!tracker.bind_texture(0, tex, view, resource));
    assert!(tracker.bind_texture(0, tex2, view2, resource));
    assert_eq!(tracker.bound_texture_mask, 1);
    assert!(tracker.bind_texture(1, tex, view, resource2));
    assert_eq!(tracker.bound_texture_mask, 0b11);
    assert_eq!(
        tracker.unbind_texture(std::ptr::null(), std::ptr::null()),
        0
    );
    assert_eq!(tracker.unbind_texture(tex2, std::ptr::null()), 1);
    assert_eq!(tracker.bound_texture_mask, 0b10);
    assert_eq!(tracker.unbind_texture(std::ptr::null(), resource2), 0b10);
    assert_eq!(tracker.bound_texture_mask, 0);
    assert_eq!(tracker.unbind_texture(tex, std::ptr::null()), 0);
    assert!(tracker.bind_texture(2, tex, view, resource));
    assert!(tracker.bind_texture(2, tex, std::ptr::null_mut(), resource));
    assert_eq!(tracker.bound_texture_mask, 0);
    assert!(!tracker.bind_texture(2, tex, std::ptr::null_mut(), resource));
    assert!(tracker.bind_texture(3, tex, view, resource));
    assert_eq!(
        tracker.unbind_hazard_srvs_for_render_target(std::ptr::null()),
        0
    );
    assert_eq!(
        tracker.unbind_hazard_srvs_for_render_target(resource),
        1 << 3
    );
    assert_eq!(tracker.bound_textures[3], std::ptr::null());
    assert!(!tracker.is_resource_bound_as_render_target(resource));
    tracker.set_bound_render_target(resource);
    assert!(tracker.is_resource_bound_as_render_target(resource));
    assert!(!tracker.is_resource_bound_as_render_target(std::ptr::null()));
    tracker.clear_bound_render_target();
    assert!(!tracker.is_resource_bound_as_render_target(resource));
    let (a, b) = (ptr(0x5000), ptr(0x6000));
    tracker.set_desired_sampler(8, a);
    assert_eq!(tracker.desired_samplers, [std::ptr::null::<c_void>(); 8]);
    tracker.set_desired_sampler(2, a);
    assert_eq!(tracker.desired_samplers[2], a as *const c_void);
    assert_eq!(tracker.sampler_dirty_mask, 1 << 2);
    tracker.set_desired_sampler(2, a);
    assert_eq!(tracker.sampler_dirty_mask, 1 << 2);
    tracker.set_desired_sampler(2, std::ptr::null_mut());
    assert_eq!(tracker.sampler_dirty_mask, 0);
    tracker.set_desired_sampler(2, a);
    tracker.set_desired_sampler(5, b);
    tracker.bound_samplers[2] = a as *const c_void;
    tracker.bound_samplers[5] = b as *const c_void;
    assert_eq!(tracker.invalidate_sampler(std::ptr::null()), 0);
    assert_eq!(tracker.invalidate_sampler(a), 1 << 2);
    assert_eq!(tracker.desired_samplers[2], std::ptr::null());
    assert_eq!(tracker.bound_samplers[2], std::ptr::null());
    assert_eq!(tracker.desired_samplers[5], b as *const c_void);
    assert_eq!(tracker.sampler_dirty_mask, 0);
    assert_eq!(tracker.invalidate_sampler(b), 1 << 5);
    assert_eq!(tracker.bound_samplers[5], std::ptr::null());
    assert_eq!(tracker.sampler_dirty_mask, 0);
}

#[test]
fn clear_textures_and_sampler_slot_runs_match_cpp() {
    use tp::*;
    let mut runs: Vec<(u32, u32)> = Vec::new();
    unbind_sampler_slots(0b0101_0011, |start, count| runs.push((start, count)));
    assert_eq!(runs, vec![(0, 2), (4, 1), (6, 1)]);
    runs.clear();
    unbind_sampler_slots(0, |start, count| runs.push((start, count)));
    assert!(runs.is_empty());
    unbind_sampler_slots(0xff, |start, count| runs.push((start, count)));
    assert_eq!(runs, vec![(0, 8)]);
    let mut tracker = sc::PipelineState::default();
    let (tex, view, resource) = (ptr(0x1200), ptr(0x2200), ptr(0x3200));
    assert!(tracker.bind_texture(0, tex, view, resource));
    assert!(tracker.bind_texture(1, tex, view, resource));
    assert!(tracker.bind_texture(4, tex, view, resource));
    assert!(tracker.bind_texture(6, tex, view, resource));
    let mut range = sc::SlotRange::default();
    assert!(sc::clear_textures(&mut tracker, &mut range));
    assert_eq!((range.start, range.count), (0, 7));
    assert_eq!(tracker.bound_texture_mask, 0);
    assert_eq!(tracker.bound_textures, [std::ptr::null::<c_void>(); 8]);
    assert_eq!(tracker.bound_texture_views, [std::ptr::null::<c_void>(); 8]);
    assert_eq!(
        tracker.bound_texture_resources,
        [std::ptr::null::<c_void>(); 8]
    );
    assert!(!sc::clear_textures(&mut tracker, &mut range));
}

#[test]
fn swap_target_fields_and_device_core_match_oracle() {
    let target = sc::SwapTarget {
        is_render_target: true,
        format: tp::GS_RGBA,
        width: 640,
        height: 480,
        dxgi_format_resource: 27,
        dxgi_format_view: 28,
        dxgi_format_view_linear: 29,
        texture: ptr(0x7000),
        rtv: ptr(0x7100),
        rtv_linear: ptr(0x7200),
    };
    let fields = target.fields();
    assert_eq!(fields.texture, ptr(0x7000));
    assert_eq!(fields.render_target, ptr(0x7100));
    assert_eq!(fields.render_target_linear, ptr(0x7200));
    assert_eq!((fields.width, fields.height), (640, 480));
    assert_eq!(fields.format, tp::GS_RGBA);
    assert_eq!(
        (fields.dxgi_format_view, fields.dxgi_format_view_linear),
        (28, 29)
    );
    assert_eq!(sc::select_target_view(&fields, false), ptr(0x7100));
    assert_eq!(sc::select_target_view(&fields, true), ptr(0x7200));
    let mut null_fields = fields;
    null_fields.render_target = std::ptr::null_mut();
    assert!(sc::select_target_view(&null_fields, false).is_null());
    assert_eq!(sc::select_target_view(&null_fields, true), ptr(0x7200));
    let mut state = sc::DeviceCore::default();
    let (heap, zs) = (ptr(0x7300), ptr(0x7400));
    assert!(state.set_render_target_with_type(heap, zs, 2, true));
    assert_eq!(state.cur_render_target, heap);
    assert_eq!(state.cur_zstencil_buffer, zs);
    assert_eq!(state.cur_color_space, 2);
    assert!(state.cur_framebuffer_invalidate);
    assert!(state.set_render_target_with_type(heap, zs, 1, true));
    assert_eq!(state.cur_color_space, 1);
    // Equal pair updates the color space before the 2D-type rejection.
    assert!(!state.set_render_target_with_type(heap, zs, 0, false));
    assert_eq!(state.cur_color_space, 0);
    assert_eq!(state.cur_render_target, heap);
    assert_eq!(state.visible_render_target(), heap);
    assert!(state.set_render_target_with_type(std::ptr::null_mut(), std::ptr::null_mut(), 0, true));
    assert!(state.cur_render_target.is_null());
    let mut fresh = sc::DeviceCore::default();
    let chain = sc::SwapChainToken {
        handle: ptr(0x7500),
        target: ptr(0x7600),
        zs: ptr(0x7700),
        space: 1,
    };
    assert!(fresh.load_swapchain(Some(chain)));
    assert_eq!(fresh.cur_swap_chain, ptr(0x7500));
    assert_eq!(fresh.cur_render_target, ptr(0x7600));
    assert_eq!(fresh.cur_zstencil_buffer, ptr(0x7700));
    assert_eq!(fresh.cur_color_space, 1);
    assert!(fresh.visible_render_target().is_null());
    assert!(fresh.visible_zstencil_target().is_null());
    assert!(fresh.load_swapchain(None));
    assert!(fresh.cur_swap_chain.is_null());
    assert!(fresh.cur_render_target.is_null());
    assert!(fresh.cur_zstencil_buffer.is_null());
    assert_eq!(fresh.cur_color_space, 0);
    let mut state = sc::DeviceCore::default();
    assert!(state.set_render_target_with_type(heap, zs, 2, true));
    assert!(
        state
            .pipeline_state
            .bind_texture(0, heap, ptr(0x2100), heap)
    );
    state.pipeline_state.set_bound_render_target(heap);
    assert_eq!(state.unbind_texture_from_device(heap, heap), (1, true));
    assert!(state.cur_render_target.is_null());
    assert!(state.pipeline_state.bound_render_target_resource.is_null());
    assert_eq!(
        state.unbind_texture_from_device(std::ptr::null_mut(), heap),
        (0, false)
    );
}

#[test]
fn texture_error_and_log_strings_are_verbatim() {
    use tp::*;
    assert_eq!(
        ERR_CREATE_2D_TEXTURE.to_str().unwrap(),
        "Failed to create 2D texture"
    );
    assert_eq!(
        ERR_CREATE_GDI_SURFACE.to_str().unwrap(),
        "Failed to create GDI surface"
    );
    assert_eq!(
        ERR_QUERY_KEYED_MUTEX.to_str().unwrap(),
        "Failed to query IDXGIKeyedMutex"
    );
    assert_eq!(ERR_CREATE_SRV.to_str().unwrap(), "Failed to create SRV");
    assert_eq!(
        ERR_CREATE_LINEAR_SRV.to_str().unwrap(),
        "Failed to create linear SRV"
    );
    assert_eq!(ERR_CREATE_RTV.to_str().unwrap(), "Failed to create RTV");
    assert_eq!(
        ERR_CREATE_LINEAR_RTV.to_str().unwrap(),
        "Failed to create linear RTV"
    );
    assert_eq!(
        ERR_CREATE_SAMPLER_STATE.to_str().unwrap(),
        "Failed to create sampler state"
    );
    assert_eq!(
        ERR_CREATE_STAGING_SURFACE.to_str().unwrap(),
        "Failed to create staging surface"
    );
    assert_eq!(
        ERR_COPY_SOURCE_NULL.to_str().unwrap(),
        "Source texture is NULL"
    );
    assert_eq!(
        ERR_COPY_DESTINATION_NULL.to_str().unwrap(),
        "Destination texture is NULL"
    );
    assert_eq!(
        ERR_COPY_NOT_2D.to_str().unwrap(),
        "Source and destination textures must be a 2D textures"
    );
    assert_eq!(
        ERR_FORMATS_DO_NOT_MATCH.to_str().unwrap(),
        "Source and destination formats do not match"
    );
    assert_eq!(
        ERR_COPY_REGION_TOO_SMALL.to_str().unwrap(),
        "Destination texture region is not big enough to hold the source region"
    );
    assert_eq!(
        ERR_SOURCE_NOT_2D.to_str().unwrap(),
        "Source texture must be a 2D texture"
    );
    assert_eq!(
        ERR_STAGE_DESTINATION_NULL.to_str().unwrap(),
        "Destination surface is NULL"
    );
    assert_eq!(
        ERR_STAGE_DIMENSIONS_MISMATCH.to_str().unwrap(),
        "Source and destination must have the same dimensions"
    );
    assert_eq!(
        LOG_TEXTURE_CREATE_FAILED.to_str().unwrap(),
        "device_texture_create (D3D11): %s (%08lX)"
    );
    assert_eq!(
        LOG_TEXTURE_CREATE_STRING_FAILED.to_str().unwrap(),
        "device_texture_create (D3D11): %s"
    );
    assert_eq!(
        LOG_STAGESURFACE_CREATE_FAILED.to_str().unwrap(),
        "device_stagesurface_create (D3D11): %s (%08lX)"
    );
    assert_eq!(
        LOG_SAMPLERSTATE_CREATE_FAILED.to_str().unwrap(),
        "device_samplerstate_create (D3D11): %s (%08lX)"
    );
    assert_eq!(
        LOG_COPY_TEXTURE_FAILED.to_str().unwrap(),
        "device_copy_texture (D3D11): %s"
    );
    assert_eq!(
        LOG_NOT_RENDER_TARGET.to_str().unwrap(),
        "device_draw (D3D11): texture is not a render target"
    );
    assert_eq!(
        LOG_QUERY_INTERFACE_FAILED.to_str().unwrap(),
        "InitTexture: Failed to query interface: %08lX"
    );
    assert_eq!(
        LOG_GET_SHARED_HANDLE_FAILED.to_str().unwrap(),
        "GetSharedHandle: Failed to get shared handle: %08lX"
    );
}

// --- D3D11 shaders, shader parameters, index buffers and device_draw ------

/// A parsed `shader_var` for the pure `ShaderProcessor` builder tests.
fn sp_var(type_name: &[u8], name: &[u8], mapping: Option<&[u8]>, var_type: i32) -> sp::ParsedVar {
    sp::ParsedVar {
        type_name: type_name.to_vec(),
        name: name.to_vec(),
        mapping: mapping.map(|m| m.to_vec()),
        var_type,
        array_count: 0,
        default_value: Vec::new(),
    }
}

/// A `ParamInit` as `build_params` would produce it: no texture id, no
/// array, position not yet assigned, no default.
fn sp_uniform(name: &[u8], param_type: i32) -> sp::ParamInit {
    sp::ParamInit {
        name: name.to_vec(),
        param_type,
        texture_id: 0,
        array_count: 0,
        pos: 0,
        default_value: Vec::new(),
    }
}

/// A `ParamValue` bound to its shader (`has_shader = true`), as
/// `BuildConstantBuffer` leaves every parameter before any setter runs.
fn sp_bound_param(name: &[u8], param_type: i32, pos: usize) -> sp::ParamValue {
    let mut init = sp_uniform(name, param_type);
    init.pos = pos;
    let mut param = sp::ParamValue::from_init(&init);
    param.has_shader = true;
    param
}

/// The in-memory bytes of a slice of `f32`s, as `shader_setval_inline` copies
/// them.
fn sp_f32_bytes(values: &[f32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_ne_bytes())
        .collect()
}

/// The comparable summary of an input layout element:
/// `(semantic name, semantic index, DXGI format, input slot)`.
fn sp_layout_summary(layout: &[sp::InputElement]) -> Vec<(&'static std::ffi::CStr, u32, i32, u32)> {
    layout
        .iter()
        .map(|e| (e.semantic_name, e.semantic_index, e.format, e.input_slot))
        .collect()
}

/// One simulated `UploadParams` pass over a constant pack, mirroring
/// `test/cmocka/test_d3d11_upload_and_pipeline_state.cpp:31-54`: skip when
/// `can_skip_pack`, else reset and put both blocks, then count the Map/Unmap
/// whenever `needs_upload`, and mark uploaded when the map succeeds.
#[derive(Default)]
struct UploadProbe {
    pack_calls: usize,
    map_uploads: usize,
}

impl UploadProbe {
    fn run(
        &mut self,
        pack: &mut sp::ShaderConstantPack,
        constant_size: usize,
        a: &[u8],
        b: &[u8],
        map_succeeds: bool,
    ) {
        if pack.can_skip_pack(constant_size) {
            return;
        }
        self.pack_calls += 1;
        pack.reset(constant_size);
        if constant_size > 0 {
            pack.put(0, a);
            pack.put(16, b);
        }
        assert_eq!(pack.data.len(), constant_size);
        if pack.needs_upload() {
            self.map_uploads += 1;
            if !map_succeeds {
                return;
            }
        }
        pack.mark_uploaded();
    }
}

/// The ABI sizes and offsets of the `libobs/graphics` structs the shader
/// exports read and write (`vec2.h`, `vec3.h`, `vec4.h`, `matrix3.h`,
/// `matrix4.h`, `graphics.h:331-334`), asserted at run time.
#[test]
fn shaders_pure_abi_sizes_and_offsets() {
    use sp::*;
    use std::mem::{align_of, offset_of, size_of};
    assert_eq!(size_of::<vec2>(), 8);
    assert_eq!(align_of::<vec2>(), 4);
    assert_eq!((offset_of!(vec2, x), offset_of!(vec2, y)), (0, 4));
    // `struct vec3` carries the `__m128` union member, so its stride is 16.
    assert_eq!(size_of::<vec3>(), 16);
    assert_eq!(align_of::<vec3>(), 16);
    assert_eq!(
        (
            offset_of!(vec3, x),
            offset_of!(vec3, y),
            offset_of!(vec3, z),
            offset_of!(vec3, w),
        ),
        (0, 4, 8, 12)
    );
    assert_eq!(size_of::<vec4>(), 16);
    assert_eq!(align_of::<vec4>(), 16);
    assert_eq!(
        (
            offset_of!(vec4, x),
            offset_of!(vec4, y),
            offset_of!(vec4, z),
            offset_of!(vec4, w),
        ),
        (0, 4, 8, 12)
    );
    assert_eq!(size_of::<matrix3>(), 64);
    assert_eq!(align_of::<matrix3>(), 16);
    assert_eq!(
        (
            offset_of!(matrix3, x),
            offset_of!(matrix3, y),
            offset_of!(matrix3, z),
            offset_of!(matrix3, t),
        ),
        (0, 16, 32, 48)
    );
    assert_eq!(size_of::<matrix4>(), 64);
    assert_eq!(align_of::<matrix4>(), 16);
    assert_eq!(
        (
            offset_of!(matrix4, x),
            offset_of!(matrix4, y),
            offset_of!(matrix4, z),
            offset_of!(matrix4, t),
        ),
        (0, 16, 32, 48)
    );
    assert_eq!(size_of::<gs_shader_param_info>(), 16);
    assert_eq!(align_of::<gs_shader_param_info>(), 8);
    assert_eq!(offset_of!(gs_shader_param_info, r#type), 0);
    assert_eq!(offset_of!(gs_shader_param_info, name), 8);
    // Pure mirror of `struct gs_sampler_info`: six 4-byte fields.
    assert_eq!(size_of::<SamplerInfo>(), 24);
}

/// `enum gs_shader_param_type` (`graphics.h:309-323`) and the other C enum
/// values the pure tables are indexed by.
#[test]
fn shader_param_type_tables_match_graphics_h() {
    use sp::*;
    let values = [
        param::UNKNOWN,
        param::BOOL,
        param::FLOAT,
        param::INT,
        param::STRING,
        param::VEC2,
        param::VEC3,
        param::VEC4,
        param::INT2,
        param::INT3,
        param::INT4,
        param::MATRIX4X4,
        param::TEXTURE,
    ];
    for (index, value) in values.into_iter().enumerate() {
        assert_eq!(
            usize::try_from(value).unwrap(),
            index,
            "GS_SHADER_PARAM_* are numbered 0..=12 in graphics.h"
        );
    }
    assert_eq!((GS_SHADER_VERTEX, GS_SHADER_PIXEL), (0, 1));
    assert_eq!(GS_MAX_TEXTURES, 8);
    assert_eq!(
        (GS_POINTS, GS_LINES, GS_LINESTRIP, GS_TRIS, GS_TRISTRIP),
        (0, 1, 2, 3, 4)
    );
    assert_eq!((GS_UNSIGNED_SHORT, GS_UNSIGNED_LONG), (0, 1));
    assert_eq!(
        (
            SHADER_VAR_NONE,
            SHADER_VAR_IN,
            SHADER_VAR_INOUT,
            SHADER_VAR_OUT,
            SHADER_VAR_UNIFORM,
            SHADER_VAR_CONST,
        ),
        (0, 0, 1, 2, 3, 4)
    );
}

/// `get_shader_param_type` (`shader-param-names.c.h`): the exact `strcmp`
/// table plus the case-sensitive `texture` prefix (`astrcmp_n`).
#[test]
fn shader_param_type_parses_hlsl_type_names() {
    use sp::*;
    let cases: &[(&[u8], i32)] = &[
        (b"float", param::FLOAT),
        (b"float2", param::VEC2),
        (b"float3", param::VEC3),
        (b"float4", param::VEC4),
        (b"int2", param::INT2),
        (b"int3", param::INT3),
        (b"int4", param::INT4),
        (b"texture", param::TEXTURE),
        (b"texture2d", param::TEXTURE),
        (b"texture3d", param::TEXTURE),
        (b"texture_cube", param::TEXTURE),
        (b"texture_rect", param::TEXTURE),
        (b"float4x4", param::MATRIX4X4),
        (b"bool", param::BOOL),
        (b"int", param::INT),
        (b"string", param::STRING),
        (b"sampler", param::UNKNOWN),
        (b"double", param::UNKNOWN),
        (b"float4x3", param::UNKNOWN),
        (b"float1", param::UNKNOWN),
        // `astrcmp_n` is case-sensitive: `Texture2D` is not a texture type.
        (b"Texture2D", param::UNKNOWN),
        (b"tex", param::UNKNOWN),
        (b"", param::UNKNOWN),
    ];
    for &(name, want) in cases {
        assert_eq!(
            shader_param_type(name),
            want,
            "{}",
            String::from_utf8_lossy(name)
        );
    }
}

/// `get_sample_filter` (`shader-param-names.c.h`): `Anisotropy`/`Point`/
/// `Linear` compare case-insensitively; the long `MIN_*` names compare with
/// `strcmp`; the enum matches `enum gs_sample_filter`.
#[test]
fn sample_filter_tables_match_shader_param_names() {
    use sp::*;
    assert_eq!(
        (
            filter::POINT,
            filter::LINEAR,
            filter::ANISOTROPIC,
            filter::MIN_MAG_POINT_MIP_LINEAR,
            filter::MIN_POINT_MAG_LINEAR_MIP_POINT,
            filter::MIN_POINT_MAG_MIP_LINEAR,
            filter::MIN_LINEAR_MAG_MIP_POINT,
            filter::MIN_LINEAR_MAG_POINT_MIP_LINEAR,
            filter::MIN_MAG_LINEAR_MIP_POINT,
        ),
        (0, 1, 2, 3, 4, 5, 6, 7, 8)
    );

    let filters: &[(&[u8], i32)] = &[
        (b"Anisotropy", filter::ANISOTROPIC),
        (b"anisotropy", filter::ANISOTROPIC),
        (b"ANISOTROPY", filter::ANISOTROPIC),
        (b"Point", filter::POINT),
        (b"POINT", filter::POINT),
        (b"MIN_MAG_MIP_POINT", filter::POINT),
        (b"Linear", filter::LINEAR),
        (b"linear", filter::LINEAR),
        (b"MIN_MAG_MIP_LINEAR", filter::LINEAR),
        (
            b"MIN_MAG_POINT_MIP_LINEAR",
            filter::MIN_MAG_POINT_MIP_LINEAR,
        ),
        (
            b"MIN_POINT_MAG_LINEAR_MIP_POINT",
            filter::MIN_POINT_MAG_LINEAR_MIP_POINT,
        ),
        (
            b"MIN_POINT_MAG_MIP_LINEAR",
            filter::MIN_POINT_MAG_MIP_LINEAR,
        ),
        (
            b"MIN_LINEAR_MAG_MIP_POINT",
            filter::MIN_LINEAR_MAG_MIP_POINT,
        ),
        (
            b"MIN_LINEAR_MAG_POINT_MIP_LINEAR",
            filter::MIN_LINEAR_MAG_POINT_MIP_LINEAR,
        ),
        (
            b"MIN_MAG_LINEAR_MIP_POINT",
            filter::MIN_MAG_LINEAR_MIP_POINT,
        ),
        // `strcmp` only: lower-case long names are not recognised.
        (b"min_mag_mip_point", filter::LINEAR),
        (b"min_mag_linear_mip_point", filter::LINEAR),
        (b"Point ", filter::LINEAR),
        (b"", filter::LINEAR),
        (b"Bogus", filter::LINEAR),
    ];
    for &(name, want) in filters {
        assert_eq!(
            sample_filter(name),
            want,
            "{}",
            String::from_utf8_lossy(name)
        );
    }
}

/// `get_address_mode` (`shader-param-names.c.h`): address names compare
/// case-insensitively (`Repeat`/`Wrap`, `None`/`Clamp`, ...) and the enum
/// matches `enum gs_address_mode`.
#[test]
fn address_mode_tables_match_shader_param_names() {
    use sp::*;
    assert_eq!(
        (
            address::CLAMP,
            address::WRAP,
            address::MIRROR,
            address::BORDER,
            address::MIRRORONCE,
        ),
        (0, 1, 2, 3, 4)
    );

    let modes: &[(&[u8], i32)] = &[
        (b"Wrap", address::WRAP),
        (b"wrap", address::WRAP),
        (b"Repeat", address::WRAP),
        (b"REPEAT", address::WRAP),
        (b"Clamp", address::CLAMP),
        (b"clamp", address::CLAMP),
        (b"None", address::CLAMP),
        (b"NONE", address::CLAMP),
        (b"Mirror", address::MIRROR),
        (b"MIRROR", address::MIRROR),
        (b"Border", address::BORDER),
        (b"border", address::BORDER),
        (b"MirrorOnce", address::MIRRORONCE),
        (b"mirroronce", address::MIRRORONCE),
        (b"Bogus", address::CLAMP),
        (b"", address::CLAMP),
    ];
    for &(name, want) in modes {
        assert_eq!(
            address_mode(name),
            want,
            "{}",
            String::from_utf8_lossy(name)
        );
    }
}

/// `shader_sampler_convert` (`shader-sampler-convert.c.h`): zeroes with
/// `max_anisotropy = 1`, then the six state names matched case-insensitively,
/// `MaxAnisotropy` in base 10 and `BorderColor` in base 16 after the
/// unconditional one-byte skip that drops the leading `#`.
#[test]
fn shader_sampler_convert_parses_states_like_the_c_helper() {
    use sp::*;
    let mut info = SamplerInfo {
        filter: 9,
        address_u: 9,
        address_v: 9,
        address_w: 9,
        max_anisotropy: 9,
        border_color: 9,
    };
    shader_sampler_convert(&[], &[], &mut info);
    assert_eq!(
        info,
        SamplerInfo {
            filter: 0,
            address_u: 0,
            address_v: 0,
            address_w: 0,
            max_anisotropy: 1,
            border_color: 0,
        }
    );

    let states: &[&[u8]] = &[
        b"filter",
        b"AddressU",
        b"ADDRESSV",
        b"addressw",
        b"maxanisotropy",
        b"BORDERCOLOR",
        b"UnknownState",
    ];
    let values: &[&[u8]] = &[
        b"MIN_MAG_LINEAR_MIP_POINT",
        b"Wrap",
        b"mirror",
        b"None",
        b"16",
        b"#ff0080ff",
        b"ignored",
    ];
    shader_sampler_convert(states, values, &mut info);
    assert_eq!(
        info,
        SamplerInfo {
            filter: filter::MIN_MAG_LINEAR_MIP_POINT,
            address_u: address::WRAP,
            address_v: address::MIRROR,
            address_w: address::CLAMP,
            max_anisotropy: 16,
            border_color: 0xff00_80ff,
        }
    );

    // `strtol(value, NULL, 10)`: a `0x` prefix stops the decimal parse at 0.
    shader_sampler_convert(&[b"MaxAnisotropy"], &[b"0x10"], &mut info);
    assert_eq!(info.max_anisotropy, 0);
    // `BorderColor` always drops the first byte, `#` or not.
    shader_sampler_convert(&[b"BorderColor"], &[b"xff00ff00"], &mut info);
    assert_eq!(info.border_color, 0xff00_ff00);
    // A state with no paired value reads as an empty string (`filter` falls
    // back to LINEAR, numbers to 0) rather than indexing out of bounds.
    shader_sampler_convert(&[b"Filter", b"MaxAnisotropy"], &[b"Point"], &mut info);
    assert_eq!((info.filter, info.max_anisotropy), (filter::POINT, 0));
    shader_sampler_convert(&[b"Filter"], &[], &mut info);
    assert_eq!((info.filter, info.max_anisotropy), (filter::LINEAR, 1));
}

/// `strtol` applies the sign once to the whole number, not per digit
/// (`shader-sampler-convert.c.h`): a negative `MaxAnisotropy` parses as a
/// negative `long`, and a negative `BorderColor` keeps its two's-complement
/// bits.
#[test]
fn strtol_radix_applies_negative_sign_once() {
    use sp::*;
    let mut info = SamplerInfo {
        filter: 0,
        address_u: 0,
        address_v: 0,
        address_w: 0,
        max_anisotropy: 0,
        border_color: 0,
    };
    shader_sampler_convert(&[b"MaxAnisotropy"], &[b"-12"], &mut info);
    assert_eq!(info.max_anisotropy, -12);
    // Base 10 stops at `-0x`: `strtol("  -0x10", NULL, 10)` parses `-0`.
    shader_sampler_convert(&[b"MaxAnisotropy"], &[b"  -0x10"], &mut info);
    assert_eq!(info.max_anisotropy, 0);
    // `BorderColor` drops the leading `#` then parses base 16: `-0x10` is -16.
    shader_sampler_convert(&[b"BorderColor"], &[b"#-0x10"], &mut info);
    assert_eq!(info.border_color, (-16i32) as u32);
    // A sign with no digits after it is `strtol`'s no-conversion case: 0.
    shader_sampler_convert(&[b"MaxAnisotropy"], &[b"-"], &mut info);
    assert_eq!(info.max_anisotropy, 0);
    shader_sampler_convert(&[b"MaxAnisotropy"], &[b"+16"], &mut info);
    assert_eq!(info.max_anisotropy, 16);
}

/// `ShaderProcessor::BuildString` (`d3d11-shaderprocessor.cpp.hpp:207-241`):
/// the GLSL-compile preamble, the eight token substitutions, verbatim copy
/// of every other token, and `texture_rect`'s rejection. `strref_cmp` is a
/// whole-token case-sensitive compare.
#[test]
fn build_string_rewrites_hlsl_tokens_like_shader_processor() {
    use sp::*;
    let preamble = b"static const bool obs_glsl_compile = false;\n\n";
    assert_eq!(build_string(&[]).unwrap(), preamble);

    let tokens: &[&[u8]] = &[
        b"uniform",
        b" ",
        b"float4x4",
        b" ",
        b"m",
        b";\n",
        b"float4",
        b" main",
        b"(",
        b"float4",
        b" pos : ",
        b"POSITION",
        b") : ",
        b"TARGET",
        b" {}\n",
    ];
    assert_eq!(
        build_string(tokens).unwrap(),
        b"static const bool obs_glsl_compile = false;\n\n\
          uniform float4x4 m;\n\
          float4 main(float4 pos : SV_Position) : SV_Target {}\n"
    );

    let rewrites: &[(&[u8], &[u8])] = &[
        (b"POSITION", b"SV_Position"),
        (b"TARGET", b"SV_Target"),
        (b"texture2d", b"Texture2D"),
        (b"texture3d", b"Texture3D"),
        (b"texture_cube", b"TextureCube"),
        (b"sampler_state", b"SamplerState"),
        (b"VERTEXID", b"SV_VertexID"),
        // Whole-token and case-sensitive, like `strref_cmp`.
        (b"POSITION0", b"POSITION0"),
        (b"target", b"target"),
        (b"Texture2D", b"Texture2D"),
        (b"SV_Position", b"SV_Position"),
        (b"", b""),
    ];
    for &(token, want) in rewrites {
        let mut expected = preamble.to_vec();
        expected.extend_from_slice(want);
        assert_eq!(
            build_string(&[token]).unwrap(),
            expected,
            "token {}",
            String::from_utf8_lossy(token)
        );
    }

    assert_eq!(
        build_string(&[b"texture_rect"]).unwrap_err(),
        c"texture_rect is not supported in D3D"
    );
    assert_eq!(
        build_string(&[b"Texture2D", b" ", b"texture_rect"]).unwrap_err(),
        c"texture_rect is not supported in D3D"
    );
}

/// `ShaderProcessor::BuildParams` + `AddParam`
/// (`d3d11-shaderprocessor.cpp.hpp:158-178`): only `uniform` variables other
/// than `sampler` become parameters; texture types take sequential texture
/// ids, everything else id 0.
#[test]
fn build_params_keeps_uniform_non_sampler_vars_and_numbers_textures() {
    use sp::*;
    let mut vars = vec![
        sp_var(b"float4x4", b"Transform", None, SHADER_VAR_UNIFORM),
        sp_var(b"texture2d", b"tex_a", None, SHADER_VAR_UNIFORM),
        sp_var(b"sampler", b"tex_a_sampler", None, SHADER_VAR_UNIFORM),
        sp_var(b"float4", b"in_pos", Some(b"POSITION"), SHADER_VAR_IN),
        sp_var(b"texture_cube", b"tex_b", None, SHADER_VAR_UNIFORM),
        sp_var(b"float4", b"Color", None, SHADER_VAR_UNIFORM),
        sp_var(b"bool", b"Enabled", None, SHADER_VAR_UNIFORM),
        sp_var(b"float4", b"corners", None, SHADER_VAR_UNIFORM),
        sp_var(b"float2", b"uv1", Some(b"TEXCOORD1"), SHADER_VAR_IN),
        sp_var(b"float", b"Scale", None, SHADER_VAR_CONST),
        sp_var(b"Texture2D", b"tex_c", None, SHADER_VAR_UNIFORM),
        sp_var(b"texture3d", b"tex_d", None, SHADER_VAR_UNIFORM),
    ];
    vars[0].default_value = vec![0x11, 0x22, 0x33];
    vars[6].default_value = vec![1, 0, 0, 0];
    vars[7].array_count = 4;

    let params = build_params(&vars);
    let summary: Vec<(&[u8], i32, u32, i32, usize)> = params
        .iter()
        .map(|p| {
            (
                p.name.as_slice(),
                p.param_type,
                p.texture_id,
                p.array_count,
                p.pos,
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            (&b"Transform"[..], param::MATRIX4X4, 0, 0, 0),
            (&b"tex_a"[..], param::TEXTURE, 0, 0, 0),
            (&b"tex_b"[..], param::TEXTURE, 1, 0, 0),
            (&b"Color"[..], param::VEC4, 0, 0, 0),
            (&b"Enabled"[..], param::BOOL, 0, 0, 0),
            (&b"corners"[..], param::VEC4, 0, 4, 0),
            (&b"tex_c"[..], param::UNKNOWN, 0, 0, 0),
            (&b"tex_d"[..], param::TEXTURE, 2, 0, 0),
        ]
    );
    assert_eq!(params[0].default_value, [0x11, 0x22, 0x33]);
    assert_eq!(params[4].default_value, [1, 0, 0, 0]);
    assert!(params[1].default_value.is_empty());
    assert!(params.iter().all(|p| p.pos == 0));
}

/// `BuildInputLayout` / `AddInputLayoutVar` / `GetSemanticInfo` / `SetSlot`
/// (`d3d11-shaderprocessor.cpp.hpp:30-148`): semantic splitting, the six
/// semantic names, the per-mapping format table, and the slot order
/// (`SV_Position`, `NORMAL`, `COLOR`, `TANGENT`, `TEXCOORD0..`).
#[test]
fn build_input_layout_maps_semantics_formats_and_slots() {
    use sp::*;
    let main_params = vec![
        sp_var(b"float4", b"col", Some(b"COLOR"), SHADER_VAR_IN),
        sp_var(b"float3", b"pos", Some(b"POSITION"), SHADER_VAR_IN),
        sp_var(b"float3", b"norm", Some(b"NORMAL"), SHADER_VAR_IN),
        sp_var(b"float3", b"tang", Some(b"TANGENT"), SHADER_VAR_IN),
        sp_var(b"float2", b"uv0", Some(b"TEXCOORD0"), SHADER_VAR_IN),
        sp_var(b"float4", b"uv1", Some(b"TEXCOORD1"), SHADER_VAR_IN),
        sp_var(b"uint", b"vid", Some(b"VERTEXID"), SHADER_VAR_IN),
        sp_var(b"float4", b"pos1", Some(b"POSITION1"), SHADER_VAR_IN),
    ];
    let layout = build_input_layout(Some(&main_params), &[]).unwrap();
    assert_eq!(
        sp_layout_summary(&layout),
        vec![
            // `COLOR` mapping: R8G8B8A8_UNORM; slot 2 (after position, normal).
            (c"COLOR", 0, DXGI_FORMAT_R8G8B8A8_UNORM, 2),
            (c"SV_Position", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 0),
            (c"NORMAL", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 1),
            (c"TANGENT", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 3),
            // `type[5]`: `float2` -> `'2'` (R32G32_FLOAT), `float4` -> `'4'`
            // (R32G32B32A32_FLOAT).
            (c"TEXCOORD", 0, DXGI_FORMAT_R32G32_FLOAT, 4),
            (c"TEXCOORD", 1, DXGI_FORMAT_R32G32B32A32_FLOAT, 5,),
            // `VERTEXID` is skipped entirely.
            // `POSITION1`: the format check is on the whole mapping, so a
            // suffixed position keeps format 0; its slot is never assigned.
            (c"SV_Position", 1, 0, 0),
        ]
    );
}

/// The `TEXCOORD` `type[5]` format switch and multi-digit semantic indices
/// (`d3d11-shaderprocessor.cpp.hpp:36-89`).
#[test]
fn build_input_layout_texcoord_format_switch_matches_type_byte_five() {
    use sp::*;
    let texcoord = vec![
        sp_var(b"float", b"a", Some(b"TEXCOORD0"), SHADER_VAR_IN),
        sp_var(b"float2", b"b", Some(b"TEXCOORD1"), SHADER_VAR_IN),
        sp_var(b"float3", b"c", Some(b"TEXCOORD2"), SHADER_VAR_IN),
        sp_var(b"float4", b"d", Some(b"TEXCOORD3"), SHADER_VAR_IN),
        sp_var(b"floatX", b"e", Some(b"TEXCOORD4"), SHADER_VAR_IN),
        sp_var(b"float2", b"f", Some(b"TEXCOORD12"), SHADER_VAR_IN),
    ];
    let layout = build_input_layout(Some(&texcoord), &[]).unwrap();
    assert_eq!(
        sp_layout_summary(&layout),
        vec![
            (c"TEXCOORD", 0, DXGI_FORMAT_R32_FLOAT, 0),
            (c"TEXCOORD", 1, DXGI_FORMAT_R32G32_FLOAT, 1),
            (c"TEXCOORD", 2, DXGI_FORMAT_R32G32B32A32_FLOAT, 2),
            (c"TEXCOORD", 3, DXGI_FORMAT_R32G32B32A32_FLOAT, 3),
            // `type[5] == 'X'` matches no switch arm: format stays 0.
            (c"TEXCOORD", 4, 0, 4),
            // Only consecutive indices get a slot: 5..=11 are absent, so
            // TEXCOORD12 is never reached by the slot loop.
            (c"TEXCOORD", 12, DXGI_FORMAT_R32G32_FLOAT, 0),
        ]
    );
}

/// Struct recursion, structs that do not match, and the two error paths of
/// `BuildInputLayout` (`d3d11-shaderprocessor.cpp.hpp:24-148`).
#[test]
fn build_input_layout_recurses_into_structs_and_reports_errors() {
    use sp::*;
    let structs = vec![ParsedStruct {
        name: b"vtx_in".to_vec(),
        vars: vec![
            sp_var(b"float4", b"pos", Some(b"POSITION"), SHADER_VAR_IN),
            sp_var(b"float4", b"col", Some(b"COLOR"), SHADER_VAR_IN),
            sp_var(b"float2", b"tex", None, SHADER_VAR_IN),
        ],
    }];
    let main_params = vec![
        sp_var(b"vtx_in", b"v", None, SHADER_VAR_IN),
        sp_var(b"float2", b"uv", Some(b"TEXCOORD0"), SHADER_VAR_IN),
        // No mapping and no struct of this type name: skipped.
        sp_var(b"float4", b"unused", None, SHADER_VAR_IN),
    ];
    let layout = build_input_layout(Some(&main_params), &structs).unwrap();
    assert_eq!(
        sp_layout_summary(&layout),
        vec![
            (c"SV_Position", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 0),
            (c"COLOR", 0, DXGI_FORMAT_R8G8B8A8_UNORM, 1),
            (c"TEXCOORD", 0, DXGI_FORMAT_R32G32_FLOAT, 2),
        ]
    );

    // No `main` function.
    assert_eq!(
        build_input_layout(None, &structs).unwrap_err(),
        ERR_FAILED_TO_FIND_MAIN
    );
    assert_eq!(
        ERR_FAILED_TO_FIND_MAIN.to_str().unwrap(),
        "Failed to find 'main' shader function"
    );
    // Unknown semantic name, and the case-sensitive name table.
    let bad = [sp_var(b"float3", b"b", Some(b"BINORMAL"), SHADER_VAR_IN)];
    assert_eq!(
        build_input_layout(Some(&bad), &[]).unwrap_err(),
        ERR_UNKNOWN_SEMANTIC_NAME
    );
    let lower = [sp_var(b"float3", b"p", Some(b"position"), SHADER_VAR_IN)];
    assert_eq!(
        build_input_layout(Some(&lower), &[]).unwrap_err(),
        ERR_UNKNOWN_SEMANTIC_NAME
    );
}

/// C's `BuildInputLayoutFromVars` recurses into struct members with no
/// visited set or depth cap, so `struct S { S x; };` overflows the stack;
/// the port rejects a cycle or an over-deep chain through the input-layout
/// error path (`d3d11-shaderprocessor.cpp.hpp:56-148`).
#[test]
fn build_input_layout_rejects_recursive_structs() {
    use sp::*;
    // Direct self-reference: `struct S { S x; };`.
    let direct = vec![ParsedStruct {
        name: b"S".to_vec(),
        vars: vec![sp_var(b"S", b"x", None, SHADER_VAR_IN)],
    }];
    let direct_params = [sp_var(b"S", b"s", None, SHADER_VAR_IN)];
    assert_eq!(
        build_input_layout(Some(&direct_params), &direct).unwrap_err(),
        ERR_FAILED_CREATE_INPUT_LAYOUT
    );
    assert_eq!(
        ERR_FAILED_CREATE_INPUT_LAYOUT.to_str().unwrap(),
        "Failed to create input layout"
    );

    // Indirect cycle: A -> B -> A.
    let indirect = vec![
        ParsedStruct {
            name: b"A".to_vec(),
            vars: vec![sp_var(b"B", b"b", None, SHADER_VAR_IN)],
        },
        ParsedStruct {
            name: b"B".to_vec(),
            vars: vec![sp_var(b"A", b"a", None, SHADER_VAR_IN)],
        },
    ];
    let cycle_params = [sp_var(b"A", b"a", None, SHADER_VAR_IN)];
    assert_eq!(
        build_input_layout(Some(&cycle_params), &indirect).unwrap_err(),
        ERR_FAILED_CREATE_INPUT_LAYOUT
    );

    // An acyclic chain deeper than the nesting cap is rejected, not
    // overflowed.
    let deep: Vec<ParsedStruct> = (0..80)
        .map(|i| ParsedStruct {
            name: format!("S{i}").into_bytes(),
            vars: vec![sp_var(
                format!("S{}", i + 1).as_bytes(),
                b"x",
                None,
                SHADER_VAR_IN,
            )],
        })
        .collect();
    let deep_params = [sp_var(b"S0", b"s", None, SHADER_VAR_IN)];
    assert_eq!(
        build_input_layout(Some(&deep_params), &deep).unwrap_err(),
        ERR_FAILED_CREATE_INPUT_LAYOUT
    );
}

/// Acyclic struct nesting and sibling reuse are not cycles and still build
/// the same input elements the C recursion produces.
#[test]
fn build_input_layout_accepts_acyclic_nesting_and_reuse() {
    use sp::*;

    // Acyclic nesting (A inside B) is still accepted.
    let nested = vec![
        ParsedStruct {
            name: b"A".to_vec(),
            vars: vec![sp_var(b"float4", b"p", Some(b"POSITION"), SHADER_VAR_IN)],
        },
        ParsedStruct {
            name: b"B".to_vec(),
            vars: vec![
                sp_var(b"A", b"a", None, SHADER_VAR_IN),
                sp_var(b"float2", b"t", Some(b"TEXCOORD0"), SHADER_VAR_IN),
            ],
        },
    ];
    let nested_params = [sp_var(b"B", b"b", None, SHADER_VAR_IN)];
    let layout = build_input_layout(Some(&nested_params), &nested).unwrap();
    assert_eq!(
        sp_layout_summary(&layout),
        vec![
            (c"SV_Position", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 0),
            (c"TEXCOORD", 0, DXGI_FORMAT_R32G32_FLOAT, 1),
        ]
    );

    // Reusing the same struct at two sibling positions is not a cycle.
    let reused = vec![ParsedStruct {
        name: b"pair".to_vec(),
        vars: vec![
            sp_var(b"float4", b"p", Some(b"POSITION"), SHADER_VAR_IN),
            sp_var(b"float2", b"t", Some(b"TEXCOORD0"), SHADER_VAR_IN),
        ],
    }];
    let reuse_params = [
        sp_var(b"pair", b"a", None, SHADER_VAR_IN),
        sp_var(b"pair", b"b", None, SHADER_VAR_IN),
    ];
    let layout = build_input_layout(Some(&reuse_params), &reused).unwrap();
    let names: Vec<(&str, u32)> = layout
        .iter()
        .map(|e| (e.semantic_name.to_str().unwrap(), e.semantic_index))
        .collect();
    assert_eq!(
        names,
        vec![
            ("SV_Position", 0),
            ("TEXCOORD", 0),
            ("SV_Position", 0),
            ("TEXCOORD", 0),
        ]
    );
}

/// `gs_vertex_shader::GetBuffersExpected` and `NumBuffersExpected`
/// (`d3d11-shader.cpp.hpp:37-54`, `d3d11-subsystem.hpp:767-777`).
#[test]
fn get_buffers_expected_counts_layout_semantics() {
    use sp::*;
    let element = |name: &'static std::ffi::CStr, index: u32| InputElement {
        semantic_name: name,
        semantic_index: index,
        format: 0,
        input_slot: 0,
    };
    let none = get_buffers_expected(&[]);
    assert_eq!(
        none,
        BuffersExpected {
            has_normals: false,
            has_colors: false,
            has_tangents: false,
            n_tex_units: 0,
        }
    );
    assert_eq!(num_buffers_expected(&none), 1);

    let layout = [
        element(c"SV_Position", 0),
        element(c"TEXCOORD", 0),
        element(c"NORMAL", 0),
        element(c"COLOR", 0),
        element(c"TANGENT", 0),
        element(c"TEXCOORD", 1),
        element(c"TEXCOORD", 2),
        element(c"VERTEXID", 0),
    ];
    let expected = get_buffers_expected(&layout);
    assert_eq!(
        expected,
        BuffersExpected {
            has_normals: true,
            has_colors: true,
            has_tangents: true,
            n_tex_units: 3,
        }
    );
    assert_eq!(num_buffers_expected(&expected), 1 + 3 + 3);

    // Each `TEXCOORD` element counts one unit, independent of its index.
    let dup = [element(c"TEXCOORD", 5), element(c"TEXCOORD", 5)];
    let expected = get_buffers_expected(&dup);
    assert_eq!(
        (expected.n_tex_units, num_buffers_expected(&expected)),
        (2, 3)
    );
}

/// `build_constant_buffer_layout` (`d3d11-shader.cpp.hpp:140-218`): the
/// per-type register sizes, the "start a new register only when it does not
/// fit" alignment rule, array scaling, and the skipped non-constant types.
#[test]
fn build_constant_buffer_layout_aligns_registers_like_cpp() {
    use sp::*;
    let sizes: &[(i32, usize)] = &[
        (param::BOOL, 4),
        (param::INT, 4),
        (param::FLOAT, 4),
        (param::INT2, 8),
        (param::VEC2, 8),
        (param::INT3, 12),
        (param::VEC3, 12),
        (param::INT4, 16),
        (param::VEC4, 16),
        (param::MATRIX4X4, 64),
    ];
    for &(param_type, want) in sizes {
        let mut params = [sp_uniform(b"p", param_type)];
        assert_eq!(build_constant_buffer_layout(&mut params), Ok(want));
        assert_eq!(params[0].pos, 0);
    }
    for param_type in [param::TEXTURE, param::STRING, param::UNKNOWN] {
        let mut params = [sp_uniform(b"skip", param_type)];
        assert_eq!(build_constant_buffer_layout(&mut params), Ok(0));
        assert_eq!(params[0].pos, 0);
    }

    let mut params = vec![
        sp_uniform(b"a", param::VEC3),
        sp_uniform(b"b", param::FLOAT),
        sp_uniform(b"c", param::VEC2),
        sp_uniform(b"d", param::VEC3),
        sp_uniform(b"e", param::MATRIX4X4),
        sp_uniform(b"t", param::TEXTURE),
        sp_uniform(b"s", param::STRING),
        sp_uniform(b"u", param::UNKNOWN),
        sp_uniform(b"arr", param::INT),
        sp_uniform(b"flag", param::BOOL),
    ];
    params[8].array_count = 3;
    let constant_size = build_constant_buffer_layout(&mut params).unwrap();
    let positions: Vec<usize> = params.iter().map(|p| p.pos).collect();
    assert_eq!(
        positions,
        vec![0, 12, 16, 32, 48, 0, 0, 0, 112, 124],
        "float3+float share a register; float2+float3 do not; skipped types keep pos 0"
    );
    assert_eq!(constant_size, 128);

    // A negative `arrayCount` sign-extends to a huge `size_t` in C and wraps
    // through the multiply; the checked multiply rejects it instead.
    let mut negative = [sp_uniform(b"neg", param::FLOAT)];
    negative[0].array_count = -2;
    assert_eq!(
        build_constant_buffer_layout(&mut negative).unwrap_err(),
        ERR_FAILED_CREATE_CONSTANT_BUFFER
    );
    assert_eq!(negative[0].pos, 0);
}

/// The D3D11 constant-buffer limit (`D3D11_REQ_CONSTANT_BUFFER_ELEMENT_COUNT`
/// times 16 = 65536 bytes) and the checked layout arithmetic: the oracle's
/// wrapping `size_t` math lets `ByteWidth` truncate while the upload copies
/// the untruncated length (`d3d11-shader.cpp.hpp:148-193`).
#[test]
fn build_constant_buffer_layout_enforces_d3d11_size_limit() {
    use sp::*;
    assert_eq!(MAX_CONSTANT_BUFFER_BYTE_WIDTH, 65536);

    // Exactly 65536 bytes (4096 float4 registers) is accepted and fills the
    // buffer.
    let mut fits = [sp_uniform(b"a", param::VEC4)];
    fits[0].array_count = 4096;
    assert_eq!(build_constant_buffer_layout(&mut fits), Ok(65536));
    assert_eq!(constant_buffer_byte_width(65536), Some(65536));

    // One float4 register more is rejected: 65536 + 4 bytes, and 65537
    // rounds up to 65552 > 65536.
    let mut over = [
        sp_uniform(b"a", param::VEC4),
        sp_uniform(b"b", param::FLOAT),
    ];
    over[0].array_count = 4096;
    assert_eq!(
        build_constant_buffer_layout(&mut over).unwrap_err(),
        ERR_FAILED_CREATE_CONSTANT_BUFFER
    );
    assert_eq!(constant_buffer_byte_width(65537), None);

    // The audit trigger: `uniform float4 a[268435457]; uniform float b;`
    // gives `constantSize = 0x1_0000_0014` in C, whose `ByteWidth` truncates
    // to 0x20 while the upload copies 4 GiB into the 32-byte mapping.
    let mut trigger = [
        sp_uniform(b"a", param::VEC4),
        sp_uniform(b"b", param::FLOAT),
    ];
    trigger[0].array_count = 268_435_457;
    assert_eq!(
        build_constant_buffer_layout(&mut trigger).unwrap_err(),
        ERR_FAILED_CREATE_CONSTANT_BUFFER
    );
    assert_eq!(constant_buffer_byte_width(0x1_0000_0014), None);

    // The largest possible `arrayCount` for a 64-byte matrix still exceeds
    // the limit and is rejected rather than wrapping `ByteWidth`.
    let mut huge = [sp_uniform(b"m", param::MATRIX4X4)];
    huge[0].array_count = i32::MAX;
    assert_eq!(
        build_constant_buffer_layout(&mut huge).unwrap_err(),
        ERR_FAILED_CREATE_CONSTANT_BUFFER
    );
    assert_eq!(huge[0].pos, 0);

    // `constant_buffer_byte_width` rejects widths whose rounded size does
    // not fit in a `UINT` or wraps the 32-bit mask, and rounds up to 16.
    assert_eq!(constant_buffer_byte_width(65521), Some(65536));
    assert_eq!(constant_buffer_byte_width(usize::MAX), None);
    assert_eq!(constant_buffer_byte_width(0xFFFF_FFF1), None);
    assert_eq!(constant_buffer_byte_width(0x1_0000_0000), None);
}

/// `bd.ByteWidth = (constantSize + 15) & 0xFFFFFFF0`
/// (`d3d11-shader.cpp.hpp:172`).
#[test]
fn constant_buffer_byte_width_rounds_up_to_16_bytes() {
    use sp::*;
    assert_eq!(constant_buffer_byte_width(0), Some(0));
    assert_eq!(constant_buffer_byte_width(1), Some(16));
    assert_eq!(constant_buffer_byte_width(16), Some(16));
    assert_eq!(constant_buffer_byte_width(17), Some(32));
    assert_eq!(constant_buffer_byte_width(65), Some(80));
    assert_eq!(constant_buffer_byte_width(128), Some(128));
}

/// `ShaderConstantPack`'s defaults and individual operations
/// (`d3d11-constant-pack.hpp:13-97`): `dirty = true`, `uploaded = false`,
/// zero-padded `put`, `reset` clearing while keeping capacity, and the
/// `mark_uploaded` / `invalidate` state transitions.
#[test]
fn constant_pack_defaults_put_and_mark_uploaded_match_cpp() {
    use sp::*;
    let mut pack = ShaderConstantPack::default();
    assert!(pack.dirty);
    assert!(!pack.uploaded);
    assert!(pack.data.is_empty());
    assert!(pack.last_uploaded.is_empty());
    assert!(!pack.can_skip_pack(0));
    assert!(!pack.needs_upload());

    pack.reserve(32);
    assert!(pack.data.capacity() >= 32);
    assert!(pack.last_uploaded.capacity() >= 32);
    pack.reset(32);
    assert!(pack.data.is_empty());
    pack.put(0, &[1, 2, 3, 4]);
    pack.put(16, &[7; 16]);
    assert_eq!(pack.data.len(), 32);
    assert_eq!(&pack.data[..4], &[1, 2, 3, 4]);
    assert!(pack.data[4..16].iter().all(|&b| b == 0));
    assert!(pack.data[16..].iter().all(|&b| b == 7));
    // `put` appends at the current end when `pos` is not beyond it.
    pack.put(0, &[9]);
    assert_eq!(&pack.data[32..], &[9]);
    assert_eq!(pack.data.len(), 33);

    // First upload: the bytes differ from the empty last upload.
    assert!(pack.needs_upload());
    pack.mark_uploaded();
    assert!(pack.uploaded);
    assert!(!pack.dirty);
    assert_eq!(pack.last_uploaded, pack.data);
    assert!(!pack.needs_upload());
    assert!(!pack.can_skip_pack(32));
    assert!(pack.can_skip_pack(33));

    // `can_skip_pack` trusts the flags alone: mutating `data` in place is
    // invisible until the setter calls `mark_dirty`.
    pack.data[0] = 5;
    assert!(pack.can_skip_pack(33));
    pack.mark_dirty();
    assert!(!pack.can_skip_pack(33));
    assert!(pack.needs_upload());
    // `needs_upload` compares the bytes: reverting to the uploaded value
    // clears it even while `dirty` stays set.
    pack.data[0] = 1;
    assert!(!pack.needs_upload());

    // Invalidate drops the uploaded snapshot, forcing a re-upload.
    pack.mark_uploaded();
    pack.invalidate();
    assert!(pack.dirty);
    assert!(!pack.uploaded);
    assert!(pack.last_uploaded.is_empty());
    assert!(!pack.can_skip_pack(33));
    assert!(pack.needs_upload());

    // An empty pack never uploads; mark_uploaded clears the snapshot.
    let mut empty = ShaderConstantPack::default();
    empty.mark_uploaded();
    assert!(!empty.needs_upload());
    assert!(empty.can_skip_pack(0));
    assert!(empty.last_uploaded.is_empty());
}

/// cmocka `test_packs_with_padding` and `test_repeat_draw_does_not_allocate`
/// (`test/cmocka/test_d3d11_constant_pack.cpp:47-84`).
#[test]
fn constant_pack_packs_with_padding_and_reuses_capacity() {
    use sp::*;
    let mut pack = ShaderConstantPack::default();
    let a = [1u8, 2, 3, 4];
    let b = [7u8; 16];
    let frame = |pack: &mut ShaderConstantPack| {
        pack.reset(32);
        pack.put(0, &a);
        pack.put(16, &b);
    };
    frame(&mut pack);
    assert_eq!(pack.data.len(), 32);
    assert_eq!(&pack.data[..4], &a);
    assert!(pack.data[4..16].iter().all(|&byte| byte == 0));
    assert!(pack.data[16..].iter().all(|&byte| byte == 7));

    let capacity = pack.data.capacity();
    let pointer = pack.data.as_ptr();
    for _ in 0..100 {
        frame(&mut pack);
    }
    assert_eq!(pack.data.len(), 32);
    assert_eq!(pack.data.capacity(), capacity);
    assert_eq!(pack.data.as_ptr(), pointer);
    assert_eq!(pack.data[16], 7);
}

/// cmocka `test_constant_pack_dirty_skip_on_unchanged_draws`
/// (`test/cmocka/test_d3d11_upload_and_pipeline_state.cpp:56-83`).
#[test]
fn constant_pack_dirty_skip_on_unchanged_draws() {
    use sp::*;
    let mut pack = ShaderConstantPack::default();
    pack.reserve(32);
    let a = [1u8, 2, 3, 4];
    let b = [7u8; 16];
    let mut probe = UploadProbe::default();
    let data_pointer = pack.data.as_ptr();
    let data_capacity = pack.data.capacity();
    let last_capacity = pack.last_uploaded.capacity();

    probe.run(&mut pack, 32, &a, &b, true);
    assert_eq!((probe.pack_calls, probe.map_uploads), (1, 1));

    for _ in 0..100 {
        probe.run(&mut pack, 32, &a, &b, true);
    }
    assert_eq!((probe.pack_calls, probe.map_uploads), (1, 1));
    assert_eq!(pack.data.capacity(), data_capacity);
    assert_eq!(pack.last_uploaded.capacity(), last_capacity);
    assert_eq!(pack.data.as_ptr(), data_pointer);
}

/// cmocka `test_constant_pack_reuploads_on_change_and_skips_revert_to_uploaded`
/// (`test/cmocka/test_d3d11_upload_and_pipeline_state.cpp:85-119`).
#[test]
fn constant_pack_reuploads_on_change_and_skips_revert_to_uploaded() {
    let mut pack = sp::ShaderConstantPack::default();
    pack.reserve(32);
    let mut a = [1u8, 2, 3, 4];
    let b = [7u8; 16];
    let mut probe = UploadProbe::default();

    probe.run(&mut pack, 32, &a, &b, true);
    assert_eq!((probe.pack_calls, probe.map_uploads), (1, 1));

    // A real value change costs one pack and one Map/Unmap.
    a[0] = 9;
    pack.mark_dirty();
    probe.run(&mut pack, 32, &a, &b, true);
    assert_eq!((probe.pack_calls, probe.map_uploads), (2, 2));
    assert_eq!(pack.data[0], 9);

    // A -> B -> A before the draw repacks once to verify, then skips the Map.
    a[0] = 42;
    pack.mark_dirty();
    a[0] = 9;
    pack.mark_dirty();
    probe.run(&mut pack, 32, &a, &b, true);
    assert_eq!((probe.pack_calls, probe.map_uploads), (3, 2));

    // The next unchanged draw skips packing again.
    probe.run(&mut pack, 32, &a, &b, true);
    assert_eq!((probe.pack_calls, probe.map_uploads), (3, 2));
}

/// cmocka `test_constant_pack_rebuild_and_failed_map_invalidation`
/// (`test/cmocka/test_d3d11_upload_and_pipeline_state.cpp:121-150`).
#[test]
fn constant_pack_rebuild_and_failed_map_invalidation() {
    let mut pack = sp::ShaderConstantPack::default();
    pack.reserve(32);
    let mut a = [5u8, 6, 7, 8];
    let b = [3u8; 16];
    let mut probe = UploadProbe::default();

    probe.run(&mut pack, 32, &a, &b, true);
    assert_eq!(probe.map_uploads, 1);

    // Device loss / Rebuild forces an upload of identical bytes.
    pack.invalidate();
    assert!(!pack.can_skip_pack(32));
    probe.run(&mut pack, 32, &a, &b, true);
    assert_eq!((probe.pack_calls, probe.map_uploads), (2, 2));

    // A failed Map leaves dirty set so the next draw retries the upload.
    a[1] = 99;
    pack.mark_dirty();
    probe.run(&mut pack, 32, &a, &b, false);
    assert_eq!(probe.map_uploads, 3);
    assert!(!pack.can_skip_pack(32));

    probe.run(&mut pack, 32, &a, &b, true);
    assert_eq!(probe.map_uploads, 4);
    assert!(pack.can_skip_pack(32));
}

/// cmocka `test_constant_pack_zero_size_shader_never_maps`
/// (`test/cmocka/test_d3d11_upload_and_pipeline_state.cpp:152-169`).
#[test]
fn constant_pack_zero_size_shader_never_maps() {
    let mut pack = sp::ShaderConstantPack::default();
    pack.reserve(0);
    let mut probe = UploadProbe::default();
    probe.run(&mut pack, 0, &[], &[], true);
    assert_eq!((probe.pack_calls, probe.map_uploads), (1, 0));
    for _ in 0..20 {
        probe.run(&mut pack, 0, &[], &[], true);
    }
    assert_eq!((probe.pack_calls, probe.map_uploads), (1, 0));
}

/// `shader_setval_inline` and `gs_shader_set_default`
/// (`d3d11-shader.cpp.hpp:513-532, 587-592`): resizing, byte comparison,
/// `changed` and the constant pack's `dirty` flag.
#[test]
fn param_set_val_inline_tracks_changes_and_pack_dirty() {
    use sp::*;
    let mut pack = ShaderConstantPack::default();
    let mut param = sp_bound_param(b"Color", param::VEC4, 0);
    let red = sp_f32_bytes(&[1.0, 0.0, 0.0, 1.0]);
    let blue = sp_f32_bytes(&[0.0, 0.0, 1.0, 1.0]);

    // A first value of a new size marks changed and dirties the pack.
    set_val_inline(&mut param, Some(&red), 16, &mut pack);
    assert_eq!(param.cur_value, red);
    assert!(param.changed);
    assert!(pack.dirty);

    // The same bytes at the same size are a no-op.
    param.changed = false;
    pack.dirty = false;
    set_val_inline(&mut param, Some(&red), 16, &mut pack);
    assert!(!param.changed);
    assert!(!pack.dirty);

    // Different bytes mark both again.
    set_val_inline(&mut param, Some(&blue), 16, &mut pack);
    assert_eq!(param.cur_value, blue);
    assert!(param.changed);
    assert!(pack.dirty);

    // A size change resizes and counts as a change even when the retained
    // bytes match the new value.
    param.changed = false;
    pack.dirty = false;
    set_val_inline(&mut param, Some(&[1, 2, 3, 4, 5]), 5, &mut pack);
    assert_eq!(param.cur_value, [1, 2, 3, 4, 5]);
    assert!(param.changed);
    assert!(pack.dirty);
    param.changed = false;
    pack.dirty = false;
    set_val_inline(&mut param, Some(&[1, 2, 3]), 3, &mut pack);
    assert_eq!(param.cur_value, [1, 2, 3]);
    assert!(param.changed);
    assert!(pack.dirty);

    // NULL with size > 0 is a no-op (C would dereference NULL); NULL with
    // size 0 clears the value and marks both.
    param.changed = false;
    pack.dirty = false;
    set_val_inline(&mut param, None, 4, &mut pack);
    assert_eq!(param.cur_value, [1, 2, 3]);
    assert!(!param.changed);
    assert!(!pack.dirty);
    set_val_inline(&mut param, None, 0, &mut pack);
    assert!(param.cur_value.is_empty());
    assert!(param.changed);
    assert!(pack.dirty);
    // Clearing an already-empty value is a no-op.
    param.changed = false;
    pack.dirty = false;
    set_val_inline(&mut param, None, 0, &mut pack);
    assert!(!param.changed);
    assert!(!pack.dirty);
    // A slice shorter than `size` is a no-op (safe deviation; C reads past
    // the caller's buffer).
    set_val_inline(&mut param, Some(&[1, 2]), 4, &mut pack);
    assert!(param.cur_value.is_empty());
    assert!(!param.changed);
    assert!(!pack.dirty);
}

/// `shader_setval_inline`'s dirty condition (`d3d11-shader.cpp.hpp:513-532`):
/// only a non-texture parameter with a bound shader marks the constant pack
/// dirty; a detached parameter still records `changed`.
#[test]
fn set_val_inline_only_dirties_non_texture_bound_params() {
    use sp::*;
    let mut pack = ShaderConstantPack::default();
    pack.mark_uploaded();
    let mut detached = sp_bound_param(b"Detached", param::FLOAT, 0);
    detached.has_shader = false;
    set_val_inline(&mut detached, Some(&1.0f32.to_ne_bytes()), 4, &mut pack);
    assert!(detached.changed);
    assert_eq!(detached.cur_value, 1.0f32.to_ne_bytes());
    assert!(!pack.dirty);

    let mut texture = sp_bound_param(b"tex", param::TEXTURE, 0);
    set_val_inline(&mut texture, Some(&[0u8; 8]), 8, &mut pack);
    assert!(texture.changed);
    assert!(!pack.dirty);
    // Clearing a texture value is also not a constant-buffer change.
    set_val_inline(&mut texture, None, 0, &mut pack);
    assert!(texture.cur_value.is_empty());
    assert!(!pack.dirty);
}

/// `gs_shader_set_default` and the tail of `BuildConstantBuffer`
/// (`d3d11-shader.cpp.hpp:184-192, 587-592`): defaults are applied through
/// the inline setter, an empty default is ignored, and binding invalidates
/// the pack and marks every parameter as owned by the shader.
#[test]
fn param_set_default_and_bind_params_to_shader_match_cpp() {
    use sp::*;
    let mut inits = [
        sp_uniform(b"Enabled", param::BOOL),
        sp_uniform(b"Fader", param::FLOAT),
        sp_uniform(b"Texture", param::TEXTURE),
    ];
    inits[0].default_value = vec![1, 0, 0, 0];
    inits[1].default_value = 1.0f32.to_ne_bytes().to_vec();
    let mut params: Vec<ParamValue> = inits.iter().map(ParamValue::from_init).collect();
    assert!(
        params
            .iter()
            .all(|p| !p.has_shader && p.cur_value.is_empty())
    );

    // A pack that looks uploaded is invalidated by the bind, and both
    // parsed defaults are stored through `set_val_inline`.
    let mut pack = ShaderConstantPack::default();
    pack.mark_uploaded();
    bind_params_to_shader(&mut params, &mut pack);
    assert!(params.iter().all(|p| p.has_shader));
    assert_eq!(params[0].cur_value, [1, 0, 0, 0]);
    assert_eq!(params[1].cur_value, 1.0f32.to_ne_bytes());
    assert!(params[2].cur_value.is_empty());
    assert!(pack.dirty);
    assert!(!pack.uploaded);
    assert!(pack.last_uploaded.is_empty());

    // A texture default is stored but never dirties the pack.
    let mut texture_init = sp_uniform(b"tex", param::TEXTURE);
    texture_init.default_value = vec![0u8; 16];
    let mut texture = ParamValue::from_init(&texture_init);
    let mut clean = ShaderConstantPack::default();
    clean.mark_uploaded();
    set_default(&mut texture, &mut clean);
    assert_eq!(texture.cur_value.len(), 16);
    assert!(texture.changed);
    assert!(!clean.dirty);

    // An empty default (unset) leaves the parameter and the pack alone.
    let mut bare = ParamValue::from_init(&sp_uniform(b"Bare", param::FLOAT));
    bare.has_shader = true;
    let mut fresh = ShaderConstantPack::default();
    set_default(&mut bare, &mut fresh);
    assert!(bare.cur_value.is_empty());
    assert!(!bare.changed);
    assert!(fresh.dirty);
    assert!(!fresh.uploaded);
}

/// The typed setters' value layouts (`d3d11-shader.cpp.hpp:534-585`): bool
/// as a 4-byte `int`, `vec3` as `sizeof(float) * 3` = 12 bytes, `matrix3`
/// widened to a 64-byte `matrix4` with `t.w = 1.0`, a 64-byte `matrix4`, and
/// the 16-byte `gs_shader_texture` (`tex` + `srgb`) that
/// `gs_shader_set_texture` stores and `UpdateTextureParam` decodes.
#[test]
fn param_value_setter_sizes_match_the_oracle() {
    use sp::*;
    let mut pack = ShaderConstantPack::default();

    // bool: 4-byte int-sized BOOL, like `gs_shader_set_bool`.
    let mut bool_param = sp_bound_param(b"Enabled", param::BOOL, 0);
    set_val_inline(&mut bool_param, Some(&1i32.to_ne_bytes()), 4, &mut pack);
    assert_eq!(bool_param.cur_value, 1i32.to_ne_bytes());

    // vec3: the setter writes 12 bytes (x, y, z).
    let mut vec3_param = sp_bound_param(b"Normal", param::VEC3, 0);
    let xyz = sp_f32_bytes(&[1.0, 2.0, 3.0]);
    set_val_inline(&mut vec3_param, Some(&xyz), 12, &mut pack);
    assert_eq!(vec3_param.cur_value.len(), 12);
    assert_eq!(vec3_param.cur_value, xyz);

    // matrix3: `gs_shader_set_matrix3` passes a 64-byte matrix4 built by
    // `matrix4_from_matrix3`, so `t.w` reads 1.0.
    let mut matrix3_param = sp_bound_param(b"Rotate", param::MATRIX4X4, 0);
    let rows: [f32; 16] = std::array::from_fn(|i| i as f32);
    let matrix4 = matrix4_from_matrix3(&rows);
    assert_eq!(matrix4[15], 1.0);
    assert_eq!(&matrix4[..15], &rows[..15]);
    set_val_inline(
        &mut matrix3_param,
        Some(&sp_f32_bytes(&matrix4)),
        64,
        &mut pack,
    );
    assert_eq!(matrix3_param.cur_value.len(), 64);
    assert_eq!(&matrix3_param.cur_value[60..64], &1.0f32.to_ne_bytes());

    // matrix4: 64 bytes copied verbatim.
    let mut matrix4_param = sp_bound_param(b"Transform", param::MATRIX4X4, 8);
    let source: [f32; 16] = std::array::from_fn(|i| i as f32 * 0.5 - 3.0);
    let source_bytes = sp_f32_bytes(&source);
    set_val_inline(&mut matrix4_param, Some(&source_bytes), 64, &mut pack);
    assert_eq!(matrix4_param.cur_value, source_bytes);

    // Texture: a bare pointer is 8 bytes, which `decode_texture_param`
    // ignores; the setter's 16-byte `gs_shader_texture` decodes (#8023).
    let mut tpack = ShaderConstantPack::default();
    tpack.mark_uploaded();
    let mut texture = sp_bound_param(b"tex", param::TEXTURE, 0);
    let pointer_bytes = 0x1234_5678usize.to_ne_bytes();
    set_val_inline(
        &mut texture,
        Some(&pointer_bytes),
        std::mem::size_of::<usize>(),
        &mut tpack,
    );
    assert_eq!(texture.cur_value.len(), 8);
    assert_eq!(decode_texture_param(&texture.cur_value), None);
    let set = encode_texture_param(0x1234_5678);
    set_val_inline(&mut texture, Some(&set), set.len(), &mut tpack);
    assert_eq!(
        decode_texture_param(&texture.cur_value),
        Some(TextureParamValue {
            tex: 0x1234_5678,
            srgb: false,
        })
    );
    let mut full = [0u8; 16];
    full[..8].copy_from_slice(&0xdead_beef_cafe_1234usize.to_ne_bytes());
    full[8] = 1;
    full[9..].fill(0xAA);
    set_val_inline(&mut texture, Some(&full), 16, &mut tpack);
    assert_eq!(
        decode_texture_param(&texture.cur_value),
        Some(TextureParamValue {
            tex: 0xdead_beef_cafe_1234,
            srgb: true,
        })
    );
    assert!(
        !tpack.dirty,
        "texture parameters never dirty the constant pack"
    );
}

/// `matrix4_from_matrix3`, `matrix4_transpose`, `matrix4_mul` and
/// `UpdateViewProjMatrix`'s Z negation (`matrix4.c.h:20-27, 57-82`,
/// `d3d11-subsystem.cpp.hpp:864-881`).
#[test]
fn matrix4_helpers_match_matrix4_c_h() {
    use sp::*;
    let m3: [f32; 16] = std::array::from_fn(|i| (i + 1) as f32);
    let widened = matrix4_from_matrix3(&m3);
    assert_eq!(&widened[..15], &m3[..15]);
    assert_eq!(widened[15], 1.0);

    let identity: [f32; 16] = [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    let m: [f32; 16] = std::array::from_fn(|i| (i * 3) as f32 - 7.0);
    assert_eq!(matrix4_mul(&identity, &m), m);
    assert_eq!(matrix4_mul(&m, &identity), m);
    assert_eq!(matrix4_transpose(&matrix4_transpose(&m)), m);
    let transposed = matrix4_transpose(&m);
    assert_eq!(transposed[1], m[4]);
    assert_eq!(transposed[4], m[1]);

    // Row-vector convention: two translations compose by addition, and a
    // general product matches the row-by-column dot product.
    let mut translate_a = identity;
    translate_a[12] = 1.0;
    translate_a[13] = 2.0;
    translate_a[14] = 3.0;
    let mut translate_b = identity;
    translate_b[12] = 10.0;
    translate_b[13] = 20.0;
    translate_b[14] = 30.0;
    let product = matrix4_mul(&translate_a, &translate_b);
    assert_eq!(&product[12..16], &[11.0, 22.0, 33.0, 1.0]);
    assert_eq!(&product[..12], &identity[..12]);

    let mut view: [f32; 16] = std::array::from_fn(|i| (i + 1) as f32);
    negate_view_matrix_z(&mut view);
    assert_eq!(view[2], -3.0);
    assert_eq!(view[6], -7.0);
    assert_eq!(view[10], -11.0);
    assert_eq!(view[14], -15.0);
    for index in [0, 1, 3, 4, 5, 7, 8, 9, 11, 12, 13, 15] {
        assert_eq!(view[index], (index + 1) as f32);
    }
}

/// The `[f32; 16]` <-> `matrix4` conversion around the host `gs_matrix_get`
/// (`d3d11-subsystem.cpp.hpp:864-880`,
/// `rust/obs-graphics/src/ffi/matrix_entrypoints.rs`): the host writes an
/// aligned `matrix4` only when it has a current matrix and leaves the buffer
/// untouched otherwise, so starting from the stored view matrix reproduces
/// C's in-place re-negation.
#[test]
fn view_matrix_conversion_round_trips_through_aligned_matrix4() {
    use sp::*;
    let floats: [f32; 16] = std::array::from_fn(|i| (i as f32) * 1.5 - 7.25);
    let mut aligned = matrix4_from_floats(&floats);
    assert_eq!(std::mem::align_of_val(&aligned), 16);
    assert_eq!(std::mem::size_of_val(&aligned), 64);
    assert_eq!(matrix4_to_floats(&aligned), floats);
    // The pointer handed to `gs_matrix_get` is aligned for `ptr::write`.
    assert_eq!((&mut aligned as *mut matrix4).align_offset(16), 0);

    // First draw: the host writes its matrix; the device stores the
    // Z-negated view matrix.
    let top: [f32; 16] = std::array::from_fn(|i| i as f32 + 0.5);
    let mut view = matrix4_from_floats(&top);
    let mut stored = matrix4_to_floats(&view);
    negate_view_matrix_z(&mut stored);
    assert_eq!(
        [stored[2], stored[6], stored[10], stored[14]],
        [-top[2], -top[6], -top[10], -top[14]]
    );

    // Second draw with no host matrix: `gs_matrix_get` leaves the buffer
    // alone, so the value starts from `state.cur_view_matrix` and the Z
    // column is negated a second time (C's in-place behavior) instead of
    // starting from zeroes.
    view = matrix4_from_floats(&stored);
    let mut again = matrix4_to_floats(&view);
    negate_view_matrix_z(&mut again);
    assert_eq!(again, top);
    assert_ne!(again, [0.0f32; 16]);
}

/// `gs_shader::UploadParams` through `upload_plan`: the full path requires
/// every non-texture value, packs with zero padding, and reports whether the
/// buffer changed since the last upload; the skip path only reports the
/// texture indices.
#[test]
fn upload_plan_packs_and_skips_like_upload_params() {
    use sp::*;
    let mut inits = vec![
        sp_uniform(b"Transform", param::MATRIX4X4),
        sp_uniform(b"tex", param::TEXTURE),
        sp_uniform(b"Dim", param::VEC2),
        sp_uniform(b"Color", param::VEC4),
    ];
    let constant_size = build_constant_buffer_layout(&mut inits).unwrap();
    assert_eq!(constant_size, 96);
    let mut params: Vec<ParamValue> = inits.iter().map(ParamValue::from_init).collect();
    let mut pack = ShaderConstantPack::default();
    bind_params_to_shader(&mut params, &mut pack);
    let texture_indices = texture_param_indices(&params);
    assert_eq!(texture_indices, vec![1]);

    // No value set yet: the full path fails with the oracle's message.
    assert_eq!(
        upload_plan(&params, &texture_indices, constant_size, &pack).unwrap_err(),
        ERR_NOT_ALL_PARAMS_SET
    );

    let transform: [f32; 16] = std::array::from_fn(|i| i as f32 + 0.5);
    let transform_bytes = sp_f32_bytes(&transform);
    let dim = sp_f32_bytes(&[320.0, 240.0]);
    let color = sp_f32_bytes(&[1.0, 0.0, 0.0, 1.0]);
    set_val_inline(&mut params[0], Some(&transform_bytes), 64, &mut pack);
    set_val_inline(&mut params[2], Some(&dim), 8, &mut pack);
    set_val_inline(&mut params[3], Some(&color), 16, &mut pack);
    let plan = upload_plan(&params, &texture_indices, constant_size, &pack).unwrap();
    assert!(plan.full);
    assert!(plan.needs_upload);
    assert_eq!(plan.texture_indices, vec![1]);
    assert_eq!(plan.data.len(), 96);
    assert_eq!(&plan.data[..64], &transform_bytes[..]);
    assert_eq!(&plan.data[64..72], &dim[..]);
    assert!(
        plan.data[72..80].iter().all(|&byte| byte == 0),
        "register padding is zeroed"
    );
    assert_eq!(&plan.data[80..96], &color[..]);

    // The caller copies `plan.data` then marks the pack uploaded; the next
    // draw takes the skip path with only the texture indices.
    pack.reset(constant_size);
    pack.data.extend_from_slice(&plan.data);
    pack.mark_uploaded();
    let skipped = upload_plan(&params, &texture_indices, constant_size, &pack).unwrap();
    assert_eq!(
        skipped,
        UploadPlan {
            texture_indices: vec![1],
            full: false,
            data: Vec::new(),
            needs_upload: false,
        }
    );

    // The skip path returns before any value check: an empty non-texture
    // value is not an error while the pack is up to date.
    let mut cleared = params.clone();
    cleared[0].cur_value.clear();
    let skipped = upload_plan(&cleared, &texture_indices, constant_size, &pack).unwrap();
    assert!(!skipped.full);
    assert!(skipped.data.is_empty());

    // A revert to the uploaded bytes still takes the full path (dirty stays
    // set) but skips the Map/Unmap.
    set_val_inline(
        &mut params[3],
        Some(&sp_f32_bytes(&[0.0, 1.0, 0.0, 1.0])),
        16,
        &mut pack,
    );
    set_val_inline(&mut params[3], Some(&color), 16, &mut pack);
    assert!(pack.dirty, "reverting in place still leaves dirty set");
    let reverted = upload_plan(&params, &texture_indices, constant_size, &pack).unwrap();
    assert!(reverted.full);
    assert!(!reverted.needs_upload);
    assert_eq!(reverted.data, plan.data);
}

/// The two `UploadParams` failure paths (`d3d11-shader.cpp.hpp:359-397`):
/// an unset non-texture parameter and a packed size that does not match the
/// constant buffer.
#[test]
fn upload_plan_reports_oracle_error_strings() {
    use sp::*;
    let pack = ShaderConstantPack::default();
    let params = [sp_bound_param(b"Color", param::VEC4, 0)];
    // `curValue` empty: "Not all shader parameters were set".
    let err = upload_plan(&params, &[], 16, &pack).unwrap_err();
    assert_eq!(err, c"Not all shader parameters were set");
    assert_eq!(err, ERR_NOT_ALL_PARAMS_SET);

    // 16 bytes packed into a 32-byte buffer: "Invalid constant data size
    // given to shader". A texture parameter's empty value is skipped.
    let mut params = vec![
        sp_bound_param(b"Color", param::VEC4, 0),
        sp_bound_param(b"tex", param::TEXTURE, 0),
    ];
    let mut pack = ShaderConstantPack::default();
    set_val_inline(&mut params[0], Some(&[0u8; 16]), 16, &mut pack);
    let err = upload_plan(&params, &[1], 32, &pack).unwrap_err();
    assert_eq!(err, c"Invalid constant data size given to shader");
    assert_eq!(err, ERR_INVALID_CONSTANT_DATA_SIZE);

    // The same values fit a 16-byte buffer; the texture parameter is still
    // reported by index and never needs a value.
    let plan = upload_plan(&params, &[1], 16, &pack).unwrap();
    assert!(plan.full);
    assert_eq!(plan.data, [0u8; 16]);
    assert_eq!(plan.texture_indices, vec![1]);
    assert!(plan.needs_upload);
}

/// `gs_shader::UpdateTextureParam`'s decode (`d3d11-shader.cpp.hpp:321-336`)
/// and the `gs_shader_texture` layout (`graphics.h:325-328`): only a
/// 16-byte value (`tex` pointer + `bool srgb` + padding) is read; a bare
/// 8-byte pointer is ignored.
#[test]
fn decode_texture_param_reads_only_16_byte_values() {
    use sp::*;
    assert_eq!(decode_texture_param(&[]), None);
    assert_eq!(decode_texture_param(&[0u8; 8]), None);
    assert_eq!(decode_texture_param(&[0u8; 15]), None);
    assert_eq!(decode_texture_param(&[0u8; 17]), None);
    // 8-byte pointer: what `gs_shader_set_texture` stored before #8023.
    let pointer = 0x1234_5678usize.to_ne_bytes();
    assert_eq!(decode_texture_param(&pointer), None);

    let mut srgb = [0u8; 16];
    srgb[..8].copy_from_slice(&0xdead_beef_cafe_1234usize.to_ne_bytes());
    srgb[8] = 1;
    srgb[9..].fill(0xAA);
    assert_eq!(
        decode_texture_param(&srgb),
        Some(TextureParamValue {
            tex: 0xdead_beef_cafe_1234,
            srgb: true,
        })
    );

    let mut linear = [0u8; 16];
    linear[..8].copy_from_slice(&0x1234usize.to_ne_bytes());
    assert_eq!(
        decode_texture_param(&linear),
        Some(TextureParamValue {
            tex: 0x1234,
            srgb: false,
        })
    );
    // Any non-zero `srgb` byte counts as true.
    linear[8] = 0xFF;
    assert_eq!(
        decode_texture_param(&linear),
        Some(TextureParamValue {
            tex: 0x1234,
            srgb: true,
        })
    );
}

/// `fnv1a_hash` (`d3d11-shader.cpp.hpp:212-223`): 64-bit FNV-1a with the
/// byte sign-extended through C's signed `char` before the XOR.
#[test]
fn fnv1a_hash_sign_extends_bytes_like_msvc_char() {
    use sp::*;
    assert_eq!(fnv1a_hash(b""), 0xcbf2_9ce4_8422_2325);
    // Standard FNV-1a vectors (ASCII: sign extension is a no-op).
    assert_eq!(fnv1a_hash(b"a"), 0xaf63_dc4c_8601_ec8c);
    assert_eq!(fnv1a_hash(b"foobar"), 0x8594_4171_f739_67e8);
    // 0x80 as a signed char is -128: `hash ^= (uint64_t)(int64_t)-128`.
    assert_eq!(fnv1a_hash(&[0x80]), 0x509c_0cb3_79fd_ec5f);
    assert_eq!(fnv1a_hash(&[0xFF]), 0x509c_41b3_79fe_466e);
    assert_eq!(fnv1a_hash(b"\x80\xffabc"), 0xbb26_fac5_6bf5_ec40);
    // The unsigned-char variant would give a different hash for 0x80.
    assert_ne!(fnv1a_hash(&[0x80]), 0xaf64_3d4c_8602_915f);
    assert_eq!(
        fnv1a_hash(b"uniform float4x4 Transform;\n"),
        0x91ea_2b6a_53e7_9b52
    );
}

/// `Compile`'s cache file path (`d3d11-shader.cpp.hpp:232-265`):
/// `snprintf(hashstr, sizeof(hashstr), "%02llx", hash)` plus `.v2`, joined
/// onto the program-data directory.
#[test]
fn shader_cache_file_name_and_path_match_cpp() {
    use sp::*;
    // `%02llx` zero-pads to at least two hex digits and never truncates a
    // 64-bit hash (`hashstr[20]` holds 16 digits plus NUL; ".v2" is appended
    // to the path object, not the buffer).
    assert_eq!(cache_file_name(0), "00.v2");
    assert_eq!(cache_file_name(0xa), "0a.v2");
    assert_eq!(cache_file_name(0x1f), "1f.v2");
    assert_eq!(
        cache_file_name(0xaf63_dc4c_8601_ec8c),
        "af63dc4c8601ec8c.v2"
    );
    assert_eq!(cache_file_name(u64::MAX), "ffffffffffffffff.v2");
    assert_eq!(cache_file_name(0x100), "100.v2");

    assert_eq!(
        cache_path(b"C:\\Users\\obs\\obs-studio\\shader-cache", 0xa),
        b"C:\\Users\\obs\\obs-studio\\shader-cache\\0a.v2"
    );
    assert_eq!(
        cache_path(b"C:/obs/shader-cache/", 0xa),
        b"C:/obs/shader-cache/0a.v2"
    );
    assert_eq!(
        cache_path(b"C:\\obs\\shader-cache\\", 0xa),
        b"C:\\obs\\shader-cache\\0a.v2"
    );
    assert_eq!(cache_path(b"", 0xa), b"0a.v2");
    assert_eq!(cache_path(b".", 0xa), b".\\0a.v2");
}

/// `Compile`'s on-disk cache format (`d3d11-shader.cpp.hpp:253-318`): the
/// shader blob followed by its native-endian `u64` FNV-1a checksum, with the
/// `removeCacheFile` reasons for a truncated file or a bad checksum.
#[test]
fn shader_cache_file_contents_and_check_match_cpp() {
    use sp::*;
    // Reason strings logged by `removeCacheFile`.
    assert_eq!(CACHE_TRUNCATED.to_str().unwrap(), "truncated or unreadable");
    assert_eq!(CACHE_READ_ERROR.to_str().unwrap(), "read error");
    assert_eq!(
        CACHE_CHECKSUM_MISMATCH.to_str().unwrap(),
        "checksum mismatch"
    );
    assert_eq!(
        CACHE_BLOB_ALLOC_FAILED.to_str().unwrap(),
        "cache blob allocation failed"
    );
    assert_eq!(CACHE_WRITE_ERROR.to_str().unwrap(), "write error");

    let blob = b"DXBC shader bytecode blob \x00\x01\x80\xff";
    let contents = cache_file_contents(blob);
    assert_eq!(contents.len(), blob.len() + 8);
    assert_eq!(&contents[..blob.len()], blob);
    assert_eq!(&contents[blob.len()..], &fnv1a_hash(blob).to_ne_bytes());
    assert_eq!(check_cache_file(&contents), Ok(&blob[..]));

    // The checksum uses the same sign-extending byte handling.
    let mut bytes = [0u8; 12];
    bytes[..4].copy_from_slice(&[0x80, 0xff, b'a', b'b']);
    bytes[4..].copy_from_slice(&fnv1a_hash(&[0x80, 0xff, b'a', b'b']).to_ne_bytes());
    assert_eq!(
        check_cache_file(&bytes),
        Ok(&[0x80u8, 0xff, b'a', b'b'][..])
    );

    // 8 bytes or fewer cannot hold a blob plus checksum.
    assert_eq!(check_cache_file(&[]).unwrap_err(), CACHE_TRUNCATED);
    assert_eq!(check_cache_file(&[0u8; 8]).unwrap_err(), CACHE_TRUNCATED);
    assert_eq!(
        check_cache_file(&contents[..7]).unwrap_err(),
        CACHE_TRUNCATED
    );
    assert_eq!(
        check_cache_file(&contents[..8]).unwrap_err(),
        CACHE_TRUNCATED
    );

    // A one-byte blob is the smallest valid cache file.
    let smallest = cache_file_contents(&[0x42]);
    assert_eq!(smallest.len(), 9);
    assert_eq!(check_cache_file(&smallest), Ok(&[0x42u8][..]));

    // One flipped byte in the blob or the checksum fails the check.
    let mut corrupt = contents.clone();
    corrupt[0] ^= 0x01;
    assert_eq!(
        check_cache_file(&corrupt).unwrap_err(),
        CACHE_CHECKSUM_MISMATCH
    );
    let mut corrupt = contents.clone();
    let last = corrupt.len() - 1;
    corrupt[last] ^= 0x80;
    assert_eq!(
        check_cache_file(&corrupt).unwrap_err(),
        CACHE_CHECKSUM_MISMATCH
    );

    // Even a valid checksum of empty data (a file of exactly 8 bytes) is
    // rejected as truncated, like `len <= sizeof(checksum)`.
    assert_eq!(
        check_cache_file(&fnv1a_hash(b"").to_ne_bytes()).unwrap_err(),
        CACHE_TRUNCATED
    );
}

/// `gs_vertex_buffer::MakeBufferList` (`d3d11-vertexbuffer.cpp.hpp:28-76`):
/// the position buffer, then normals, color and tangents in that order
/// (`sizeof(vec3)` = 16 for positions/normals/tangents, `sizeof(uint32_t)`
/// = 4 for colors), then one UV buffer per texture unit with its element
/// size as stride.
#[test]
fn make_buffer_list_pushes_buffers_in_oracle_order() {
    use sp::*;
    let src = BufferListSource {
        vertex_buffer: 0x100,
        normal_buffer: 0x200,
        color_buffer: 0x300,
        tangent_buffer: 0x400,
        uv_buffers: vec![0x500, 0x600, 0x700],
        uv_sizes: vec![8, 16, 4],
    };
    let (entries, logs) = make_buffer_list(&src, true, true, true, 2);
    assert_eq!(logs, Vec::<BufferListLog>::new());
    assert_eq!(
        entries,
        vec![
            BufferListEntry {
                buffer: 0x100,
                stride: VEC3_STRIDE,
            },
            BufferListEntry {
                buffer: 0x200,
                stride: VEC3_STRIDE,
            },
            BufferListEntry {
                buffer: 0x300,
                stride: COLOR_STRIDE,
            },
            BufferListEntry {
                buffer: 0x400,
                stride: VEC3_STRIDE,
            },
            BufferListEntry {
                buffer: 0x500,
                stride: 8,
            },
            BufferListEntry {
                buffer: 0x600,
                stride: 16,
            },
        ]
    );
    assert_eq!((VEC3_STRIDE, COLOR_STRIDE), (16, 4));

    // Attributes the vertex shader does not declare are left out, and with
    // zero texture units no UV buffer is pushed.
    let (entries, logs) = make_buffer_list(&src, false, false, false, 0);
    assert!(logs.is_empty());
    assert_eq!(
        entries,
        vec![BufferListEntry {
            buffer: 0x100,
            stride: VEC3_STRIDE,
        }]
    );
    let (entries, logs) = make_buffer_list(&src, false, true, false, 1);
    assert!(logs.is_empty());
    assert_eq!(
        entries,
        vec![
            BufferListEntry {
                buffer: 0x100,
                stride: VEC3_STRIDE,
            },
            BufferListEntry {
                buffer: 0x300,
                stride: COLOR_STRIDE,
            },
            BufferListEntry {
                buffer: 0x500,
                stride: 8,
            },
        ]
    );
}

/// `MakeBufferList`'s logging (`d3d11-vertexbuffer.cpp.hpp:20-76`): each
/// missing required buffer logs `"This vertex shader requires a %s buffer"`,
/// and too few UV buffers logs
/// `"This vertex shader requires at least %u texture buffers."` once and
/// pushes no UV buffer.
#[test]
fn make_buffer_list_logs_missing_buffers_and_uv_shortfall() {
    use sp::*;
    let empty = BufferListSource::default();
    let (entries, logs) = make_buffer_list(&empty, true, true, true, 2);
    assert!(entries.is_empty());
    assert_eq!(
        logs,
        vec![
            BufferListLog::MissingBuffer(c"point"),
            BufferListLog::MissingBuffer(c"normal"),
            BufferListLog::MissingBuffer(c"color"),
            BufferListLog::MissingBuffer(c"tangent"),
            BufferListLog::MissingTextureBuffers(2),
        ]
    );
    assert_eq!(
        LOG_REQUIRES_BUFFER.to_str().unwrap(),
        "This vertex shader requires a %s buffer"
    );
    assert_eq!(
        LOG_REQUIRES_TEXTURE_BUFFERS.to_str().unwrap(),
        "This vertex shader requires at least %u texture buffers."
    );

    // The position buffer is always required; the optional ones follow the
    // flags, and zero UV units need no UV buffers.
    let (entries, logs) = make_buffer_list(&empty, false, false, false, 0);
    assert!(entries.is_empty());
    assert_eq!(logs, vec![BufferListLog::MissingBuffer(c"point")]);

    // Partial data: present buffers are pushed, absent ones logged.
    let partial = BufferListSource {
        color_buffer: 0x300,
        uv_buffers: vec![0x500, 0x600],
        uv_sizes: vec![8, 16],
        ..BufferListSource::default()
    };
    let (entries, logs) = make_buffer_list(&partial, true, true, false, 3);
    assert_eq!(
        entries,
        vec![BufferListEntry {
            buffer: 0x300,
            stride: COLOR_STRIDE,
        }]
    );
    assert_eq!(
        logs,
        vec![
            BufferListLog::MissingBuffer(c"point"),
            BufferListLog::MissingBuffer(c"normal"),
            BufferListLog::MissingTextureBuffers(3),
        ]
    );

    // A UV buffer list at least as long as `n_tex_units` is pushed in full;
    // a short `uv_sizes` list falls back to stride 0 (C reads out of bounds).
    let short_sizes = BufferListSource {
        vertex_buffer: 0x100,
        uv_buffers: vec![0x500, 0x600],
        uv_sizes: vec![8],
        ..BufferListSource::default()
    };
    let (entries, logs) = make_buffer_list(&short_sizes, false, false, false, 2);
    assert!(logs.is_empty());
    assert_eq!(
        entries,
        vec![
            BufferListEntry {
                buffer: 0x100,
                stride: VEC3_STRIDE,
            },
            BufferListEntry {
                buffer: 0x500,
                stride: 8,
            },
            BufferListEntry {
                buffer: 0x600,
                stride: 0,
            },
        ]
    );
}

/// `gs_index_buffer`'s size and descriptor decisions
/// (`d3d11-indexbuffer.cpp.hpp:29-64`, `d3d11-subsystem.cpp.hpp:1973-1998`).
#[test]
fn index_buffer_decisions_match_cpp() {
    use sp::*;
    assert_eq!(index_size(GS_UNSIGNED_SHORT), 2);
    assert_eq!(index_size(GS_UNSIGNED_LONG), 4);
    // Out-of-range types leave `indexSize` uninitialised in C; the port
    // falls back to 4 bytes (R32_UINT), documented in `index_size`.
    assert_eq!(index_size(-1), 4);
    assert_eq!(index_size(2), 4);

    // `ByteWidth = indexSize * num`, rejected instead of truncated to UINT.
    assert_eq!(index_buffer_byte_width(2, 3), Some(6));
    assert_eq!(index_buffer_byte_width(4, 3), Some(12));
    assert_eq!(index_buffer_byte_width(2, 0x8000_0001), None);
    assert_eq!(index_buffer_byte_width(4, 1usize << 30), None);
    assert_eq!(index_buffer_byte_width(2, usize::MAX), None);

    assert_eq!(
        (
            D3D11_USAGE_DEFAULT,
            D3D11_USAGE_DYNAMIC,
            D3D11_BIND_INDEX_BUFFER,
            D3D11_CPU_ACCESS_WRITE,
        ),
        (0, 2, 2, 0x0001_0000)
    );
    assert_eq!(
        index_buffer_desc(2, 3, true),
        Some(IndexBufferDesc {
            byte_width: 6,
            usage: D3D11_USAGE_DYNAMIC,
            bind_flags: D3D11_BIND_INDEX_BUFFER,
            cpu_access_flags: D3D11_CPU_ACCESS_WRITE,
        })
    );
    assert_eq!(
        index_buffer_desc(4, 4, false),
        Some(IndexBufferDesc {
            byte_width: 16,
            usage: D3D11_USAGE_DEFAULT,
            bind_flags: D3D11_BIND_INDEX_BUFFER,
            cpu_access_flags: 0,
        })
    );

    // `device_load_indexbuffer`: 2-byte indices are R16_UINT, anything else
    // (including a NULL buffer's recorded size 0) is R32_UINT.
    assert_eq!((DXGI_FORMAT_R16_UINT, DXGI_FORMAT_R32_UINT), (57, 42));
    assert_eq!(index_format(2), DXGI_FORMAT_R16_UINT);
    assert_eq!(index_format(4), DXGI_FORMAT_R32_UINT);
    assert_eq!(index_format(0), DXGI_FORMAT_R32_UINT);
    assert_eq!(index_format(8), DXGI_FORMAT_R32_UINT);

    // A NULL index array or zero count is rejected before building.
    assert!(!index_buffer_has_data(std::ptr::null(), 3));
    assert!(!index_buffer_has_data(ptr(0x1234), 0));
    assert!(index_buffer_has_data(ptr(0x1234), 3));
}

/// `indexSize * num` that does not fit in `D3D11_BUFFER_DESC::ByteWidth`'s
/// `UINT` is rejected before `CreateBuffer`; the oracle truncates it and
/// then copies the full `size_t` product into the mapped buffer
/// (`d3d11-indexbuffer.cpp.hpp:29-64`, `d3d11-subsystem.cpp.hpp:3160-3177`).
#[test]
fn index_buffer_byte_width_rejects_u32_overflow() {
    use sp::*;
    assert_eq!(index_buffer_byte_width(2, 0x7fff_ffff), Some(0xffff_fffe));
    assert_eq!(index_buffer_byte_width(2, 0x8000_0000), None);
    assert_eq!(index_buffer_byte_width(2, 0x8000_0001), None);
    assert_eq!(index_buffer_byte_width(4, 0x3fff_ffff), Some(0xffff_fffc));
    assert_eq!(index_buffer_byte_width(4, 0x4000_0000), None);
    assert_eq!(index_buffer_byte_width(4, 1usize << 30), None);
    assert_eq!(index_buffer_byte_width(2, usize::MAX), None);
    assert_eq!(index_buffer_desc(2, 0x8000_0000, true), None);
    assert_eq!(index_buffer_desc(4, 1usize << 30, false), None);
}

/// `device_draw`'s vertex-count selection (`d3d11-subsystem.cpp.hpp:2450-2466`)
/// and `ConvertGSTopology` (`d3d11-subsystem.hpp:324-343`).
#[test]
fn draw_count_and_topology_match_cpp() {
    use sp::*;
    // An explicit `num_verts` always wins.
    assert_eq!(draw_count(true, 7, 30, 99), 7);
    assert_eq!(draw_count(false, 7, 30, 99), 7);
    // Zero `num_verts` with an index buffer: its index count.
    assert_eq!(draw_count(true, 0, 30, 99), 30);
    // Zero `num_verts` without an index buffer: the vertex count.
    assert_eq!(draw_count(false, 0, 30, 99), 99);
    // `size_t` index/vertex counts truncate to the UINT vertex count.
    assert_eq!(draw_count(true, 0, (u32::MAX as usize) + 2, 0), 1);
    assert_eq!(draw_count(false, 0, 0, (u32::MAX as usize) + 3), 2);

    assert_eq!(
        (
            D3D11_PRIMITIVE_TOPOLOGY_UNDEFINED,
            D3D11_PRIMITIVE_TOPOLOGY_POINTLIST,
            D3D11_PRIMITIVE_TOPOLOGY_LINELIST,
            D3D11_PRIMITIVE_TOPOLOGY_LINESTRIP,
            D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
            D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
        ),
        (0, 1, 2, 3, 4, 5)
    );
    let modes: &[(i32, i32)] = &[
        (GS_POINTS, D3D11_PRIMITIVE_TOPOLOGY_POINTLIST),
        (GS_LINES, D3D11_PRIMITIVE_TOPOLOGY_LINELIST),
        (GS_LINESTRIP, D3D11_PRIMITIVE_TOPOLOGY_LINESTRIP),
        (GS_TRIS, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST),
        (GS_TRISTRIP, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP),
        // Every other mode falls through to POINTLIST in the oracle.
        (5, D3D11_PRIMITIVE_TOPOLOGY_POINTLIST),
        (-1, D3D11_PRIMITIVE_TOPOLOGY_POINTLIST),
        (i32::MAX, D3D11_PRIMITIVE_TOPOLOGY_POINTLIST),
    ];
    for &(mode, want) in modes {
        assert_eq!(convert_gs_topology(mode), want, "draw mode {mode}");
    }
}

/// The shader constructors' and export error strings, verbatim from
/// `d3d11-subsystem.cpp.hpp:1809-1869`, `d3d11-shaderprocessor.cpp.hpp:234-245`
/// and `d3d11-shader.cpp.hpp:140-218, 359-397`.
#[test]
fn shader_error_strings_are_verbatim() {
    use sp::*;
    assert_eq!(
        ERR_FAILED_TO_PARSE_SHADER.to_str().unwrap(),
        "Failed to parse shader"
    );
    assert_eq!(
        ERR_NO_SHADER_STRING.to_str().unwrap(),
        "No shader string specified"
    );
    assert_eq!(
        ERR_FAILED_TO_COMPILE_SHADER.to_str().unwrap(),
        "Failed to compile shader"
    );
    assert_eq!(
        ERR_FAILED_TO_FIND_MAIN.to_str().unwrap(),
        "Failed to find 'main' shader function"
    );
    assert_eq!(
        ERR_UNKNOWN_SEMANTIC_NAME.to_str().unwrap(),
        "Unknown Semantic Name"
    );
    assert_eq!(
        ERR_FAILED_CREATE_CONSTANT_BUFFER.to_str().unwrap(),
        "Failed to create constant buffer"
    );
    assert_eq!(
        ERR_FAILED_CREATE_VERTEX_SHADER.to_str().unwrap(),
        "Failed to create vertex shader"
    );
    assert_eq!(
        ERR_FAILED_CREATE_PIXEL_SHADER.to_str().unwrap(),
        "Failed to create pixel shader"
    );
    assert_eq!(
        ERR_FAILED_CREATE_INPUT_LAYOUT.to_str().unwrap(),
        "Failed to create input layout"
    );
    assert_eq!(
        ERR_NOT_ALL_PARAMS_SET.to_str().unwrap(),
        "Not all shader parameters were set"
    );
    assert_eq!(
        ERR_INVALID_CONSTANT_DATA_SIZE.to_str().unwrap(),
        "Invalid constant data size given to shader"
    );
    assert_eq!(
        ERR_COULD_NOT_LOCK_CONSTANT_BUFFER.to_str().unwrap(),
        "Could not lock constant buffer"
    );
    assert_eq!(
        ERR_CREATE_DEPTH_STENCIL_STATE.to_str().unwrap(),
        "Failed to create depth stencil state"
    );
    assert_eq!(
        ERR_CREATE_RASTER_STATE.to_str().unwrap(),
        "Failed to create rasterizer state"
    );
    assert_eq!(
        ERR_CREATE_BLEND_STATE.to_str().unwrap(),
        "Failed to create blend state"
    );
    assert_eq!(
        ERR_CREATE_BUFFER.to_str().unwrap(),
        "Failed to create buffer"
    );
}

/// The shader slice's `blog` format strings, verbatim from
/// `d3d11-subsystem.cpp.hpp:1809-1900, 2430-2466`,
/// `d3d11-shaderprocessor.cpp.hpp:234-245`, `d3d11-shader.cpp.hpp:19-30` and
/// `d3d11-vertexbuffer.cpp.hpp:20-76` (including the pixel shader's
/// "Compiler warnings/errors" wording).
#[test]
fn shader_log_strings_are_verbatim() {
    use sp::*;
    assert_eq!(
        LOG_SHADER_PARSER_WARNINGS.to_str().unwrap(),
        "Shader parser errors/warnings:\n%s\n"
    );
    assert_eq!(
        LOG_VERTEXSHADER_COMPILE_DETAILS.to_str().unwrap(),
        "device_vertexshader_create (D3D11): Compile warnings/errors for %s:\n%s"
    );
    assert_eq!(
        LOG_PIXELSHADER_COMPILE_DETAILS.to_str().unwrap(),
        "device_pixelshader_create (D3D11): Compiler warnings/errors for %s:\n%s"
    );
    assert_eq!(
        LOG_DEVICE_VERTEXSHADER_CREATE_CONST.to_str().unwrap(),
        "device_vertexshader_create (D3D11): %s"
    );
    assert_eq!(
        LOG_DEVICE_PIXELSHADER_CREATE_CONST.to_str().unwrap(),
        "device_pixelshader_create (D3D11): %s"
    );
    assert_eq!(
        LOG_DEVICE_VERTEXSHADER_CREATE_HR.to_str().unwrap(),
        "device_vertexshader_create (D3D11): %s (%08lX)"
    );
    assert_eq!(
        LOG_DEVICE_PIXELSHADER_CREATE_HR.to_str().unwrap(),
        "device_pixelshader_create (D3D11): %s (%08lX)"
    );
    assert_eq!(
        LOG_SPECIFIED_NOT_VERTEX_SHADER.to_str().unwrap(),
        "device_load_vertexshader (D3D11): Specified shader is not a vertex shader"
    );
    assert_eq!(
        LOG_SPECIFIED_NOT_PIXEL_SHADER.to_str().unwrap(),
        "device_load_pixelshader (D3D11): Specified shader is not a pixel shader"
    );
    assert_eq!(
        LOG_DEVICE_DRAW_CONST.to_str().unwrap(),
        "device_draw (D3D11): %s"
    );
    assert_eq!(
        LOG_DEVICE_DRAW_HR.to_str().unwrap(),
        "device_draw (D3D11): %s (%08lX)"
    );
    assert_eq!(
        LOG_DEVICE_INDEXBUFFER_CREATE_HR.to_str().unwrap(),
        "device_indexbuffer_create (D3D11): %s (%08lX)"
    );
    assert_eq!(
        LOG_CREATE_SHADER_CACHE_DIR_FAILED.to_str().unwrap(),
        "Failed to create shader cache directory, cache may not be available."
    );
    assert_eq!(
        LOG_DISCARD_CACHE_FILE.to_str().unwrap(),
        "Discarding shader cache file %s: %s"
    );
}

#[path = "../../src/ffi/debug_pure.rs"]
#[allow(
    dead_code,
    reason = "the production module defines the whole debug-marker-pure \
              surface; these tests exercise the subset they assert"
)]
mod debug_pure;
#[path = "../../src/ffi/rebuild_pure.rs"]
#[allow(
    dead_code,
    reason = "the production module defines the whole rebuild-pure surface; \
              these tests exercise the subset they assert"
)]
mod rebuild_pure;
#[path = "../../src/ffi/timers_pure.rs"]
#[allow(
    dead_code,
    reason = "the production module defines the whole timer-pure surface; \
              these tests exercise the subset they assert"
)]
mod timers_pure;
#[path = "../../src/ffi/voltexture_pure.rs"]
#[allow(
    dead_code,
    reason = "the production module defines the whole volume-texture-pure \
              surface; these tests exercise the subset they assert"
)]
mod voltexture_pure;

#[path = "../../src/ffi/extras_pure.rs"]
#[allow(
    dead_code,
    reason = "the production module defines the whole extras-pure surface; \
              these tests exercise the subset they assert"
)]
mod extras_pure;

#[path = "../../src/ffi/probe_pure.rs"]
#[allow(
    dead_code,
    reason = "the production module defines the whole NV12-probe surface; \
              these tests exercise the subset they assert"
)]
mod probe_pure;

use debug_pure as dbg;
use extras_pure as ep;
use probe_pure as pp;
use rebuild_pure as rb;
use timers_pure as tm;
use voltexture_pure as vp;

#[test]
fn cube_texture_descriptors_follow_the_oracle() {
    let desc = tp::cube_texture2d_desc(8, tp::DXGI_FORMAT_B8G8R8A8_UNORM, 1, 0);
    assert_eq!((desc.width, desc.height), (8, 8), "a cube face is square");
    assert_eq!(desc.array_size, tp::CUBE_SIDES as u32);
    assert_eq!(desc.mip_levels, 1);
    assert_eq!(desc.format, tp::DXGI_FORMAT_B8G8R8A8_UNORM);
    assert_eq!(desc.usage, tp::D3D11_USAGE_DEFAULT);
    assert_eq!(desc.bind_flags, tp::D3D11_BIND_SHADER_RESOURCE);
    assert_eq!(desc.cpu_access_flags, 0);
    assert_eq!(desc.misc_flags, tp::D3D11_RESOURCE_MISC_TEXTURECUBE);
    assert_eq!((desc.sample_desc.count, desc.sample_desc.quality), (1, 0));

    let flags = tp::GS_DYNAMIC | tp::GS_RENDER_TARGET | tp::GS_BUILD_MIPMAPS;
    let desc = tp::cube_texture2d_desc(4, tp::DXGI_FORMAT_B8G8R8A8_UNORM, 3, flags);
    assert_eq!(
        desc.mip_levels, 0,
        "GS_BUILD_MIPMAPS asks D3D for the chain"
    );
    assert_eq!(desc.usage, tp::D3D11_USAGE_DYNAMIC);
    assert_eq!(desc.cpu_access_flags, tp::D3D11_CPU_ACCESS_WRITE);
    assert_eq!(
        desc.bind_flags,
        tp::D3D11_BIND_SHADER_RESOURCE | tp::D3D11_BIND_RENDER_TARGET
    );
    assert_eq!(desc.misc_flags, tp::D3D11_RESOURCE_MISC_TEXTURECUBE);

    let shared = tp::cube_texture2d_desc(4, tp::DXGI_FORMAT_B8G8R8A8_UNORM, 1, tp::GS_SHARED_TEX);
    assert_eq!(
        shared.misc_flags,
        tp::D3D11_RESOURCE_MISC_TEXTURECUBE | tp::D3D11_RESOURCE_MISC_SHARED
    );
    let keyed = tp::cube_texture2d_desc(4, tp::DXGI_FORMAT_B8G8R8A8_UNORM, 1, tp::GS_SHARED_KM_TEX);
    assert_eq!(
        keyed.misc_flags,
        tp::D3D11_RESOURCE_MISC_TEXTURECUBE | tp::D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX,
        "the keyed mutex wins over the plain shared bit, as in the 2D path"
    );
}

#[test]
fn volume_texture_descriptors_follow_the_oracle() {
    let desc = vp::texture3d_desc(4, 5, 6, vp::DXGI_FORMAT_B8G8R8A8_UNORM, 2, 0);
    assert_eq!((desc.width, desc.height, desc.depth), (4, 5, 6));
    assert_eq!(desc.mip_levels, 2);
    assert_eq!(desc.format, vp::DXGI_FORMAT_B8G8R8A8_UNORM);
    assert_eq!(desc.usage, vp::D3D11_USAGE_DEFAULT);
    assert_eq!(desc.bind_flags, vp::D3D11_BIND_SHADER_RESOURCE);
    assert_eq!(desc.cpu_access_flags, 0);
    assert_eq!(desc.misc_flags, 0);

    let flags = vp::GS_DYNAMIC | vp::GS_RENDER_TARGET | vp::GS_BUILD_MIPMAPS;
    let desc = vp::texture3d_desc(4, 4, 2, vp::DXGI_FORMAT_B8G8R8A8_UNORM, 1, flags);
    assert_eq!(desc.mip_levels, 0);
    assert_eq!(desc.usage, vp::D3D11_USAGE_DYNAMIC);
    assert_eq!(desc.cpu_access_flags, vp::D3D11_CPU_ACCESS_WRITE);
    assert_eq!(
        desc.bind_flags,
        vp::D3D11_BIND_SHADER_RESOURCE,
        "the oracle never adds a render-target bind to a volume texture"
    );

    let shared = vp::texture3d_desc(
        4,
        4,
        2,
        vp::DXGI_FORMAT_B8G8R8A8_UNORM,
        1,
        vp::GS_SHARED_TEX,
    );
    assert_eq!(shared.misc_flags, vp::D3D11_RESOURCE_MISC_SHARED);
    let keyed = vp::texture3d_desc(
        4,
        4,
        2,
        vp::DXGI_FORMAT_B8G8R8A8_UNORM,
        1,
        vp::GS_SHARED_KM_TEX,
    );
    assert_eq!(keyed.misc_flags, vp::D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX);
}

#[test]
fn cube_and_volume_views_follow_the_oracle() {
    let srv = tp::cube_srv_desc(tp::DXGI_FORMAT_B8G8R8A8_UNORM, 1, false);
    assert_eq!(srv.view_dimension, tp::D3D11_SRV_DIMENSION_TEXTURECUBE);
    assert_eq!((srv.most_detailed_mip, srv.mip_levels), (0, 1));
    assert_eq!(tp::cube_srv_desc(87, 3, true).mip_levels, u32::MAX);
    assert_eq!(
        tp::cube_srv_desc(87, 0, false).mip_levels,
        u32::MAX,
        "levels 0 means the whole chain"
    );

    let rtv = tp::cube_rtv_desc(87, 3);
    assert_eq!(rtv.view_dimension, tp::D3D11_RTV_DIMENSION_TEXTURE2DARRAY);
    assert_eq!(rtv.mip_slice, 0);
    assert_eq!(rtv.format, 87);
    assert_eq!(tp::rtv_first_array_slice(&rtv), 3);
    assert_eq!(tp::rtv_array_size(&rtv), 1);
    for face in 0..tp::CUBE_SIDES {
        let rtv = tp::cube_rtv_desc(91, face);
        assert_eq!(rtv.format, 91, "the view format is stable per face");
        assert_eq!(tp::rtv_first_array_slice(&rtv), face as u32);
        assert_eq!(tp::rtv_array_size(&rtv), 1);
    }

    let srv = vp::volume_srv_desc(87, 2, false);
    assert_eq!(srv.view_dimension, vp::D3D11_SRV_DIMENSION_TEXTURE3D);
    assert_eq!((srv.most_detailed_mip, srv.mip_levels), (0, 2));
    assert_eq!(vp::volume_srv_desc(87, 1, true).mip_levels, u32::MAX);
    assert_eq!(vp::volume_srv_desc(87, 0, false).mip_levels, u32::MAX);
}

#[test]
fn rebuild_fallbacks_follow_the_port() {
    let desc = tp::texture2d_fallback_desc();
    assert_eq!(
        (desc.width, desc.height, desc.mip_levels, desc.array_size),
        (2, 2, 1, 1)
    );
    assert_eq!(desc.format, tp::DXGI_FORMAT_B8G8R8A8_UNORM);
    assert_eq!(desc.bind_flags, tp::D3D11_BIND_SHADER_RESOURCE);
    assert_eq!(desc.misc_flags, 0);

    let cube = tp::cube_fallback_desc();
    assert_eq!(
        cube.array_size,
        tp::CUBE_SIDES as u32,
        "the port keeps all six faces, unlike the oracle's ArraySize 1"
    );
    assert_eq!(cube.misc_flags, tp::D3D11_RESOURCE_MISC_TEXTURECUBE);
    assert_eq!(
        tp::texture2d_fallback_srv_desc(false).view_dimension,
        tp::D3D11_SRV_DIMENSION_TEXTURE2D
    );
    assert_eq!(
        tp::cube_fallback_srv_desc(false).view_dimension,
        tp::D3D11_SRV_DIMENSION_TEXTURECUBE
    );
    assert_eq!(
        tp::cube_fallback_srv_desc(true).format,
        tp::DXGI_FORMAT_B8G8R8A8_UNORM_SRGB
    );
    assert_eq!(tp::cube_fallback_srv_desc(false).mip_levels, 1);

    let vol = vp::fallback_desc();
    assert_eq!(
        (vol.width, vol.height, vol.depth, vol.mip_levels),
        (2, 2, 2, 1)
    );
    assert_eq!(vol.format, vp::DXGI_FORMAT_B8G8R8A8_UNORM);
    assert_eq!(vp::fallback_srv_desc(false).mip_levels, 1);
    assert_eq!(
        vp::fallback_srv_desc(true).format,
        vp::DXGI_FORMAT_B8G8R8A8_UNORM_SRGB
    );
}

#[test]
fn cube_and_volume_srd_pitches_follow_the_oracle() {
    let pitches = tp::cube_srd_pitches(4, 4, 32, 3);
    assert_eq!(pitches.len(), tp::CUBE_SIDES * 3, "six faces, three levels");
    assert_eq!(pitches[0], tp::CubeSrvPitch { row: 16, slice: 64 });
    assert_eq!(pitches[1], tp::CubeSrvPitch { row: 8, slice: 16 });
    assert_eq!(pitches[2], tp::CubeSrvPitch { row: 4, slice: 4 });
    assert_eq!(pitches[3], pitches[0], "each face restarts the mip chain");
    assert_eq!(pitches[15], pitches[0], "the last face starts over too");
    assert_eq!(pitches[17], tp::CubeSrvPitch { row: 4, slice: 4 });

    assert_eq!(
        vp::volume_srd_pitches(4, 4, 32, 2),
        vec![
            vp::SrvPitch { row: 16, slice: 64 },
            vp::SrvPitch { row: 8, slice: 16 },
        ]
    );
    assert_eq!(
        vp::volume_srd_pitches(4, 5, 32, 1),
        vec![vp::SrvPitch { row: 16, slice: 80 }]
    );

    // A pitch that does not fit in 32 bits becomes 0 so D3D rejects the
    // descriptor instead of the port wrapping around.
    assert_eq!(
        tp::cube_srd_pitches(u32::MAX, 4, 32, 1)[0],
        tp::CubeSrvPitch { row: 0, slice: 0 }
    );
    assert_eq!(
        vp::volume_srd_pitches(u32::MAX, 4, 32, 1)[0],
        vp::SrvPitch { row: 0, slice: 0 }
    );
    assert!(tp::cube_srd_pitches(4, 4, 32, 0).is_empty());
    assert!(vp::volume_srd_pitches(4, 4, 32, 0).is_empty());
}

#[test]
fn cube_target_update_rules_follow_the_oracle() {
    let (cube, tex, zs) = (ptr(0x10), ptr(0x20), ptr(0x30));
    let (swap_target, swap_zs) = (ptr(0x40), ptr(0x50));
    let null = std::ptr::null_mut();

    cube_target_update_no_swap_cases(cube, tex, zs, null, swap_target, swap_zs);
    cube_target_update_swap_cases(cube, zs, null, swap_target, swap_zs);
}

fn cube_target_update_no_swap_cases(
    cube: *mut c_void,
    tex: *mut c_void,
    zs: *mut c_void,
    null: *mut c_void,
    swap_target: *mut c_void,
    swap_zs: *mut c_void,
) {
    // The equal-triple short circuit comes before the type check.
    assert_eq!(
        tp::cube_target_update(
            cube,
            2,
            zs,
            cube,
            tp::GS_TEXTURE_CUBE,
            2,
            zs,
            swap_target,
            swap_zs,
            false
        ),
        tp::CubeTargetUpdate::Unchanged
    );
    assert_eq!(
        tp::cube_target_update(
            tex,
            0,
            zs,
            tex,
            tp::GS_TEXTURE_2D,
            0,
            zs,
            swap_target,
            swap_zs,
            false
        ),
        tp::CubeTargetUpdate::Unchanged
    );
    assert_eq!(
        tp::cube_target_update(
            cube,
            0,
            zs,
            tex,
            tp::GS_TEXTURE_2D,
            0,
            zs,
            swap_target,
            swap_zs,
            false
        ),
        tp::CubeTargetUpdate::NotCube
    );
    assert_eq!(
        tp::cube_target_update(
            cube,
            0,
            zs,
            null,
            tp::GS_TEXTURE_2D,
            0,
            zs,
            swap_target,
            swap_zs,
            false
        ),
        tp::CubeTargetUpdate::Unbind { zs }
    );
    assert_eq!(
        tp::cube_target_update(
            cube,
            0,
            zs,
            cube,
            tp::GS_TEXTURE_CUBE,
            4,
            null,
            swap_target,
            swap_zs,
            false
        ),
        tp::CubeTargetUpdate::Applied { side: 4, zs: null }
    );
}

fn cube_target_update_swap_cases(
    cube: *mut c_void,
    zs: *mut c_void,
    null: *mut c_void,
    swap_target: *mut c_void,
    swap_zs: *mut c_void,
) {
    // With a swap chain a NULL texture and zstencil are replaced first.
    assert_eq!(
        tp::cube_target_update(
            cube,
            0,
            zs,
            null,
            tp::GS_TEXTURE_CUBE,
            3,
            null,
            swap_target,
            swap_zs,
            true
        ),
        tp::CubeTargetUpdate::Applied {
            side: 0,
            zs: swap_zs
        }
    );
    assert_eq!(
        tp::cube_target_update(
            cube,
            0,
            zs,
            cube,
            tp::GS_TEXTURE_CUBE,
            0,
            zs,
            swap_target,
            swap_zs,
            true
        ),
        tp::CubeTargetUpdate::Unchanged,
        "a fully specified cube target is not replaced by the swap chain's"
    );
}

#[test]
fn timer_readback_follows_the_oracle() {
    assert_eq!(
        tm::query_desc(tm::D3D11_QUERY_TIMESTAMP),
        tm::D3d11QueryDesc {
            query: 2,
            misc_flags: 0
        }
    );
    assert_eq!(tm::query_desc(tm::D3D11_QUERY_TIMESTAMP_DISJOINT).query, 3);
    assert_eq!(tm::D3D11_ASYNC_GETDATA_DONOTFLUSH, 1);

    let mut end_called = false;
    assert_eq!(
        tm::read_timer_nonblocking(
            |begin| {
                *begin = 10;
                tm::S_FALSE
            },
            |_| {
                end_called = true;
                tm::S_OK
            }
        ),
        None,
        "a begin query that is not ready reports nothing"
    );
    assert!(!end_called, "the end query is not read after a failure");

    assert_eq!(
        tm::read_timer_nonblocking(
            |begin| {
                *begin = 10;
                tm::S_OK
            },
            |end| {
                *end = 25;
                tm::S_OK
            }
        ),
        Some(15)
    );
    assert_eq!(
        tm::read_timer_nonblocking(
            |begin| {
                *begin = 30;
                tm::S_OK
            },
            |end| {
                *end = 5;
                tm::S_OK
            }
        ),
        Some(u64::MAX - 24),
        "end - begin is unsigned, like the oracle's subtraction"
    );
    assert_eq!(
        tm::read_timer_nonblocking(
            |begin| {
                *begin = 1;
                tm::S_OK
            },
            |_| -0x7ff8_0000
        ),
        None,
        "an end query that fails reports nothing"
    );

    let mut bytes = [0u8; 16];
    bytes[0..8].copy_from_slice(&60_000_000u64.to_le_bytes());
    let decoded = tm::read_timer_range_nonblocking(|out| {
        *out = bytes;
        tm::S_OK
    });
    let decoded = decoded.unwrap();
    assert_eq!(decoded.frequency, 60_000_000);
    assert!(!decoded.is_disjoint(), "a zero disjoint flag is comparable");

    bytes[8..12].copy_from_slice(&1u32.to_le_bytes());
    let decoded = tm::read_timer_range_nonblocking(|out| {
        *out = bytes;
        tm::S_OK
    })
    .unwrap();
    assert!(decoded.is_disjoint(), "any non-zero flag is disjoint");
    bytes[8..12].copy_from_slice(&2u32.to_le_bytes());
    let decoded = tm::read_timer_range_nonblocking(|out| {
        *out = bytes;
        tm::S_OK
    })
    .unwrap();
    assert!(decoded.is_disjoint(), "the flag is a BOOL, not an enum");
    assert_eq!(
        tm::read_timer_range_nonblocking(|_| tm::S_FALSE),
        None,
        "an unready range reports nothing"
    );
}

#[test]
fn debug_marker_conversions_follow_the_oracle() {
    assert_eq!(dbg::bgra_from_color([0.0, 0.0, 0.0, 0.0]), 0);
    assert_eq!(
        dbg::bgra_from_color([1.0, 0.0, 0.0, 1.0]),
        0xffff_0000,
        "alpha from color[3], red from color[0], packed 0xAARRGGBB"
    );
    assert_eq!(dbg::bgra_from_color([0.0, 1.0, 0.0, 1.0]), 0xff00_ff00);
    assert_eq!(dbg::bgra_from_color([0.0, 0.0, 1.0, 1.0]), 0xff00_00ff);
    assert_eq!(
        dbg::bgra_from_color([0.5, 0.5, 0.5, 0.5]),
        0x7f7f_7f7f,
        "0.5 * 255 truncates to 127"
    );
    assert_eq!(
        dbg::bgra_from_color([f32::NAN, 0.0, 0.0, 0.0]),
        0,
        "the float-to-int cast of NaN saturates to zero"
    );

    assert_eq!(dbg::utf8_to_wide_64(b""), [0u16; dbg::WIDE_LEN]);
    let wide = dbg::utf8_to_wide_64(b"abc");
    assert_eq!(&wide[..4], &[0x61, 0x62, 0x63, 0]);
    assert_eq!(
        &dbg::utf8_to_wide_64(b"\xef\xbb\xbfa")[..2],
        &[0x61, 0],
        "a UTF-8 BOM is stripped"
    );
    assert_eq!(
        &dbg::utf8_to_wide_64("é".as_bytes())[..2],
        &[0xe9, 0],
        "a two-byte sequence becomes one UTF-16 unit"
    );
    assert_eq!(
        &dbg::utf8_to_wide_64("😀".as_bytes())[..3],
        &[0xd83d, 0xde00, 0],
        "an astral character becomes a surrogate pair"
    );
    assert_eq!(
        &dbg::utf8_to_wide_64(b"\xffa")[..3],
        &[0xfffd, 0x61, 0],
        "an invalid byte becomes U+FFFD and decoding continues"
    );
    let wide = dbg::utf8_to_wide_64(&[b'a'; 70]);
    assert_eq!(wide[62], 0x61);
    assert_eq!(wide[63], 0, "the result is truncated to 63 units plus NUL");
}

#[test]
fn object_registry_and_reset_plan_follow_the_oracle() {
    let (a, b, c) = (ptr(0x10), ptr(0x20), ptr(0x30));
    let mut registry = rb::ObjRegistry::new();
    assert!(registry.is_empty());
    assert_eq!(registry.len(), 0);
    registry.register(rb::ObjKind::VertexBuffer, a);
    registry.register(rb::ObjKind::Texture2d, b);
    registry.register(rb::ObjKind::Texture3d, c);
    assert_eq!(registry.len(), 3);
    let order: Vec<_> = registry
        .iter_rev()
        .map(|entry| (entry.kind, entry.ptr))
        .collect();
    assert_eq!(
        order,
        vec![
            (rb::ObjKind::Texture3d, c),
            (rb::ObjKind::Texture2d, b),
            (rb::ObjKind::VertexBuffer, a),
        ],
        "the release and rebuild passes see the newest object first"
    );
    assert!(registry.unregister(b));
    assert!(
        !registry.unregister(b),
        "a second unregister reports the entry was gone"
    );
    assert_eq!(registry.len(), 2);
    assert_eq!(registry.iter_rev().next().map(|entry| entry.ptr), Some(c));
    assert_eq!(
        rb::reverse_creation_order(&[
            rb::ObjEntry {
                kind: rb::ObjKind::Timer,
                ptr: a
            },
            rb::ObjEntry {
                kind: rb::ObjKind::SwapChain,
                ptr: b
            },
        ])
        .iter()
        .map(|entry| entry.kind)
        .collect::<Vec<_>>(),
        vec![rb::ObjKind::SwapChain, rb::ObjKind::Timer]
    );

    // The discriminants are C's enum values, so a registry dump matches.
    assert_eq!(rb::ObjKind::VertexBuffer as u8, 0);
    assert_eq!(rb::ObjKind::Texture2d as u8, 2);
    assert_eq!(rb::ObjKind::SwapChain as u8, 9);
    assert_eq!(rb::ObjKind::Duplicator as u8, 8);
    assert_eq!(rb::ObjKind::Timer as u8, 10);
    assert_eq!(rb::ObjKind::Texture3d as u8, 12);

    assert!(rb::is_device_lost(rb::DXGI_ERROR_DEVICE_REMOVED));
    assert!(rb::is_device_lost(rb::DXGI_ERROR_DEVICE_RESET));
    assert!(!rb::is_device_lost(0));
    assert!(!rb::is_device_lost(1));
    assert!(
        !rb::is_device_lost(0x887a_0006u32 as i32),
        "DXGI_ERROR_DEVICE_HUNG is not rebuilt"
    );

    let plan = rb::reset_plan();
    assert!(plan.clear_render_target && plan.clear_zstencil);
    assert_eq!(plan.render_side, 0);
    assert!(plan.clear_textures && plan.clear_samplers);
    assert!(plan.clear_bindings && plan.clear_last_bindings);
    assert!(plan.reset_pipeline_state && plan.clear_swap_chain);
    assert_eq!(plan.topology, rb::D3D11_PRIMITIVE_TOPOLOGY_UNDEFINED);
    assert!(plan.mark_states_changed && plan.clear_state_objects);

    assert_eq!(
        rb::LOG_REBUILDING.to_str().unwrap(),
        "Device Remove/Reset!  Rebuilding all assets..."
    );
    assert_eq!(
        rb::LOG_REBUILD_FAILED.to_str().unwrap(),
        "Failed to recreate D3D11: %s"
    );
    assert_eq!(
        rb::LOG_REBUILD_FAILED_HR.to_str().unwrap(),
        "Failed to recreate D3D11: %s (%08lX)"
    );
    assert_eq!(
        rb::ERR_CREATE_DEVICE.to_str().unwrap(),
        "Failed to create device"
    );
}

#[test]
fn texture_type_gates_follow_the_oracle() {
    assert_eq!(tp::texture_kind(tp::GS_TEXTURE_3D), tp::TextureKind::ThreeD);
    assert_eq!(tp::texture_kind(tp::GS_TEXTURE_2D), tp::TextureKind::TwoD);
    assert_eq!(
        tp::texture_kind(tp::GS_TEXTURE_CUBE),
        tp::TextureKind::TwoD,
        "a cube is the 2D object"
    );
    assert_eq!(tp::cube_size(tp::GS_TEXTURE_CUBE, 16), 16);
    assert_eq!(tp::cube_size(tp::GS_TEXTURE_2D, 16), 0);
    assert_eq!(
        tp::cube_format(tp::GS_TEXTURE_CUBE, tp::GS_BGRA),
        tp::GS_BGRA
    );
    assert_eq!(
        tp::cube_format(tp::GS_TEXTURE_3D, tp::GS_BGRA),
        tp::GS_UNKNOWN
    );
    assert_eq!(vp::volume_extent(vp::GS_TEXTURE_3D, 7), 7);
    assert_eq!(vp::volume_extent(vp::GS_TEXTURE_2D, 7), 0);
    assert_eq!(
        vp::volume_format(vp::GS_TEXTURE_3D, vp::GS_BGRA),
        vp::GS_BGRA
    );
    assert_eq!(
        vp::volume_format(vp::GS_TEXTURE_2D, vp::GS_BGRA),
        vp::GS_UNKNOWN
    );

    assert_eq!(
        tp::LOG_SET_CUBE_NOT_CUBE.to_str().unwrap(),
        "device_set_cube_render_target (D3D11): texture is not a cube texture"
    );
    assert_eq!(
        tp::LOG_CUBETEXTURE_CREATE_FAILED.to_str().unwrap(),
        "device_cubetexture_create (D3D11): %s (%08lX)"
    );
    assert_eq!(
        tp::LOG_CUBETEXTURE_CREATE_FAILED_MESSAGE.to_str().unwrap(),
        "device_cubetexture_create (D3D11): %s"
    );
    assert_eq!(
        tp::LOG_VOLTEXTURE_CREATE_FAILED.to_str().unwrap(),
        "device_voltexture_create (D3D11): %s (%08lX)"
    );
    assert_eq!(
        tp::LOG_VOLTEXTURE_CREATE_FAILED_MESSAGE.to_str().unwrap(),
        "device_voltexture_create (D3D11): %s"
    );
    assert_eq!(
        tp::LOG_TIMER_CREATE_FAILED.to_str().unwrap(),
        "device_timer_create (D3D11): %s (%08lX)"
    );
    assert_eq!(
        tp::LOG_TIMER_RANGE_CREATE_FAILED.to_str().unwrap(),
        "device_timer_range_create (D3D11): %s (%08lX)"
    );
    assert_eq!(
        tp::ERR_CREATE_CUBE_RTV.to_str().unwrap(),
        "Failed to create cube RTV"
    );
    assert_eq!(
        tp::ERR_CREATE_LINEAR_CUBE_RTV.to_str().unwrap(),
        "Failed to create linear cube RTV"
    );
    assert_eq!(
        tp::ERR_CREATE_3D_TEXTURE.to_str().unwrap(),
        "Failed to create 3D texture"
    );
    assert_eq!(
        tp::ERR_CREATE_3D_SRV.to_str().unwrap(),
        "Failed to create 3D SRV"
    );
    assert_eq!(
        tp::ERR_CREATE_LINEAR_3D_SRV.to_str().unwrap(),
        "Failed to create linear 3D SRV"
    );
    assert_eq!(
        tp::ERR_CREATE_TIMER.to_str().unwrap(),
        "Failed to create timer"
    );
    assert_eq!(
        tp::LOG_REBUILD_SHARED_TEXTURE_FAILED.to_str().unwrap(),
        "Failed to rebuild shared texture: 0x%08lX"
    );
}

#[test]
fn extras_luid_and_capture_plan_follow_the_oracle() {
    assert_eq!(ep::pack_dxgi_luid(0, 0), 0);
    assert_eq!(
        ep::pack_dxgi_luid(0x89ab_cdef, 0x0123_4567),
        0x0123_4567_89ab_cdef
    );
    assert_eq!(ep::pack_dxgi_luid(1, 0), 1);
    assert_eq!(ep::pack_dxgi_luid(0, -1), 0xffff_ffff_0000_0000);
    assert_eq!(ep::pack_dxgi_luid(0xffff_ffff, -2), 0xffff_fffe_ffff_ffff);

    assert_eq!(ep::DuplicatorCaptureMode::Unavailable as i32, 0);
    assert_eq!(ep::DuplicatorCaptureMode::DirectSameAdapter as i32, 1);
    assert_eq!(
        ep::DuplicatorCaptureMode::CoLocatedCrossAdapterRing as i32,
        2
    );
    assert_eq!(ep::K_DUPLICATOR_OFFLOAD_RING_CAPACITY, 3);

    #[cfg(target_pointer_width = "64")]
    {
        assert_eq!(std::mem::size_of::<ep::DuplicatorCaptureMode>(), 4);
        assert_eq!(std::mem::size_of::<ep::DuplicatorCapturePlan>(), 24);
        assert_eq!(std::mem::offset_of!(ep::DuplicatorCapturePlan, mode), 0);
        assert_eq!(
            std::mem::offset_of!(ep::DuplicatorCapturePlan, owner_adapter_index),
            4
        );
        assert_eq!(
            std::mem::offset_of!(ep::DuplicatorCapturePlan, owner_adapter_luid),
            8
        );
        assert_eq!(
            std::mem::offset_of!(ep::DuplicatorCapturePlan, ring_capacity),
            16
        );
        assert_eq!(
            std::mem::offset_of!(ep::DuplicatorCapturePlan, requires_cross_adapter_ring),
            20
        );
        assert_eq!(std::mem::size_of::<ep::Luid>(), 8);
        assert_eq!(std::mem::size_of::<ep::DxgiAdapterDesc1>(), 312);
        assert_eq!(std::mem::offset_of!(ep::DxgiAdapterDesc1, vendor_id), 256);
        assert_eq!(
            std::mem::offset_of!(ep::DxgiAdapterDesc1, adapter_luid),
            296
        );
        assert_eq!(std::mem::offset_of!(ep::DxgiAdapterDesc1, flags), 304);
    }

    let owner_luid = 0x1111_2222_3333_4444u64;
    let obs_luid = 0xaaaa_bbbb_cccc_ddddu64;

    // A zero owner LUID is unavailable and zeroes every field, even for a
    // valid index and cross-adapter support.
    let unavailable = ep::DuplicatorCapturePlan {
        mode: ep::DuplicatorCaptureMode::Unavailable,
        owner_adapter_index: 0,
        owner_adapter_luid: 0,
        ring_capacity: 0,
        requires_cross_adapter_ring: false,
    };
    assert_eq!(
        ep::select_duplicator_capture_plan(obs_luid, 5, 0, true),
        unavailable
    );

    // An unknown OBS LUID captures directly on the owner adapter.
    let direct = ep::DuplicatorCapturePlan {
        mode: ep::DuplicatorCaptureMode::DirectSameAdapter,
        owner_adapter_index: 2,
        owner_adapter_luid: owner_luid,
        ring_capacity: 0,
        requires_cross_adapter_ring: false,
    };
    assert_eq!(
        ep::select_duplicator_capture_plan(0, 2, owner_luid, true),
        direct
    );

    // Matching LUIDs use the direct path regardless of cross-adapter support.
    assert_eq!(
        ep::select_duplicator_capture_plan(owner_luid, 2, owner_luid, false),
        direct
    );
    assert_eq!(
        ep::select_duplicator_capture_plan(owner_luid, 2, owner_luid, true),
        direct
    );

    // A different owner needs the co-located ring when supported...
    assert_eq!(
        ep::select_duplicator_capture_plan(obs_luid, 3, owner_luid, true),
        ep::DuplicatorCapturePlan {
            mode: ep::DuplicatorCaptureMode::CoLocatedCrossAdapterRing,
            owner_adapter_index: 3,
            owner_adapter_luid: owner_luid,
            ring_capacity: ep::K_DUPLICATOR_OFFLOAD_RING_CAPACITY,
            requires_cross_adapter_ring: true,
        }
    );

    // ...and is unavailable, keeping index and LUID, when it is not.
    assert_eq!(
        ep::select_duplicator_capture_plan(obs_luid, 3, owner_luid, false),
        ep::DuplicatorCapturePlan {
            mode: ep::DuplicatorCaptureMode::Unavailable,
            owner_adapter_index: 3,
            owner_adapter_luid: owner_luid,
            ring_capacity: 0,
            requires_cross_adapter_ring: false,
        }
    );
}

#[test]
fn extras_rotation_and_monitor_info_follow_the_oracle() {
    assert_eq!(
        (
            ep::DXGI_MODE_ROTATION_UNSPECIFIED,
            ep::DXGI_MODE_ROTATION_IDENTITY,
        ),
        (0, 1)
    );
    assert_eq!(ep::DXGI_MODE_ROTATION_ROTATE90, 2);
    assert_eq!(ep::DXGI_MODE_ROTATION_ROTATE180, 3);
    assert_eq!(ep::DXGI_MODE_ROTATION_ROTATE270, 4);
    assert_eq!(ep::rotation_degrees(ep::DXGI_MODE_ROTATION_UNSPECIFIED), 0);
    assert_eq!(ep::rotation_degrees(ep::DXGI_MODE_ROTATION_IDENTITY), 0);
    assert_eq!(ep::rotation_degrees(ep::DXGI_MODE_ROTATION_ROTATE90), 90);
    assert_eq!(ep::rotation_degrees(ep::DXGI_MODE_ROTATION_ROTATE180), 180);
    assert_eq!(ep::rotation_degrees(ep::DXGI_MODE_ROTATION_ROTATE270), 270);
    assert_eq!(ep::rotation_degrees(99), 0);
    assert_eq!(ep::rotation_degrees(-1), 0);

    assert_eq!(std::mem::size_of::<ep::gs_monitor_info>(), 20);
    assert_eq!(
        std::mem::offset_of!(ep::gs_monitor_info, rotation_degrees),
        0
    );
    assert_eq!(std::mem::offset_of!(ep::gs_monitor_info, x), 4);
    assert_eq!(std::mem::offset_of!(ep::gs_monitor_info, y), 8);
    assert_eq!(std::mem::offset_of!(ep::gs_monitor_info, cx), 12);
    assert_eq!(std::mem::offset_of!(ep::gs_monitor_info, cy), 16);
    assert_eq!(std::mem::size_of::<ep::Rect>(), 16);
    #[cfg(target_pointer_width = "64")]
    {
        assert_eq!(std::mem::size_of::<ep::DxgiOutputDesc>(), 96);
        assert_eq!(
            std::mem::offset_of!(ep::DxgiOutputDesc, desktop_coordinates),
            64
        );
        assert_eq!(
            std::mem::offset_of!(ep::DxgiOutputDesc, attached_to_desktop),
            80
        );
        assert_eq!(std::mem::offset_of!(ep::DxgiOutputDesc, rotation), 84);
        assert_eq!(std::mem::offset_of!(ep::DxgiOutputDesc, monitor), 88);
    }
    #[cfg(target_pointer_width = "32")]
    {
        assert_eq!(std::mem::size_of::<ep::DxgiOutputDesc>(), 92);
        assert_eq!(
            std::mem::offset_of!(ep::DxgiOutputDesc, desktop_coordinates),
            64
        );
        assert_eq!(
            std::mem::offset_of!(ep::DxgiOutputDesc, attached_to_desktop),
            80
        );
        assert_eq!(std::mem::offset_of!(ep::DxgiOutputDesc, rotation), 84);
        assert_eq!(std::mem::offset_of!(ep::DxgiOutputDesc, monitor), 88);
    }

    let rotated = ep::DxgiOutputDesc {
        device_name: [0; 32],
        desktop_coordinates: ep::Rect {
            left: -1920,
            top: 100,
            right: 0,
            bottom: 1180,
        },
        attached_to_desktop: 1,
        rotation: ep::DXGI_MODE_ROTATION_ROTATE90,
        monitor: ptr(0x1000),
    };
    assert_eq!(
        ep::monitor_info_from_output_desc(&rotated),
        ep::gs_monitor_info {
            rotation_degrees: 90,
            x: -1920,
            y: 100,
            cx: 1920,
            cy: 1080,
        }
    );

    let unscaled = ep::DxgiOutputDesc {
        device_name: [0; 32],
        desktop_coordinates: ep::Rect {
            left: 0,
            top: 0,
            right: 2560,
            bottom: 1440,
        },
        attached_to_desktop: 1,
        rotation: ep::DXGI_MODE_ROTATION_IDENTITY,
        monitor: ptr(0x2000),
    };
    assert_eq!(
        ep::monitor_info_from_output_desc(&unscaled),
        ep::gs_monitor_info {
            rotation_degrees: 0,
            x: 0,
            y: 0,
            cx: 2560,
            cy: 1440,
        }
    );
}

#[test]
fn extras_acquire_classification_and_cursor_only_frame_follow_the_oracle() {
    assert_eq!(ep::S_OK, 0);
    assert_eq!(ep::DXGI_ERROR_NOT_FOUND, 0x887a_0002u32 as i32);
    assert_eq!(ep::DXGI_ERROR_ACCESS_LOST, 0x887a_0026u32 as i32);
    assert_eq!(ep::DXGI_ERROR_WAIT_TIMEOUT, 0x887a_0027u32 as i32);

    assert_eq!(
        ep::classify_acquire_result(ep::S_OK),
        ep::AcquireOutcome::Frame
    );
    assert_eq!(ep::classify_acquire_result(1), ep::AcquireOutcome::Frame);
    assert_eq!(
        ep::classify_acquire_result(ep::DXGI_ERROR_ACCESS_LOST),
        ep::AcquireOutcome::AccessLost
    );
    assert_eq!(
        ep::classify_acquire_result(ep::DXGI_ERROR_WAIT_TIMEOUT),
        ep::AcquireOutcome::WaitTimeout
    );
    assert_eq!(
        ep::classify_acquire_result(ep::DXGI_ERROR_NOT_FOUND),
        ep::AcquireOutcome::Failed
    );
    assert_eq!(
        ep::classify_acquire_result(0x8007_0005u32 as i32),
        ep::AcquireOutcome::Failed
    );

    assert_eq!(std::mem::size_of::<ep::DxgiOutduplPointerPosition>(), 12);
    assert_eq!(std::mem::offset_of!(ep::DxgiOutduplPointerPosition, x), 0);
    assert_eq!(std::mem::offset_of!(ep::DxgiOutduplPointerPosition, y), 4);
    assert_eq!(
        std::mem::offset_of!(ep::DxgiOutduplPointerPosition, visible),
        8
    );
    assert_eq!(std::mem::size_of::<ep::DxgiOutduplFrameInfo>(), 48);
    assert_eq!(
        std::mem::offset_of!(ep::DxgiOutduplFrameInfo, last_present_time),
        0
    );
    assert_eq!(
        std::mem::offset_of!(ep::DxgiOutduplFrameInfo, last_mouse_update_time),
        8
    );
    assert_eq!(
        std::mem::offset_of!(ep::DxgiOutduplFrameInfo, accumulated_frames),
        16
    );
    assert_eq!(
        std::mem::offset_of!(ep::DxgiOutduplFrameInfo, rects_coalesced),
        20
    );
    assert_eq!(
        std::mem::offset_of!(ep::DxgiOutduplFrameInfo, protected_content_masked_out),
        24
    );
    assert_eq!(
        std::mem::offset_of!(ep::DxgiOutduplFrameInfo, pointer_position),
        28
    );
    assert_eq!(
        std::mem::offset_of!(ep::DxgiOutduplFrameInfo, total_metadata_buffer_size),
        40
    );
    assert_eq!(
        std::mem::offset_of!(ep::DxgiOutduplFrameInfo, pointer_shape_buffer_size),
        44
    );

    let mut info = ep::DxgiOutduplFrameInfo {
        last_present_time: 0,
        last_mouse_update_time: 0,
        accumulated_frames: 0,
        rects_coalesced: 0,
        protected_content_masked_out: 0,
        pointer_position: ep::DxgiOutduplPointerPosition::default(),
        total_metadata_buffer_size: 0,
        pointer_shape_buffer_size: 0,
    };
    assert!(!ep::is_cursor_only_frame(&info, false));
    assert!(ep::is_cursor_only_frame(&info, true));
    info.last_present_time = 1;
    assert!(!ep::is_cursor_only_frame(&info, true));
    info.last_present_time = 0;
    info.accumulated_frames = 1;
    assert!(!ep::is_cursor_only_frame(&info, true));
    info.last_present_time = 1234;
    info.accumulated_frames = 2;
    assert!(!ep::is_cursor_only_frame(&info, true));
    assert!(!ep::is_cursor_only_frame(&info, false));
}

#[test]
fn extras_color_space_and_generalize_format_follow_the_oracle() {
    assert_eq!(ep::GS_CS_SRGB, 0);
    assert_eq!(ep::GS_CS_SRGB_16F, 1);
    assert_eq!(ep::GS_CS_709_EXTENDED, 2);
    assert_eq!(ep::GS_CS_709_SCRGB, 3);

    assert_eq!(
        ep::duplicator_color_space(true, ep::DXGI_FORMAT_B8G8R8A8_UNORM),
        ep::GS_CS_709_SCRGB
    );
    assert_eq!(
        ep::duplicator_color_space(true, ep::DXGI_FORMAT_R16G16B16A16_FLOAT),
        ep::GS_CS_709_SCRGB,
        "HDR wins over the source format"
    );
    assert_eq!(
        ep::duplicator_color_space(false, ep::DXGI_FORMAT_R16G16B16A16_FLOAT),
        ep::GS_CS_SRGB_16F
    );
    assert_eq!(
        ep::duplicator_color_space(false, ep::DXGI_FORMAT_B8G8R8A8_UNORM),
        ep::GS_CS_SRGB
    );
    assert_eq!(
        ep::duplicator_color_space(false, ep::DXGI_FORMAT_NV12),
        ep::GS_CS_SRGB
    );

    assert_eq!(ep::generalize_format(ep::GS_RGBA_UNORM), ep::GS_RGBA);
    assert_eq!(ep::generalize_format(ep::GS_BGRX_UNORM), ep::GS_BGRX);
    assert_eq!(ep::generalize_format(ep::GS_BGRA_UNORM), ep::GS_BGRA);
    for format in [
        ep::GS_UNKNOWN,
        ep::GS_R8,
        ep::GS_BGRA,
        ep::GS_R8G8,
        ep::GS_RG16,
        ep::GS_R16,
    ] {
        assert_eq!(ep::generalize_format(format), format);
    }
}

#[test]
fn extras_fast_clear_follows_the_oracle() {
    assert_eq!(ep::NVIDIA_VENDOR_ID, 0x10de);
    assert_eq!((ep::WARP_VENDOR_ID, ep::WARP_DEVICE_ID), (0x1414, 0x8c));
    assert_eq!(ep::D3D11_FEATURE_D3D11_OPTIONS, 5);
    assert_eq!(std::mem::size_of::<ep::D3d11FeatureDataD3d11Options>(), 56);
    assert_eq!(
        std::mem::offset_of!(ep::D3d11FeatureDataD3d11Options, output_merger_logic_op),
        0
    );
    assert_eq!(
        std::mem::offset_of!(ep::D3d11FeatureDataD3d11Options, extended_resource_sharing),
        52
    );
    let options = ep::D3d11FeatureDataD3d11Options {
        extended_resource_sharing: 1,
        ..Default::default()
    };
    assert_eq!(options.extended_resource_sharing, 1);
    assert_eq!(options.output_merger_logic_op, 0);

    let version = |aa: u64, bb: u64, cc: u64, dd: u64| (aa << 48) | (bb << 32) | (cc << 16) | dd;
    assert!(ep::fast_clear_supported(0x1002, 0), "AMD always qualifies");
    assert!(
        ep::fast_clear_supported(0x8086, 0),
        "Intel always qualifies"
    );
    assert!(!ep::fast_clear_supported(ep::NVIDIA_VENDOR_ID, 0));
    assert!(ep::fast_clear_supported(
        ep::NVIDIA_VENDOR_ID,
        version(31, 0, 15, 2737)
    ));
    assert!(ep::fast_clear_supported(
        ep::NVIDIA_VENDOR_ID,
        version(32, 0, 15, 2737)
    ));
    assert!(ep::fast_clear_supported(
        ep::NVIDIA_VENDOR_ID,
        version(31, 0xffff, 15, 2737)
    ));
    assert!(ep::fast_clear_supported(
        ep::NVIDIA_VENDOR_ID,
        version(31, 0, 16, 2737)
    ));
    assert!(ep::fast_clear_supported(
        ep::NVIDIA_VENDOR_ID,
        version(31, 0, 15, 2738)
    ));
    assert!(!ep::fast_clear_supported(
        ep::NVIDIA_VENDOR_ID,
        version(30, 0xffff, 0xffff, 0xffff)
    ));
    assert!(!ep::fast_clear_supported(
        ep::NVIDIA_VENDOR_ID,
        version(31, 0, 14, 0xffff)
    ));
    assert!(!ep::fast_clear_supported(
        ep::NVIDIA_VENDOR_ID,
        version(31, 0, 15, 2736)
    ));
    assert!(!ep::fast_clear_supported(
        ep::NVIDIA_VENDOR_ID,
        version(31, 0, 15, 0)
    ));
    assert!(!ep::fast_clear_supported(
        ep::NVIDIA_VENDOR_ID,
        version(0, 0xffff, 0xffff, 0xffff)
    ));
}

#[test]
fn extras_check_format_supported_follows_the_oracle() {
    assert_eq!(ep::D3D11_FORMAT_SUPPORT_TEXTURE2D, 0x20);
    assert_eq!(ep::D3D11_FORMAT_SUPPORT_RENDER_TARGET, 0x4000);
    let both = ep::D3D11_FORMAT_SUPPORT_TEXTURE2D | ep::D3D11_FORMAT_SUPPORT_RENDER_TARGET;
    assert!(ep::check_format_supported(ep::S_OK, both, both));
    assert!(ep::check_format_supported(1, both | 0x1, both));
    assert!(!ep::check_format_supported(
        0x8007_0057u32 as i32,
        both,
        both
    ));
    assert!(!ep::check_format_supported(
        ep::S_OK,
        ep::D3D11_FORMAT_SUPPORT_TEXTURE2D,
        both
    ));
    assert!(!ep::check_format_supported(
        ep::S_OK,
        ep::D3D11_FORMAT_SUPPORT_RENDER_TARGET,
        both
    ));
    assert!(!ep::check_format_supported(ep::S_OK, 0, both));
}

#[test]
fn extras_nv12_feature_gate_follows_the_oracle() {
    // WARP is rejected before the device1/sharing checks.
    assert_eq!(
        ep::nv12_feature_gate(
            ep::WARP_VENDOR_ID,
            ep::WARP_DEVICE_ID,
            true,
            true,
            true,
            true,
            false,
            true
        ),
        (false, false)
    );
    // Only the exact WARP vendor/device pair is excluded.
    assert_eq!(
        ep::nv12_feature_gate(
            ep::WARP_VENDOR_ID,
            ep::WARP_DEVICE_ID + 1,
            true,
            true,
            true,
            true,
            false,
            true
        ),
        (true, true)
    );
    // Each device capability gate disables both formats.
    assert_eq!(
        ep::nv12_feature_gate(0x1002, 1, false, true, true, true, false, true),
        (false, false)
    );
    assert_eq!(
        ep::nv12_feature_gate(0x1002, 1, true, false, true, true, false, true),
        (false, false)
    );
    assert_eq!(
        ep::nv12_feature_gate(0x1002, 1, true, true, false, true, false, true),
        (false, false)
    );
    // NV12 needs format support and no bad-output probe; P010 additionally
    // needs its own format support and never outlives NV12.
    assert_eq!(
        ep::nv12_feature_gate(0x1002, 1, true, true, true, true, false, true),
        (true, true)
    );
    assert_eq!(
        ep::nv12_feature_gate(0x1002, 1, true, true, true, true, true, true),
        (false, false)
    );
    assert_eq!(
        ep::nv12_feature_gate(0x1002, 1, true, true, true, false, false, true),
        (false, false)
    );
    assert_eq!(
        ep::nv12_feature_gate(0x1002, 1, true, true, true, true, false, false),
        (true, false)
    );
    assert_eq!(
        ep::nv12_feature_gate(
            ep::NVIDIA_VENDOR_ID,
            0x2684,
            true,
            true,
            true,
            true,
            false,
            true
        ),
        (true, true)
    );
}

#[test]
fn extras_texture_constants_and_descriptor_layout_match_the_c_headers() {
    assert_eq!(
        (
            ep::GS_UNKNOWN,
            ep::GS_R8,
            ep::GS_RGBA,
            ep::GS_BGRX,
            ep::GS_BGRA,
        ),
        (0, 2, 3, 4, 5)
    );
    assert_eq!((ep::GS_R16, ep::GS_R8G8, ep::GS_RG16), (8, 18, 22));
    assert_eq!(
        (ep::GS_RGBA_UNORM, ep::GS_BGRX_UNORM, ep::GS_BGRA_UNORM),
        (19, 20, 21)
    );
    assert_eq!(
        (ep::GS_BUILD_MIPMAPS, ep::GS_DYNAMIC, ep::GS_RENDER_TARGET),
        (1, 2, 4)
    );
    assert_eq!((ep::GS_SHARED_TEX, ep::GS_SHARED_KM_TEX), (32, 64));
    assert_eq!(
        (
            ep::DXGI_FORMAT_R16G16B16A16_FLOAT,
            ep::DXGI_FORMAT_R16G16_UNORM,
            ep::DXGI_FORMAT_R8G8_UNORM,
            ep::DXGI_FORMAT_R8_UNORM,
        ),
        (10, 35, 49, 61)
    );
    assert_eq!(
        (
            ep::DXGI_FORMAT_B8G8R8A8_UNORM,
            ep::DXGI_FORMAT_NV12,
            ep::DXGI_FORMAT_P010,
        ),
        (87, 103, 104)
    );
    assert_eq!(
        (ep::D3D11_BIND_SHADER_RESOURCE, ep::D3D11_BIND_RENDER_TARGET),
        (0x8, 0x20)
    );
    assert_eq!(
        (
            ep::D3D11_USAGE_DEFAULT,
            ep::D3D11_USAGE_DYNAMIC,
            ep::D3D11_CPU_ACCESS_WRITE,
        ),
        (0, 2, 0x1_0000)
    );
    assert_eq!(
        (
            ep::D3D11_RESOURCE_MISC_SHARED,
            ep::D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX,
            ep::D3D11_RESOURCE_MISC_GDI_COMPATIBLE,
            ep::D3D11_RESOURCE_MISC_SHARED_NTHANDLE,
        ),
        (0x2, 0x100, 0x200, 0x800)
    );
    assert_eq!(ep::GS_INVALID_HANDLE, u32::MAX);

    assert_eq!(std::mem::size_of::<ep::DxgiSampleDesc>(), 8);
    assert_eq!(std::mem::size_of::<ep::D3d11Texture2DDesc>(), 44);
    assert_eq!(std::mem::offset_of!(ep::D3d11Texture2DDesc, format), 16);
    assert_eq!(
        std::mem::offset_of!(ep::D3d11Texture2DDesc, sample_desc),
        20
    );
    assert_eq!(std::mem::offset_of!(ep::D3d11Texture2DDesc, usage), 28);
    assert_eq!(std::mem::offset_of!(ep::D3d11Texture2DDesc, bind_flags), 32);
    assert_eq!(
        std::mem::offset_of!(ep::D3d11Texture2DDesc, cpu_access_flags),
        36
    );
    assert_eq!(std::mem::offset_of!(ep::D3d11Texture2DDesc, misc_flags), 40);
}

#[test]
fn extras_planar_texture_descriptors_follow_the_oracle() {
    let nv12 = ep::planar_texture2d_desc(1920, 1080, ep::GS_R8, 1, 0);
    assert_eq!(
        nv12,
        ep::D3d11Texture2DDesc {
            width: 1920,
            height: 1080,
            mip_levels: 1,
            array_size: 1,
            format: ep::DXGI_FORMAT_NV12,
            sample_desc: ep::DxgiSampleDesc {
                count: 1,
                quality: 0,
            },
            usage: ep::D3D11_USAGE_DEFAULT,
            bind_flags: ep::D3D11_BIND_SHADER_RESOURCE,
            cpu_access_flags: 0,
            misc_flags: 0,
        }
    );

    let p010 = ep::planar_texture2d_desc(640, 480, ep::GS_R16, 1, 0);
    assert_eq!(
        (p010.width, p010.height, p010.format),
        (640, 480, ep::DXGI_FORMAT_P010)
    );
    assert_eq!(p010.mip_levels, 1);
    assert_eq!(p010.array_size, 1);
    assert_eq!(p010.bind_flags, ep::D3D11_BIND_SHADER_RESOURCE);

    // GS_RENDER_TARGET adds the render-target bind; the shared flags keep
    // C's keyed-mutex-over-shared precedence; GS_DYNAMIC switches the usage
    // and adds CPU write access.
    let shared = ep::planar_texture2d_desc(
        64,
        64,
        ep::GS_R8,
        3,
        ep::GS_RENDER_TARGET | ep::GS_DYNAMIC | ep::GS_SHARED_TEX,
    );
    assert_eq!(shared.mip_levels, 3);
    assert_eq!(
        shared.bind_flags,
        ep::D3D11_BIND_SHADER_RESOURCE | ep::D3D11_BIND_RENDER_TARGET
    );
    assert_eq!(shared.usage, ep::D3D11_USAGE_DYNAMIC);
    assert_eq!(shared.cpu_access_flags, ep::D3D11_CPU_ACCESS_WRITE);
    assert_eq!(shared.misc_flags, ep::D3D11_RESOURCE_MISC_SHARED);

    let km = ep::planar_texture2d_desc(
        64,
        64,
        ep::GS_R8,
        1,
        ep::GS_SHARED_TEX | ep::GS_SHARED_KM_TEX,
    );
    assert_eq!(km.misc_flags, ep::D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX);
    assert_eq!(km.usage, ep::D3D11_USAGE_DEFAULT);
    assert_eq!(km.cpu_access_flags, 0);

    let mipmapped = ep::planar_texture2d_desc(64, 64, ep::GS_R8, 4, ep::GS_BUILD_MIPMAPS);
    assert_eq!(mipmapped.mip_levels, 0, "GS_BUILD_MIPMAPS lets D3D pick");
    assert_eq!(mipmapped.misc_flags, 0);
}

#[test]
fn extras_paired_rebuild_dispatch_follows_the_oracle() {
    // C's object walk (`d3d11-rebuild.cpp.hpp:525-532`): no partner takes
    // the plain `Rebuild`, a live chroma plane is skipped because
    // `RebuildPaired_Y` rebuilds it, and a live luma plane runs
    // `RebuildPaired_Y`.
    assert_eq!(
        tp::paired_rebuild_action(false, false, false),
        tp::PairedRebuildAction::Plain,
        "unpaired 2D texture"
    );
    assert_eq!(
        tp::paired_rebuild_action(true, true, false),
        tp::PairedRebuildAction::Plain,
        "an orphan chroma plane falls back to the plain rebuild"
    );
    assert_eq!(
        tp::paired_rebuild_action(false, true, false),
        tp::PairedRebuildAction::Plain,
        "an orphan luma plane falls back to the plain rebuild"
    );
    assert_eq!(
        tp::paired_rebuild_action(true, true, true),
        tp::PairedRebuildAction::Skip,
        "a live pair's chroma plane is skipped"
    );
    assert_eq!(
        tp::paired_rebuild_action(false, true, true),
        tp::PairedRebuildAction::RebuildPairedY,
        "a live pair's luma plane rebuilds both planes"
    );
    assert_eq!(
        tp::paired_rebuild_action(false, false, true),
        tp::PairedRebuildAction::Plain,
        "a partner without `two_plane` keeps the plain path"
    );
}

#[test]
fn extras_gdi_texture_descriptor_and_uv_fields_follow_the_oracle() {
    assert_eq!(
        ep::gdi_texture2d_desc(4, 3),
        ep::D3d11Texture2DDesc {
            width: 4,
            height: 3,
            mip_levels: 1,
            array_size: 1,
            format: ep::DXGI_FORMAT_B8G8R8A8_UNORM,
            sample_desc: ep::DxgiSampleDesc {
                count: 1,
                quality: 0,
            },
            usage: ep::D3D11_USAGE_DEFAULT,
            bind_flags: ep::D3D11_BIND_SHADER_RESOURCE | ep::D3D11_BIND_RENDER_TARGET,
            cpu_access_flags: 0,
            misc_flags: ep::D3D11_RESOURCE_MISC_GDI_COMPATIBLE,
        }
    );

    let nv12_y = ep::planar_texture2d_desc(1920, 1080, ep::GS_R8, 1, 0);
    assert_eq!(
        ep::uv_texture_fields(&nv12_y, 0),
        (ep::GS_R8G8, ep::DXGI_FORMAT_R8G8_UNORM, 960, 540, true)
    );
    let p010_y = ep::planar_texture2d_desc(640, 480, ep::GS_R16, 1, 0);
    assert_eq!(
        ep::uv_texture_fields(&p010_y, ep::GS_RENDER_TARGET),
        (ep::GS_RG16, ep::DXGI_FORMAT_R16G16_UNORM, 320, 240, true),
        "flags do not change the UV format or size"
    );
    let odd_y = ep::planar_texture2d_desc(5, 3, ep::GS_R8, 1, 0);
    assert_eq!(
        ep::uv_texture_fields(&odd_y, 0),
        (ep::GS_R8G8, ep::DXGI_FORMAT_R8G8_UNORM, 2, 1, true),
        "UV dimensions truncate like C integer division"
    );
}

#[test]
fn extras_sync_result_mapping_follows_the_oracle() {
    assert_eq!((ep::S_OK, ep::WAIT_TIMEOUT, ep::ETIMEDOUT), (0, 258, 138));
    assert_eq!(ep::sync_result(ep::S_OK), 0);
    assert_eq!(ep::sync_result(ep::WAIT_TIMEOUT), ep::ETIMEDOUT);
    assert_eq!(ep::sync_result(1), -1, "S_FALSE is not an acquired texture");
    assert_eq!(
        ep::sync_result(ep::DXGI_ERROR_WAIT_TIMEOUT),
        -1,
        "the keyed mutex compares Win32 WAIT_TIMEOUT (258), not DXGI's"
    );
    assert_eq!(ep::sync_result(0x8007_0005u32 as i32), -1);

    assert_eq!(ep::release_result(ep::S_OK), 0);
    assert_eq!(ep::release_result(1), -1);
    assert_eq!(ep::release_result(ep::WAIT_TIMEOUT), -1);
    assert_eq!(ep::release_result(0x8007_0005u32 as i32), -1);
}

unsafe extern "C" fn extras_loss_release(_: *mut c_void) {}
unsafe extern "C" fn extras_loss_rebuild(_: *mut c_void, _: *mut c_void) {}

#[test]
fn extras_loss_callback_registry_follows_the_oracle() {
    #[cfg(target_pointer_width = "64")]
    {
        assert_eq!(std::mem::size_of::<ep::gs_device_loss>(), 24);
        assert_eq!(
            std::mem::offset_of!(ep::gs_device_loss, device_loss_release),
            0
        );
        assert_eq!(
            std::mem::offset_of!(ep::gs_device_loss, device_loss_rebuild),
            8
        );
        assert_eq!(std::mem::offset_of!(ep::gs_device_loss, data), 16);
    }
    #[cfg(target_pointer_width = "32")]
    {
        assert_eq!(std::mem::size_of::<ep::gs_device_loss>(), 12);
        assert_eq!(
            std::mem::offset_of!(ep::gs_device_loss, device_loss_release),
            0
        );
        assert_eq!(
            std::mem::offset_of!(ep::gs_device_loss, device_loss_rebuild),
            4
        );
        assert_eq!(std::mem::offset_of!(ep::gs_device_loss, data), 8);
    }

    let mut registry = ep::LossCallbackRegistry::new();
    assert!(registry.is_empty());
    assert_eq!(registry.len(), 0);
    assert!(registry.entries().is_empty());
    assert!(!registry.unregister(ptr(0x100)));

    let first = ep::gs_device_loss {
        device_loss_release: Some(extras_loss_release),
        device_loss_rebuild: None,
        data: ptr(0x100),
    };
    let middle = ep::gs_device_loss {
        device_loss_release: None,
        device_loss_rebuild: Some(extras_loss_rebuild),
        data: ptr(0x200),
    };
    // Same `data` as `first`, but NULL callbacks: C keeps it as its own
    // entry and unregisters only the first match.
    let duplicate = ep::gs_device_loss {
        device_loss_release: None,
        device_loss_rebuild: None,
        data: ptr(0x100),
    };
    let null_data = ep::gs_device_loss {
        device_loss_release: None,
        device_loss_rebuild: None,
        data: std::ptr::null_mut(),
    };

    registry.register(first);
    registry.register(middle);
    registry.register(duplicate);
    registry.register(null_data);
    assert_eq!(registry.len(), 4);
    assert_eq!(registry.entries()[0].data, ptr(0x100));
    assert!(registry.entries()[0].device_loss_release.is_some());
    assert!(registry.entries()[0].device_loss_rebuild.is_none());
    assert_eq!(registry.entries()[1].data, ptr(0x200));
    assert!(registry.entries()[1].device_loss_rebuild.is_some());
    assert_eq!(registry.entries()[2].data, ptr(0x100));
    assert!(registry.entries()[2].device_loss_release.is_none());
    assert!(registry.entries()[2].device_loss_rebuild.is_none());
    assert!(registry.entries()[3].data.is_null());

    let snapshot = registry.snapshot();
    assert_eq!(snapshot.len(), 4);

    assert!(!registry.unregister(ptr(0x300)), "no match is a no-op");
    assert_eq!(registry.len(), 4);
    assert!(
        registry.unregister(ptr(0x100)),
        "removes only the first match"
    );
    assert_eq!(registry.len(), 3);
    assert_eq!(registry.entries()[0].data, ptr(0x200));
    assert_eq!(registry.entries()[1].data, ptr(0x100));
    assert!(registry.entries()[1].device_loss_release.is_none());
    assert!(registry.entries()[2].data.is_null());
    assert_eq!(snapshot.len(), 4, "the snapshot is a copy");

    assert!(registry.unregister(ptr(0x100)));
    assert_eq!(registry.len(), 2);
    assert!(!registry.unregister(ptr(0x100)));
    assert!(
        registry.unregister(std::ptr::null_mut()),
        "NULL is a valid key"
    );
    assert_eq!(registry.len(), 1);
    assert!(registry.unregister(ptr(0x200)));
    assert!(registry.is_empty());
    assert_eq!(registry.snapshot().len(), 0);
}

#[test]
fn extras_duplicator_registry_follows_the_oracle() {
    let mut registry: ep::DuplicatorRegistry<u32> = ep::DuplicatorRegistry::new();
    assert!(registry.is_empty());
    assert_eq!(registry.len(), 0);
    assert!(registry.entries().is_empty());
    assert_eq!(registry.acquire(0), None);
    assert_eq!(registry.release(0), None);
    assert!(registry.entry_mut(0).is_none());
    let default_registry: ep::DuplicatorRegistry<u32> = ep::DuplicatorRegistry::default();
    assert!(default_registry.is_empty());

    registry.insert(0, 0xa0);
    assert_eq!(registry.len(), 1);
    assert_eq!(
        registry.entries()[0],
        ep::DuplicatorEntry {
            monitor_idx: 0,
            duplicator: 0xa0,
            refs: 1,
            updated: false,
        }
    );

    // A second create for the same monitor returns the cached handle and
    // bumps refs; a different monitor gets its own entry.
    assert_eq!(registry.acquire(0), Some(0xa0));
    assert_eq!(registry.entry_mut(0).unwrap().refs, 2);
    registry.insert(1, 0xb0);
    assert_eq!(registry.len(), 2);
    assert_eq!(registry.acquire(1), Some(0xb0));
    assert_eq!(registry.entry_mut(1).unwrap().refs, 2);
    assert_eq!(registry.acquire(7), None, "unknown monitor does not insert");

    // reset_duplicators clears `updated` on every entry.
    registry.entry_mut(0).unwrap().updated = true;
    registry.entry_mut(1).unwrap().updated = true;
    registry.reset_updated();
    assert!(
        registry.entries().iter().all(|entry| !entry.updated),
        "reset clears every entry"
    );
    registry.entry_mut(1).unwrap().updated = true;
    registry.reset_updated();
    assert!(!registry.entry_mut(1).unwrap().updated);

    // First destroy only drops refs; the second erases the entry.
    assert_eq!(registry.release(0), None);
    assert_eq!(registry.len(), 2);
    assert_eq!(registry.entries()[0].refs, 1);
    assert_eq!(registry.entries()[0].duplicator, 0xa0);
    assert_eq!(registry.release(0), Some(0xa0));
    assert_eq!(registry.len(), 1);
    assert_eq!(registry.acquire(0), None);
    assert_eq!(registry.entries()[0].monitor_idx, 1);

    // Entries stay in creation order and a released index can be inserted
    // again with refs reset to 1.
    registry.insert(0, 0xc0);
    assert_eq!(
        registry
            .entries()
            .iter()
            .map(|entry| (entry.monitor_idx, entry.duplicator))
            .collect::<Vec<_>>(),
        vec![(1, 0xb0), (0, 0xc0)]
    );
    assert_eq!(registry.entry_mut(0).unwrap().refs, 1);
    assert_eq!(registry.release(0), Some(0xc0));
    assert_eq!(
        registry.release(1),
        None,
        "the second create still holds one reference"
    );
    assert_eq!(registry.entries()[0].refs, 1);
    assert_eq!(registry.release(1), Some(0xb0));
    assert!(registry.is_empty());
    assert_eq!(registry.release(1), None, "already erased");
}

#[test]
fn extras_duplicator_log_strings_are_verbatim() {
    assert_eq!(
        ep::LOG_GET_DUPLICATOR_MONITOR_INFO.to_str().unwrap(),
        "device_get_duplicator_monitor_info: %s (%08lX)"
    );
    assert_eq!(ep::ERR_GET_DESC.to_str().unwrap(), "GetDesc failed");
    assert_eq!(
        ep::ERR_FAILED_GET_OUTPUT.to_str().unwrap(),
        "Failed to get output"
    );
    assert_eq!(
        ep::LOG_DUPLICATOR_GET_MONITOR_INDEX_DESC.to_str().unwrap(),
        "device_duplicator_get_monitor_index: Failed to get desc (%08lX)"
    );
    assert_eq!(
        ep::LOG_DUPLICATOR_CREATE.to_str().unwrap(),
        "device_duplicator_create: %s"
    );
    assert_eq!(
        ep::LOG_DUPLICATOR_CREATE_HR.to_str().unwrap(),
        "device_duplicator_create: %s (%08lX)"
    );
    assert_eq!(
        ep::LOG_DUPLICATOR_UPDATE_FRAME.to_str().unwrap(),
        "gs_duplicator_update_frame: Failed to update frame (%08lX)"
    );
    assert_eq!(
        ep::LOG_DUPLICATOR_UPDATE_FRAME_QI.to_str().unwrap(),
        "gs_duplicator_update_frame: Failed to query ID3D11Texture2D (%08lX)"
    );
    assert_eq!(
        ep::ERR_INVALID_MONITOR_INDEX.to_str().unwrap(),
        "Invalid monitor index"
    );
    assert_eq!(
        ep::ERR_FAILED_DUPLICATE_OUTPUT1.to_str().unwrap(),
        "Failed to DuplicateOutput1"
    );
    assert_eq!(
        ep::ERR_FAILED_DUPLICATE_OUTPUT.to_str().unwrap(),
        "Failed to DuplicateOutput"
    );
    assert_eq!(
        ep::ERR_QUERY_OUTPUT1.to_str().unwrap(),
        "Failed to query IDXGIOutput1"
    );
    assert_eq!(
        ep::LOG_DUPLICATOR_INFO.to_str().unwrap(),
        "d3d11-duplicator: monitor %d owned by adapter %u (LUID 0x%llx != OBS LUID 0x%llx); starting co-located cross-adapter capture helper (ring=%u)"
    );
}

#[test]
fn extras_texture_log_strings_are_verbatim() {
    assert_eq!(
        ep::LOG_NV12_CREATE_HR.to_str().unwrap(),
        "gs_texture_create_nv12 (D3D11): %s (%08lX)"
    );
    assert_eq!(
        ep::LOG_NV12_CREATE_STR.to_str().unwrap(),
        "gs_texture_create_nv12 (D3D11): %s"
    );
    assert_eq!(
        ep::LOG_P010_CREATE_HR.to_str().unwrap(),
        "gs_texture_create_p010 (D3D11): %s (%08lX)"
    );
    assert_eq!(
        ep::LOG_P010_CREATE_STR.to_str().unwrap(),
        "gs_texture_create_p010 (D3D11): %s"
    );
    assert_eq!(
        ep::LOG_GDI_CREATE_HR.to_str().unwrap(),
        "device_texture_create_gdi (D3D11): %s (%08lX)"
    );
    assert_eq!(
        ep::LOG_GDI_CREATE_STR.to_str().unwrap(),
        "device_texture_create_gdi (D3D11): %s"
    );
    assert_eq!(
        ep::LOG_TEXTURE_NOT_GDI_COMPATIBLE.to_str().unwrap(),
        "%s (D3D11): Texture is not GDI compatible"
    );
    assert_eq!(ep::FUNC_GET_DC.to_str().unwrap(), "gs_texture_get_dc");
    assert_eq!(
        ep::FUNC_RELEASE_DC.to_str().unwrap(),
        "gs_texture_release_dc"
    );
    assert_eq!(
        ep::LOG_OPEN_SHARED_HR.to_str().unwrap(),
        "gs_texture_open_shared (D3D11): %s (%08lX)"
    );
    assert_eq!(
        ep::LOG_OPEN_SHARED_STR.to_str().unwrap(),
        "gs_texture_open_shared (D3D11): %s"
    );
    assert_eq!(
        ep::LOG_OPEN_NT_SHARED_HR.to_str().unwrap(),
        "gs_texture_open_nt_shared (D3D11): %s (%08lX)"
    );
    assert_eq!(
        ep::LOG_OPEN_NT_SHARED_STR.to_str().unwrap(),
        "gs_texture_open_nt_shared (D3D11): %s"
    );
    assert_eq!(
        ep::LOG_WRAP_OBJ_HR.to_str().unwrap(),
        "gs_texture_wrap_obj (D3D11): %s (%08lX)"
    );
    assert_eq!(
        ep::LOG_WRAP_OBJ_STR.to_str().unwrap(),
        "gs_texture_wrap_obj (D3D11): %s"
    );
    assert_eq!(
        ep::ERR_OPEN_SHARED_2D.to_str().unwrap(),
        "Failed to open shared 2D texture"
    );
    assert_eq!(
        ep::LOG_BAD_NV12.to_str().unwrap(),
        "Bad NV12 texture handling detected!  Disabling NV12 texture support."
    );
}

// --- NV12 bad-output probe (`#7647`, oracle `HasBadNV12Output`) ----------

#[derive(Clone, Copy)]
struct DrawSnapshot {
    vs: *const c_void,
    ps: *const c_void,
    sampler0: *const c_void,
}

/// The hardware-bound slots of C's `FakeContext` in
/// `test/cmocka/test_d3d11_direct_draw.cpp`.
struct FakeDrawContext {
    vs: *const c_void,
    ps: *const c_void,
    samplers: [*const c_void; sc::GS_MAX_TEXTURES],
}

impl FakeDrawContext {
    fn new() -> Self {
        Self {
            vs: std::ptr::null(),
            ps: std::ptr::null(),
            samplers: [std::ptr::null(); sc::GS_MAX_TEXTURES],
        }
    }
}

struct DrawEnv<'a> {
    state: &'a mut sc::PipelineState,
    ctx: &'a mut FakeDrawContext,
    seen: Option<DrawSnapshot>,
}

/// Mirrors `gs_device::FlushVertexShader/FlushPixelShader/FlushSamplers`
/// around the direct draw (`test/cmocka/test_d3d11_direct_draw.cpp:38-61`).
fn probe_draw_env(env: &mut DrawEnv<'_>) -> DrawSnapshot {
    pp::flush_then_draw(
        env,
        |env| {
            let mut out: *const c_void = std::ptr::null();
            if env.state.flush_vertex_shader(&mut out) {
                env.ctx.vs = out;
            }
        },
        |env| {
            let mut out: *const c_void = std::ptr::null();
            if env.state.flush_pixel_shader(&mut out) {
                env.ctx.ps = out;
            }
        },
        |env| {
            if let Some(range) = env.state.flush_samplers() {
                for slot in range.start..range.start + range.count {
                    let slot = slot as usize;
                    env.ctx.samplers[slot] = env.state.desired_samplers[slot];
                }
            }
        },
        |env| {
            env.seen = Some(DrawSnapshot {
                vs: env.ctx.vs,
                ps: env.ctx.ps,
                sampler0: env.ctx.samplers[0],
            });
        },
    );
    env.seen
        .take()
        .expect("the draw callback records a snapshot")
}

fn probe_draw(state: &mut sc::PipelineState, ctx: &mut FakeDrawContext) -> DrawSnapshot {
    let mut env = DrawEnv {
        state,
        ctx,
        seen: None,
    };
    probe_draw_env(&mut env)
}

#[test]
fn nv12_direct_draw_binds_its_shaders_and_samplers_before_draw() {
    let vs = ptr(0x10).cast_const();
    let y_ps = ptr(0x20).cast_const();
    let uv_ps = ptr(0x30).cast_const();
    let sampler = ptr(0x40).cast_const();
    let mut samplers = [std::ptr::null::<c_void>(); sc::GS_MAX_TEXTURES];
    samplers[0] = sampler;
    let mut state = sc::PipelineState::default();
    let mut ctx = FakeDrawContext::new();

    // Y plane: device_load_vertexshader + device_load_pixelshader, then draw.
    state.set_vertex_shader(vs);
    state.set_pixel_shader(y_ps, Some(&samplers));
    let y = probe_draw(&mut state, &mut ctx);
    assert_eq!(y.vs, vs);
    assert_eq!(y.ps, y_ps);
    assert_eq!(y.sampler0, sampler);

    // UV plane: only the pixel shader changes.
    state.set_pixel_shader(uv_ps, Some(&samplers));
    let uv = probe_draw(&mut state, &mut ctx);
    assert_eq!(uv.vs, vs);
    assert_eq!(uv.ps, uv_ps);
    assert_eq!(uv.sampler0, sampler);
}

#[test]
fn nv12_unbind_runs_when_scope_ends() {
    let mut calls = 0u32;
    {
        let _unbind = pp::UnbindOnce::new(&mut calls, |calls| *calls += 1);
    }
    assert_eq!(calls, 1);
}

#[test]
fn nv12_unbind_runs_once_after_explicit_run() {
    let mut calls = 0u32;
    {
        let mut unbind = pp::UnbindOnce::new(&mut calls, |calls| *calls += 1);
        unbind.run();
        assert_eq!(*unbind.target(), 1);
        unbind.run();
        assert_eq!(*unbind.target(), 1);
    }
    assert_eq!(calls, 1);
}

#[test]
fn nv12_unbind_runs_when_probe_throws() {
    let mut calls = 0u32;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _unbind = pp::UnbindOnce::new(&mut calls, |calls| *calls += 1);
        panic!("Could not map surface");
    }));
    assert!(result.is_err(), "the simulated probe panic must unwind");
    assert_eq!(calls, 1);
}

#[test]
fn nv12_unbind_leaves_no_freed_shader_bound() {
    let mut state = sc::PipelineState::default();
    let mut ctx = FakeDrawContext::new();
    {
        let vs = ptr(0x10).cast_const();
        let ps = ptr(0x20).cast_const();
        let mut env = DrawEnv {
            state: &mut state,
            ctx: &mut ctx,
            seen: None,
        };
        let mut unbind = pp::UnbindOnce::new(&mut env, |env| {
            env.state.set_pixel_shader(std::ptr::null(), None);
            env.state.set_vertex_shader(std::ptr::null());
            let mut out: *const c_void = std::ptr::null();
            if env.state.flush_vertex_shader(&mut out) {
                env.ctx.vs = out;
            }
            let mut out: *const c_void = std::ptr::null();
            if env.state.flush_pixel_shader(&mut out) {
                env.ctx.ps = out;
            }
        });
        let target = unbind.target();
        target.state.set_vertex_shader(vs);
        target.state.set_pixel_shader(ps, None);
        let seen = probe_draw_env(target);
        assert_eq!(seen.vs, vs);
    }
    assert!(state.bound_vertex_shader.is_null());
    assert!(state.bound_pixel_shader.is_null());
    assert!(ctx.vs.is_null());
    assert!(ctx.ps.is_null());
}

#[test]
fn nv12_flush_then_draw_orders_vertex_pixel_samplers_draw() {
    let mut log = Vec::new();
    pp::flush_then_draw(
        &mut log,
        |log| log.push("vertex_shader"),
        |log| log.push("pixel_shader"),
        |log| log.push("samplers"),
        |log| log.push("draw"),
    );
    assert_eq!(log, ["vertex_shader", "pixel_shader", "samplers", "draw"]);
}

#[test]
fn nv12_cleanup_direct_draw_probe_orders_shaders_vertex_buffer_render_target() {
    let mut log: Vec<&str> = Vec::new();
    pp::cleanup_direct_draw_probe(
        &mut log,
        |log| log.push("shaders"),
        |log| log.push("vertex_buffer"),
        |log| log.push("render_target"),
    );
    assert_eq!(log, ["shaders", "vertex_buffer", "render_target"]);
}

fn probe_handles() -> (*const c_void, *const c_void, *const c_void, *const c_void) {
    (
        ptr(0x10).cast_const(),
        ptr(0x20).cast_const(),
        ptr(0x30).cast_const(),
        ptr(0x40).cast_const(),
    )
}

/// C's `FakeProbeDevice` in `test/cmocka/test_d3d11_nv12_probe_cleanup.cpp`.
struct FakeProbeDevice {
    pipeline: sc::PipelineState,
    cur_vertex_buffer: *const c_void,
    last_vertex_buffer: *const c_void,
    last_vertex_shader: *const c_void,
    cur_render_target: *const c_void,
    cur_framebuffer_invalidate: bool,
    cur_topology: i32,
    ctx_vs: *const c_void,
    ctx_ps: *const c_void,
    ctx_ia_vertex_buffer0: *const c_void,
    ctx_om_render_target: *const c_void,
}

impl FakeProbeDevice {
    fn new() -> Self {
        Self {
            pipeline: sc::PipelineState::default(),
            cur_vertex_buffer: std::ptr::null(),
            last_vertex_buffer: std::ptr::null(),
            last_vertex_shader: std::ptr::null(),
            cur_render_target: std::ptr::null(),
            cur_framebuffer_invalidate: false,
            cur_topology: 0,
            ctx_vs: std::ptr::null(),
            ctx_ps: std::ptr::null(),
            ctx_ia_vertex_buffer0: std::ptr::null(),
            ctx_om_render_target: std::ptr::null(),
        }
    }

    fn flush_probe_shaders(&mut self) {
        let mut out: *const c_void = std::ptr::null();
        if self.pipeline.flush_vertex_shader(&mut out) {
            self.ctx_vs = out;
        }
        let mut out: *const c_void = std::ptr::null();
        if self.pipeline.flush_pixel_shader(&mut out) {
            self.ctx_ps = out;
        }
    }

    fn flush_probe_output_views(&mut self) {
        if !self.cur_framebuffer_invalidate {
            return;
        }
        self.ctx_om_render_target = self.cur_render_target;
        self.pipeline
            .set_bound_render_target(self.cur_render_target);
        self.cur_framebuffer_invalidate = false;
    }

    fn bind_probe_resources(
        &mut self,
        vs: *const c_void,
        ps: *const c_void,
        vb: *const c_void,
        rtv: *const c_void,
    ) {
        self.cur_vertex_buffer = vb;
        self.last_vertex_buffer = vb;
        self.last_vertex_shader = vs;
        self.ctx_ia_vertex_buffer0 = vb;
        self.cur_topology = tp::D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP;
        self.pipeline.set_vertex_shader(vs);
        self.pipeline.set_pixel_shader(ps, None);
        self.flush_probe_shaders();
        self.cur_render_target = rtv;
        self.cur_framebuffer_invalidate = true;
        self.flush_probe_output_views();
    }

    fn cleanup_probe_device(&mut self) {
        pp::cleanup_direct_draw_probe(
            self,
            |dev| {
                dev.pipeline.set_pixel_shader(std::ptr::null(), None);
                dev.pipeline.set_vertex_shader(std::ptr::null());
                dev.flush_probe_shaders();
            },
            |dev| {
                dev.cur_vertex_buffer = std::ptr::null();
                dev.last_vertex_buffer = std::ptr::null();
                dev.last_vertex_shader = std::ptr::null();
                dev.ctx_ia_vertex_buffer0 = std::ptr::null();
                dev.cur_topology = 0;
            },
            |dev| {
                dev.cur_render_target = std::ptr::null();
                dev.cur_framebuffer_invalidate = true;
                dev.flush_probe_output_views();
            },
        );
    }
}

#[test]
fn nv12_probe_cleanup_clears_vertex_buffer_and_cached_pointers() {
    let mut dev = FakeProbeDevice::new();
    let (vs, ps, vb, rtv) = probe_handles();
    dev.bind_probe_resources(vs, ps, vb, rtv);
    dev.cleanup_probe_device();
    assert!(dev.ctx_vs.is_null());
    assert!(dev.ctx_ps.is_null());
    assert!(dev.cur_vertex_buffer.is_null());
    assert!(dev.last_vertex_buffer.is_null());
    assert!(dev.last_vertex_shader.is_null());
    assert!(dev.ctx_ia_vertex_buffer0.is_null());
    assert_eq!(dev.cur_topology, 0);
}

#[test]
fn nv12_probe_cleanup_flushes_render_target_before_stage_and_destroy() {
    let mut dev = FakeProbeDevice::new();
    let (vs, ps, vb, rtv) = probe_handles();
    dev.bind_probe_resources(vs, ps, vb, rtv);
    assert_eq!(dev.ctx_om_render_target, rtv);
    assert!(dev.pipeline.is_resource_bound_as_render_target(rtv));

    dev.cleanup_probe_device();

    assert!(dev.cur_render_target.is_null());
    assert!(!dev.cur_framebuffer_invalidate);
    assert!(dev.ctx_om_render_target.is_null());
    assert!(dev.pipeline.bound_render_target_resource.is_null());
    assert!(!dev.pipeline.is_resource_bound_as_render_target(rtv));
}

#[test]
fn nv12_probe_cleanup_runs_on_unwind() {
    let mut dev = FakeProbeDevice::new();
    let (vs, ps, vb, rtv) = probe_handles();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut unbind = pp::UnbindOnce::new(&mut dev, |dev| dev.cleanup_probe_device());
        let target = unbind.target();
        target.bind_probe_resources(vs, ps, vb, rtv);
        panic!("Could not map surface");
    }));
    assert!(result.is_err(), "the simulated throw must unwind");
    assert!(dev.cur_vertex_buffer.is_null());
    assert!(dev.last_vertex_buffer.is_null());
    assert!(dev.last_vertex_shader.is_null());
    assert!(dev.ctx_ia_vertex_buffer0.is_null());
    assert!(dev.cur_render_target.is_null());
    assert!(dev.ctx_om_render_target.is_null());
    assert!(dev.pipeline.bound_render_target_resource.is_null());
}

#[test]
fn nv12_probe_device_removed_reason_detection() {
    assert!(!pp::is_device_removed_reason(0));
    assert!(pp::is_device_removed_reason(0x887A_0005u32 as i32));
    assert!(pp::is_device_removed_reason(0x887A_0006u32 as i32));
    assert!(pp::is_device_removed_reason(0x887A_0007u32 as i32));
}

#[test]
fn nv12_probe_byte_predicate_and_offset_match_the_oracle() {
    assert!(pp::is_bad_nv12_byte(0));
    assert!(!pp::is_bad_nv12_byte(1));
    assert!(!pp::is_bad_nv12_byte(0x80));
    assert!(!pp::is_bad_nv12_byte(0xff));
    assert_eq!(pp::nv12_probe_offset(128), 128 * 128);
    assert_eq!(pp::nv12_probe_offset(256), 256 * 128);
    assert_eq!(
        pp::nv12_probe_offset(u32::MAX),
        u32::MAX.wrapping_mul(128) as usize
    );
}

#[test]
fn nv12_probe_shader_sources_and_geometry_match_the_oracle() {
    assert_eq!(pp::NV12_CX, 128);
    assert_eq!(pp::NV12_CY, 128);
    assert_eq!(pp::NV12_UV_CX, 64);
    assert_eq!(pp::NV12_UV_CY, 64);
    assert_eq!(pp::NV12_VERTEX_COUNT, 4);
    assert_eq!(
        pp::NV12_TEXTURE_FLAGS,
        ep::GS_RENDER_TARGET | ep::GS_SHARED_KM_TEX
    );
    assert_eq!(
        pp::NV12_CLIP_POINTS,
        [
            [-1.0, -1.0, 0.0, 0.0],
            [-1.0, 1.0, 0.0, 0.0],
            [1.0, -1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0, 0.0],
        ]
    );
    assert_eq!(
        pp::SHADER_VERT_IN_OUT.to_str().unwrap(),
        "struct VertInOut { \tfloat4 pos : POSITION; }; "
    );
    assert_eq!(
        pp::SHADER_NV12_Y_PS.to_str().unwrap(),
        "struct VertInOut { \tfloat4 pos : POSITION; }; float main(VertInOut vert_in) : TARGET { \treturn 1.0; }"
    );
    assert_eq!(
        pp::SHADER_NV12_UV_PS.to_str().unwrap(),
        "struct VertInOut { \tfloat4 pos : POSITION; }; float2 main(VertInOut vert_in) : TARGET { \treturn float2(1.0, 1.0); }"
    );
    assert_eq!(
        pp::SHADER_NV12_VS.to_str().unwrap(),
        "struct VertInOut { \tfloat4 pos : POSITION; }; VertInOut main(VertInOut vert_in) { \tVertInOut vert_out; \tvert_out.pos = float4(vert_in.pos.xyz, 1.0); \treturn vert_out; } "
    );
}

#[test]
fn nv12_probe_log_formats_are_verbatim() {
    assert_eq!(
        pp::LOG_HAS_BAD_NV12_HR.to_str().unwrap(),
        "HasBadNV12Output failed: %s (%08lX)"
    );
    assert_eq!(
        pp::LOG_HAS_BAD_NV12_HR_REMOVED.to_str().unwrap(),
        "HasBadNV12Output failed: %s (%08lX, Device Removed Reason: %08lX)"
    );
    assert_eq!(
        pp::LOG_HAS_BAD_NV12_STR.to_str().unwrap(),
        "HasBadNV12Output failed: %s"
    );
    assert_eq!(
        pp::LOG_HAS_BAD_NV12_STR_REMOVED.to_str().unwrap(),
        "HasBadNV12Output failed: %s (Device Removed Reason: %08lX)"
    );
    assert_eq!(
        pp::LOG_BAD_NV12.to_str().unwrap(),
        "Bad NV12 texture handling detected!  Disabling NV12 texture support."
    );
    assert_eq!(
        pp::ERR_COULD_NOT_MAP_SURFACE.to_str().unwrap(),
        "Could not map surface"
    );

    let hr = pp::ProbeError::Hr(sc::HRError::new(
        c"Failed to create blend state",
        0x8007_0057u32 as i32,
    ));
    assert_eq!(pp::error_log_kind(&hr, 0), pp::ErrorLogKind::Hr);
    assert_eq!(
        pp::error_log_message(&hr, 0),
        "HasBadNV12Output failed: Failed to create blend state (80070057)"
    );
    assert_eq!(
        pp::error_log_kind(&hr, 0x887A_0005u32 as i32),
        pp::ErrorLogKind::HrWithRemovedReason
    );
    assert_eq!(
        pp::error_log_message(&hr, 0x887A_0005u32 as i32),
        "HasBadNV12Output failed: Failed to create blend state (80070057, Device Removed Reason: 887A0005)"
    );

    let msg = pp::ProbeError::Str(c"Could not map surface");
    assert_eq!(pp::error_log_kind(&msg, 0), pp::ErrorLogKind::Str);
    assert_eq!(
        pp::error_log_message(&msg, 0),
        "HasBadNV12Output failed: Could not map surface"
    );
    assert_eq!(
        pp::error_log_kind(&msg, 0x887A_0006u32 as i32),
        pp::ErrorLogKind::StrWithRemovedReason
    );
    assert_eq!(
        pp::error_log_message(&msg, 0x887A_0006u32 as i32),
        "HasBadNV12Output failed: Could not map surface (Device Removed Reason: 887A0006)"
    );

    assert_eq!(pp::ErrorLogKind::Hr.format(), pp::LOG_HAS_BAD_NV12_HR);
    assert_eq!(
        pp::ErrorLogKind::HrWithRemovedReason.format(),
        pp::LOG_HAS_BAD_NV12_HR_REMOVED
    );
    assert_eq!(pp::ErrorLogKind::Str.format(), pp::LOG_HAS_BAD_NV12_STR);
    assert_eq!(
        pp::ErrorLogKind::StrWithRemovedReason.format(),
        pp::LOG_HAS_BAD_NV12_STR_REMOVED
    );
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Op {
    LoadVertexBuffer,
    LoadVertexShader,
    SetTriangleStripTopology,
    SetViewport(i32, i32, i32, i32),
    SetCullMode(tp::gs_cull_mode),
    SetDepthTest(bool),
    SetBlending(bool),
    LoadVertexBufferData,
    BindRenderTarget(pp::ProbePlane),
    LoadPixelShader(pp::ProbePlane),
    UpdateBlendState,
    UpdateRasterState,
    UpdateZStencilState,
    FlushOutputViews,
    FlushVertexShader,
    FlushPixelShader,
    FlushSamplers,
    Draw(u32, u32),
    UnloadPixelShader,
    UnloadVertexShader,
    UnloadVertexBuffer,
    ResetVertexBufferCache,
    UnbindRenderTarget,
    StageY,
    MapStage,
    ReadStageByte(usize),
    UnmapStage,
}

/// A device-free recorder implementing the probe's operations so Tier 1
/// tests can assert the complete `HasBadNV12Output` sequence, unbind order
/// and cleanups on error paths.
struct FakeProbeOps {
    log: Vec<Op>,
    linesize: Option<u32>,
    mapped: bool,
    bad_byte: u8,
    fail_at: Option<(Op, pp::ProbeError)>,
}

impl FakeProbeOps {
    fn new(linesize: Option<u32>, bad_byte: u8) -> Self {
        Self {
            log: Vec::new(),
            linesize,
            mapped: false,
            bad_byte,
            fail_at: None,
        }
    }

    fn failing(mut self, op: Op, error: pp::ProbeError) -> Self {
        self.fail_at = Some((op, error));
        self
    }

    fn fallible(&mut self, op: Op) -> Result<(), pp::ProbeError> {
        self.log.push(op.clone());
        if let Some((failed, error)) = &self.fail_at
            && *failed == op
        {
            return Err(*error);
        }
        Ok(())
    }
}

impl pp::ProbeOps for FakeProbeOps {
    fn load_vertex_buffer(&mut self) {
        self.log.push(Op::LoadVertexBuffer);
    }
    fn load_vertex_shader(&mut self) {
        self.log.push(Op::LoadVertexShader);
    }
    fn set_trianglestrip_topology(&mut self) {
        self.log.push(Op::SetTriangleStripTopology);
    }
    fn set_viewport(&mut self, x: i32, y: i32, width: i32, height: i32) {
        self.log.push(Op::SetViewport(x, y, width, height));
    }
    fn set_cull_mode(&mut self, mode: tp::gs_cull_mode) {
        self.log.push(Op::SetCullMode(mode));
    }
    fn set_depth_test(&mut self, enable: bool) {
        self.log.push(Op::SetDepthTest(enable));
    }
    fn set_blending(&mut self, enable: bool) {
        self.log.push(Op::SetBlending(enable));
    }
    fn load_vertex_buffer_data(&mut self) {
        self.log.push(Op::LoadVertexBufferData);
    }
    fn bind_render_target(&mut self, plane: pp::ProbePlane) {
        self.log.push(Op::BindRenderTarget(plane));
    }
    fn load_pixel_shader(&mut self, plane: pp::ProbePlane) {
        self.log.push(Op::LoadPixelShader(plane));
    }
    fn update_blend_state(&mut self) -> Result<(), pp::ProbeError> {
        self.fallible(Op::UpdateBlendState)
    }
    fn update_raster_state(&mut self) -> Result<(), pp::ProbeError> {
        self.fallible(Op::UpdateRasterState)
    }
    fn update_zstencil_state(&mut self) -> Result<(), pp::ProbeError> {
        self.fallible(Op::UpdateZStencilState)
    }
    fn flush_output_views(&mut self) {
        self.log.push(Op::FlushOutputViews);
    }
    fn flush_vertex_shader(&mut self) {
        self.log.push(Op::FlushVertexShader);
    }
    fn flush_pixel_shader(&mut self) {
        self.log.push(Op::FlushPixelShader);
    }
    fn flush_samplers(&mut self) {
        self.log.push(Op::FlushSamplers);
    }
    fn draw(&mut self, vertex_count: u32, start_vertex: u32) {
        self.log.push(Op::Draw(vertex_count, start_vertex));
    }
    fn unload_pixel_shader(&mut self) {
        self.log.push(Op::UnloadPixelShader);
    }
    fn unload_vertex_shader(&mut self) {
        self.log.push(Op::UnloadVertexShader);
    }
    fn unload_vertex_buffer(&mut self) {
        self.log.push(Op::UnloadVertexBuffer);
    }
    fn reset_vertex_buffer_cache(&mut self) {
        self.log.push(Op::ResetVertexBufferCache);
    }
    fn unbind_render_target(&mut self) {
        self.log.push(Op::UnbindRenderTarget);
    }
    fn stage_y(&mut self) {
        self.log.push(Op::StageY);
    }
    fn map_stage(&mut self) -> Option<u32> {
        self.log.push(Op::MapStage);
        if let Some(linesize) = self.linesize {
            self.mapped = true;
            Some(linesize)
        } else {
            None
        }
    }
    fn read_stage_byte(&mut self, offset: usize) -> u8 {
        assert!(self.mapped, "the stage must be mapped before reading");
        self.log.push(Op::ReadStageByte(offset));
        self.bad_byte
    }
    fn unmap_stage(&mut self) {
        assert!(self.mapped, "unmap must balance a successful map");
        self.mapped = false;
        self.log.push(Op::UnmapStage);
    }
}

/// The complete bind, draw, unbind sequence before staging.
fn expected_probe_bind_draw_unbind_log() -> Vec<Op> {
    vec![
        Op::LoadVertexBuffer,
        Op::LoadVertexShader,
        Op::SetTriangleStripTopology,
        Op::SetViewport(0, 0, 128, 128),
        Op::SetCullMode(tp::GS_NEITHER),
        Op::SetDepthTest(false),
        Op::SetBlending(false),
        Op::LoadVertexBufferData,
        Op::BindRenderTarget(pp::ProbePlane::Y),
        Op::LoadPixelShader(pp::ProbePlane::Y),
        Op::UpdateBlendState,
        Op::UpdateRasterState,
        Op::UpdateZStencilState,
        Op::FlushOutputViews,
        Op::FlushVertexShader,
        Op::FlushPixelShader,
        Op::FlushSamplers,
        Op::Draw(4, 0),
        Op::SetViewport(0, 0, 64, 64),
        Op::BindRenderTarget(pp::ProbePlane::Uv),
        Op::LoadPixelShader(pp::ProbePlane::Uv),
        Op::UpdateBlendState,
        Op::UpdateRasterState,
        Op::UpdateZStencilState,
        Op::FlushOutputViews,
        Op::FlushVertexShader,
        Op::FlushPixelShader,
        Op::FlushSamplers,
        Op::Draw(4, 0),
        Op::UnloadPixelShader,
        Op::UnloadVertexShader,
        Op::FlushVertexShader,
        Op::FlushPixelShader,
        Op::UnloadVertexBuffer,
        Op::ResetVertexBufferCache,
        Op::UnbindRenderTarget,
        Op::FlushOutputViews,
    ]
}

fn expected_probe_success_log(linesize: u32) -> Vec<Op> {
    let mut log = expected_probe_bind_draw_unbind_log();
    log.extend([
        Op::StageY,
        Op::MapStage,
        Op::ReadStageByte(linesize as usize * 128),
        Op::UnmapStage,
    ]);
    log
}

#[test]
fn nv12_probe_sequence_healthy_output_stages_and_unbinds_once() {
    let mut ops = FakeProbeOps::new(Some(128), 0x5a);
    let result = pp::run_probe(&mut ops);
    assert_eq!(result, Ok(false), "non-zero UV byte is a healthy driver");
    assert_eq!(ops.log, expected_probe_success_log(128));
    assert!(!ops.mapped, "the stage surface must be unmapped");
    assert_eq!(
        ops.log
            .iter()
            .filter(|op| **op == Op::UnloadPixelShader)
            .count(),
        1,
        "the probe must unbind exactly once"
    );
}

#[test]
fn nv12_probe_sequence_bad_output_reports_bad_driver() {
    let mut ops = FakeProbeOps::new(Some(128), 0);
    let result = pp::run_probe(&mut ops);
    assert_eq!(result, Ok(true), "zero UV byte marks bad NV12 output");
    assert_eq!(ops.log, expected_probe_success_log(128));
    assert!(!ops.mapped);
}

#[test]
fn nv12_probe_sequence_update_hr_error_unbinds_once() {
    let error = pp::ProbeError::Hr(sc::HRError::new(
        c"Failed to create rasterizer state",
        0x8007_0057u32 as i32,
    ));
    let mut ops = FakeProbeOps::new(Some(128), 0).failing(Op::UpdateRasterState, error);
    let result = pp::run_probe(&mut ops);
    assert_eq!(result, Err(error));

    let expected = expected_probe_bind_draw_unbind_log();
    assert_eq!(ops.log.len(), 12 + 8);
    assert_eq!(&ops.log[..12], &expected[..12]);
    assert_eq!(&ops.log[12..], &expected[29..]);
    assert!(!ops.mapped);
}

#[test]
fn nv12_probe_sequence_update_str_error_unbinds_once() {
    let error = pp::ProbeError::Str(c"Failed to create blend state");
    let mut ops = FakeProbeOps::new(Some(128), 0).failing(Op::UpdateBlendState, error);
    let result = pp::run_probe(&mut ops);
    assert_eq!(result, Err(error));

    let expected = expected_probe_bind_draw_unbind_log();
    assert_eq!(ops.log.len(), 11 + 8);
    assert_eq!(&ops.log[..11], &expected[..11]);
    assert_eq!(&ops.log[11..], &expected[29..]);
    assert!(!ops.mapped);
}

#[test]
fn nv12_probe_sequence_map_failure_unbinds_once_and_never_unmaps() {
    let mut ops = FakeProbeOps::new(None, 0x5a);
    let result = pp::run_probe(&mut ops);
    assert_eq!(
        result,
        Err(pp::ProbeError::Str(pp::ERR_COULD_NOT_MAP_SURFACE))
    );
    let mut expected = expected_probe_bind_draw_unbind_log();
    expected.extend([Op::StageY, Op::MapStage]);
    assert_eq!(ops.log, expected);
    assert!(!ops.mapped);
    assert_eq!(
        ops.log
            .iter()
            .filter(|op| **op == Op::UnloadPixelShader)
            .count(),
        1,
        "explicit run before staging must not repeat on drop"
    );
    assert!(!ops.log.contains(&Op::UnmapStage));
}

#[test]
fn nv12_probe_outcome_drives_the_feature_gate() {
    let mut healthy = FakeProbeOps::new(Some(128), 0x5a);
    let bad_from_healthy = pp::run_probe(&mut healthy).expect("healthy probe");
    assert!(!bad_from_healthy);
    assert_eq!(
        ep::nv12_feature_gate(
            0x1002,
            0x73ff,
            true,
            true,
            true,
            true,
            bad_from_healthy,
            true
        ),
        (true, true)
    );

    let mut bad_driver = FakeProbeOps::new(Some(128), 0);
    let bad_from_driver = pp::run_probe(&mut bad_driver).expect("bad-driver probe still succeeds");
    assert!(bad_from_driver);
    assert_eq!(
        ep::nv12_feature_gate(
            0x1002,
            0x73ff,
            true,
            true,
            true,
            true,
            bad_from_driver,
            true
        ),
        (false, false)
    );
}

#[test]
fn binding_same_resource_srv_clears_bound_render_target() {
    let mut pipeline = sc::PipelineState::default();
    let resource = ptr(0x6100);
    let texture = ptr(0x6200);
    let view = ptr(0x6300);

    // Binding an SRV for the resource still attached as the output render
    // target must clear the tracker so it cannot be skipped as a hazard.
    pipeline.bound_render_target_resource = resource;
    assert!(pipeline.bind_texture(0, texture, view, resource));
    assert!(!pipeline.is_resource_bound_as_render_target(resource));

    // A null view (unbinding) never changes the bound render target.
    let other = ptr(0x6400);
    pipeline.bound_render_target_resource = other;
    assert!(pipeline.bind_texture(1, texture, std::ptr::null(), other));
    assert!(pipeline.is_resource_bound_as_render_target(other));
    assert_eq!(pipeline.bound_texture_resources[1], other);
}

#[test]
fn reloading_same_pixel_shader_restores_default_samplers() {
    let mut pipeline = sc::PipelineState::default();
    let ps = ptr(0x7100) as *const c_void;
    let default0 = ptr(0x7200) as *const c_void;
    let override0 = ptr(0x7300) as *const c_void;
    let mut defaults = [std::ptr::null::<c_void>(); sc::GS_MAX_TEXTURES];
    defaults[0] = default0;

    // First load: the default sampler is desired and dirty, and the hardware
    // bind is deferred until the draw-time flush.
    pipeline.set_pixel_shader(ps, Some(&defaults));
    assert_eq!(pipeline.cur_pixel_shader, ps);
    assert_eq!(pipeline.desired_samplers[0], default0);
    assert_ne!(pipeline.sampler_dirty_mask & 1, 0);
    let mut out_ps: *const c_void = std::ptr::null();
    assert!(pipeline.flush_pixel_shader(&mut out_ps));
    assert_eq!(out_ps, ps);
    assert_eq!(
        pipeline.flush_samplers(),
        Some(sc::SlotRange { start: 0, count: 1 })
    );
    assert_eq!(pipeline.bound_samplers[0], default0);

    // gs_effect_set_next_sampler: the immediate override replaces the default
    // in both desired and hardware-bound slots.
    assert!(pipeline.set_sampler_immediate(0, override0));
    assert_eq!(pipeline.desired_samplers[0], override0);
    assert_eq!(pipeline.bound_samplers[0], override0);
    assert_eq!(pipeline.sampler_dirty_mask & 1, 0);

    // Loading the same shader again, with no NULL in between, restores its
    // default sampler as desired and dirty while the PS bind stays skipped.
    pipeline.set_pixel_shader(ps, Some(&defaults));
    assert_eq!(pipeline.cur_pixel_shader, ps);
    assert_eq!(pipeline.desired_samplers[0], default0);
    assert_eq!(pipeline.bound_samplers[0], override0);
    assert_eq!(pipeline.sampler_dirty_mask, 1);
    let mut out_ps: *const c_void = ptr(0x1);
    assert!(!pipeline.flush_pixel_shader(&mut out_ps));
    assert_eq!(out_ps, ptr(0x1));
    assert_eq!(
        pipeline.flush_samplers(),
        Some(sc::SlotRange { start: 0, count: 1 })
    );
    assert_eq!(pipeline.bound_samplers[0], default0);
    assert_eq!(pipeline.sampler_dirty_mask, 0);
}
