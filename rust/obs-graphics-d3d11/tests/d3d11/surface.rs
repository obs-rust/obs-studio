//! The export surface of the backend module: every symbol `libobs` hard-
//! requires from a renderer must resolve in the built DLL, and the optional
//! GPU queries the C backend never exports must stay absent. This is the
//! load contract `gs_create()` checks before it picks a module
//! (`libobs/graphics/graphics-imports.c.h`): a missing hard-required symbol
//! fails the whole load with "Could not load function '%s'".

use super::dll;

/// The 140 `GRAPHICS_IMPORT` symbols of
/// `libobs/graphics/graphics-imports.c.h` plus the three the C D3D11 backend
/// exports beyond them: `device_enum_adapters`, `device_gdi_texture_available`
/// and `device_shared_texture_available`.
const REQUIRED: [&str; 143] = [
    "device_get_name",
    "device_get_type",
    "device_enum_adapters",
    "device_preprocessor_name",
    "device_create",
    "device_destroy",
    "device_enter_context",
    "device_leave_context",
    "device_get_device_obj",
    "device_swapchain_create",
    "device_resize",
    "device_get_color_space",
    "device_update_color_space",
    "device_get_size",
    "device_get_width",
    "device_get_height",
    "device_texture_create",
    "device_cubetexture_create",
    "device_voltexture_create",
    "device_zstencil_create",
    "device_stagesurface_create",
    "device_samplerstate_create",
    "device_vertexshader_create",
    "device_pixelshader_create",
    "device_vertexbuffer_create",
    "device_indexbuffer_create",
    "device_timer_create",
    "device_timer_range_create",
    "device_get_texture_type",
    "device_load_vertexbuffer",
    "device_load_indexbuffer",
    "device_load_texture",
    "device_load_samplerstate",
    "device_load_vertexshader",
    "device_load_pixelshader",
    "device_load_default_samplerstate",
    "device_get_vertex_shader",
    "device_get_pixel_shader",
    "device_get_render_target",
    "device_get_zstencil_target",
    "device_set_render_target",
    "device_set_render_target_with_color_space",
    "device_set_cube_render_target",
    "device_enable_framebuffer_srgb",
    "device_framebuffer_srgb_enabled",
    "device_copy_texture",
    "device_copy_texture_region",
    "device_stage_texture",
    "device_begin_frame",
    "device_begin_scene",
    "device_draw",
    "device_end_scene",
    "device_load_swapchain",
    "device_clear",
    "device_is_present_ready",
    "device_present",
    "device_flush",
    "device_set_cull_mode",
    "device_get_cull_mode",
    "device_enable_blending",
    "device_enable_depth_test",
    "device_enable_stencil_test",
    "device_enable_stencil_write",
    "device_enable_color",
    "device_blend_function",
    "device_blend_function_separate",
    "device_blend_op",
    "device_depth_function",
    "device_stencil_function",
    "device_stencil_op",
    "device_set_viewport",
    "device_get_viewport",
    "device_set_scissor_rect",
    "device_ortho",
    "device_frustum",
    "device_projection_push",
    "device_projection_pop",
    "gs_swapchain_destroy",
    "gs_texture_destroy",
    "gs_texture_get_width",
    "gs_texture_get_height",
    "gs_texture_get_color_format",
    "gs_texture_map",
    "gs_texture_unmap",
    "gs_texture_get_obj",
    "gs_cubetexture_destroy",
    "gs_cubetexture_get_size",
    "gs_cubetexture_get_color_format",
    "gs_voltexture_destroy",
    "gs_voltexture_get_width",
    "gs_voltexture_get_height",
    "gs_voltexture_get_depth",
    "gs_voltexture_get_color_format",
    "gs_stagesurface_destroy",
    "gs_stagesurface_get_width",
    "gs_stagesurface_get_height",
    "gs_stagesurface_get_color_format",
    "gs_stagesurface_map",
    "gs_stagesurface_unmap",
    "gs_zstencil_destroy",
    "gs_samplerstate_destroy",
    "gs_vertexbuffer_destroy",
    "gs_vertexbuffer_flush",
    "gs_vertexbuffer_flush_direct",
    "gs_vertexbuffer_get_data",
    "gs_indexbuffer_destroy",
    "gs_indexbuffer_flush",
    "gs_indexbuffer_flush_direct",
    "gs_indexbuffer_get_data",
    "gs_indexbuffer_get_num_indices",
    "gs_indexbuffer_get_type",
    "gs_timer_destroy",
    "gs_timer_begin",
    "gs_timer_end",
    "gs_timer_get_data",
    "gs_timer_range_destroy",
    "gs_timer_range_begin",
    "gs_timer_range_end",
    "gs_timer_range_get_data",
    "gs_shader_destroy",
    "gs_shader_get_num_params",
    "gs_shader_get_param_by_idx",
    "gs_shader_get_param_by_name",
    "gs_shader_get_viewproj_matrix",
    "gs_shader_get_world_matrix",
    "gs_shader_get_param_info",
    "gs_shader_set_bool",
    "gs_shader_set_float",
    "gs_shader_set_int",
    "gs_shader_set_matrix3",
    "gs_shader_set_matrix4",
    "gs_shader_set_vec2",
    "gs_shader_set_vec3",
    "gs_shader_set_vec4",
    "gs_shader_set_texture",
    "gs_shader_set_val",
    "gs_shader_set_default",
    "gs_shader_set_next_sampler",
    "device_is_monitor_hdr",
    "device_debug_marker_begin",
    "device_debug_marker_end",
    "device_gdi_texture_available",
    "device_shared_texture_available",
];

/// The 26 `GRAPHICS_IMPORT_OPTIONAL` exports of the C backend: 22 from
/// `libobs/graphics/graphics-imports-windows.h:8-29` and the four NV12/P010
/// entries declared in `libobs/graphics/graphics-internal.h:209-215`
/// (obs-rust/obs-studio#7437). `libobs` tolerates their absence, but this
/// slice exports every one of them.
const OPTIONAL_EXPORTS: [&str; 26] = [
    // desktop duplicator (8)
    "device_get_duplicator_monitor_info",
    "device_duplicator_get_monitor_index",
    "device_duplicator_create",
    "gs_duplicator_destroy",
    "gs_duplicator_update_frame",
    "gs_duplicator_get_texture",
    "gs_duplicator_get_color_space",
    "gs_duplicator_get_sdr_white_level",
    // NV12 / P010 (6)
    "device_nv12_available",
    "device_p010_available",
    "device_texture_create_nv12",
    "device_texture_create_p010",
    "device_stagesurface_create_nv12",
    "device_stagesurface_create_p010",
    // GDI (3)
    "device_texture_create_gdi",
    "gs_texture_get_dc",
    "gs_texture_release_dc",
    // shared / NT-shared / keyed-mutex (6)
    "device_texture_open_shared",
    "device_texture_open_nt_shared",
    "device_texture_get_shared_handle",
    "device_texture_wrap_obj",
    "device_texture_acquire_sync",
    "device_texture_release_sync",
    // loss callbacks + fast clear (3)
    "device_register_loss_callbacks",
    "device_unregister_loss_callbacks",
    "device_can_adapter_fast_clear",
];

#[test]
fn every_optional_export_resolves() {
    let module = dll::load();
    let missing: Vec<&str> = OPTIONAL_EXPORTS
        .iter()
        .copied()
        .filter(|name| dll::addr(module, name).is_null())
        .collect();
    assert!(
        missing.is_empty(),
        "the backend module does not export {} optional symbol(s): {missing:?}",
        missing.len()
    );
}

#[test]
fn every_hard_required_export_resolves() {
    let module = dll::load();
    let missing: Vec<&str> = REQUIRED
        .iter()
        .copied()
        .filter(|name| dll::addr(module, name).is_null())
        .collect();
    assert!(
        missing.is_empty(),
        "the backend module does not export {} required symbol(s): {missing:?}",
        missing.len()
    );
}

#[test]
fn optional_gpu_queries_stay_absent() {
    // The C backend in `libobs-d3d11/` never exports these; `libobs` loads
    // them with GRAPHICS_IMPORT_OPTIONAL and tolerates their absence (the
    // viewport falls back to its own maximum texture size). The Rust backend
    // keeps that parity instead of stubbing them.
    let module = dll::load();
    for name in [
        "gpu_get_driver_version",
        "gpu_get_renderer",
        "gpu_get_dmem",
        "gpu_get_smem",
        "device_get_max_texture_size",
    ] {
        assert!(
            dll::addr(module, name).is_null(),
            "{name} must stay absent (C parity)"
        );
    }
}
