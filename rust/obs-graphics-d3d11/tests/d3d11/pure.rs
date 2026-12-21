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
