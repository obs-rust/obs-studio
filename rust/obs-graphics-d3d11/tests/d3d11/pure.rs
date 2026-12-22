//! Tier 1 tests for the device-free `gs_create` boot-path helpers.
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

use std::ffi::c_void;

use boot_path_pure::{
    BlendState, BufferDesc, GS_BLEND_INVSRCALPHA, GS_BLEND_ONE, GS_BLEND_OP_ADD, GS_BLEND_OP_MAX,
    GS_BLEND_SRCALPHA, ValidationError, buffer_desc, free_vb_data_with, gs_tvertarray, gs_vb_data,
    texture_vertex_stride, validate_header, validate_texture_vertex,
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
