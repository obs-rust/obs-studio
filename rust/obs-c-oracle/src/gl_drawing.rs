//! The original drawing, render targets, render state and buffers of
//! libobs-opengl (`oracle/gl_shaders.c`), in a release and in an
//! error-checking build. The handles go with the functions of
//! [`crate::gl_shaders`], which are of the same two builds.

use core::ffi::{c_char, c_int, c_void};

/// The functions of a release and of an error-checking build of the same C.
macro_rules! tables {
    ($table:ident: $($field:ident $release:ident $checked:ident ($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        /// The functions of one build. The names are the ones of
        /// libobs-opengl without the prefix.
        #[derive(Clone, Copy)]
        pub struct $table {
            $(pub $field: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)*
        }
        unsafe extern "C" {
            $(
                fn $release($(_: $arg),*) $(-> $ret)?;
                fn $checked($(_: $arg),*) $(-> $ret)?;
            )*
        }
        pub const RELEASE: $table = $table { $($field: $release),* };
        pub const CHECKED: $table = $table { $($field: $checked),* };
    };
}
pub(crate) use tables;

tables! { GlDrawing:
    set_scene oracle_gls_set_scene oracle_glsc_set_scene (Option<extern "C" fn() -> *mut c_void>, Option<extern "C" fn(*mut c_void)>, Option<unsafe extern "C" fn(*mut c_void)>);
    make_empty_vao oracle_gls_make_empty_vao oracle_glsc_make_empty_vao (*mut c_void);
    swapchain_new oracle_gls_swapchain_new oracle_glsc_swapchain_new (*mut c_void, u32, u32) -> *mut c_void;
    swapchain_free oracle_gls_swapchain_free oracle_glsc_swapchain_free (*mut c_void);
    set_swapchain oracle_gls_set_swapchain oracle_glsc_set_swapchain (*mut c_void, *mut c_void);
    leave_context oracle_gls_leave_context oracle_glsc_leave_context (*mut c_void);
    zstencil_create oracle_gls_zstencil_create oracle_glsc_zstencil_create (*mut c_void, u32, u32, c_int) -> *mut c_void;
    zstencil_destroy oracle_gls_zstencil_destroy oracle_glsc_zstencil_destroy (*mut c_void);
    vertexbuffer_create oracle_gls_vertexbuffer_create oracle_glsc_vertexbuffer_create (*mut c_void, *mut c_void, u32) -> *mut c_void;
    vertexbuffer_destroy oracle_gls_vertexbuffer_destroy oracle_glsc_vertexbuffer_destroy (*mut c_void);
    load_vertexbuffer oracle_gls_load_vertexbuffer oracle_glsc_load_vertexbuffer (*mut c_void, *mut c_void);
    indexbuffer_create oracle_gls_indexbuffer_create oracle_glsc_indexbuffer_create (*mut c_void, c_int, *mut c_void, usize, u32) -> *mut c_void;
    indexbuffer_destroy oracle_gls_indexbuffer_destroy oracle_glsc_indexbuffer_destroy (*mut c_void);
    load_indexbuffer oracle_gls_load_indexbuffer oracle_glsc_load_indexbuffer (*mut c_void, *mut c_void);
    voltexture_create oracle_gls_voltexture_create oracle_glsc_voltexture_create (*mut c_void, u32, u32, u32, c_int, u32, *const *const u8, u32) -> *mut c_void;
    voltexture_destroy oracle_gls_voltexture_destroy oracle_glsc_voltexture_destroy (*mut c_void);
    copy_texture_region oracle_gls_copy_texture_region oracle_glsc_copy_texture_region (*mut c_void, *mut c_void, u32, u32, *mut c_void, u32, u32, u32, u32);
    texture_get_obj oracle_gls_texture_get_obj oracle_glsc_texture_get_obj (*mut c_void) -> *mut c_void;
    get_color_space oracle_gls_get_color_space oracle_glsc_get_color_space (*mut c_void) -> c_int;
    get_render_target oracle_gls_get_render_target oracle_glsc_get_render_target (*const c_void) -> *mut c_void;
    get_zstencil_target oracle_gls_get_zstencil_target oracle_glsc_get_zstencil_target (*const c_void) -> *mut c_void;
    set_render_target oracle_gls_set_render_target oracle_glsc_set_render_target (*mut c_void, *mut c_void, *mut c_void);
    set_render_target_with_color_space oracle_gls_set_render_target_with_color_space oracle_glsc_set_render_target_with_color_space (*mut c_void, *mut c_void, *mut c_void, c_int);
    set_cube_render_target oracle_gls_set_cube_render_target oracle_glsc_set_cube_render_target (*mut c_void, *mut c_void, c_int, *mut c_void);
    enable_framebuffer_srgb oracle_gls_enable_framebuffer_srgb oracle_glsc_enable_framebuffer_srgb (*mut c_void, bool);
    framebuffer_srgb_enabled oracle_gls_framebuffer_srgb_enabled oracle_glsc_framebuffer_srgb_enabled (*mut c_void) -> bool;
    begin_scene oracle_gls_begin_scene oracle_glsc_begin_scene (*mut c_void);
    device_draw oracle_gls_device_draw oracle_glsc_device_draw (*mut c_void, c_int, u32, u32);
    clear oracle_gls_clear oracle_glsc_clear (*mut c_void, u32, *const c_void, f32, u8);
    set_cull_mode oracle_gls_set_cull_mode oracle_glsc_set_cull_mode (*mut c_void, c_int);
    get_cull_mode oracle_gls_get_cull_mode oracle_glsc_get_cull_mode (*const c_void) -> c_int;
    enable_blending oracle_gls_enable_blending oracle_glsc_enable_blending (*mut c_void, bool);
    enable_depth_test oracle_gls_enable_depth_test oracle_glsc_enable_depth_test (*mut c_void, bool);
    enable_stencil_test oracle_gls_enable_stencil_test oracle_glsc_enable_stencil_test (*mut c_void, bool);
    enable_stencil_write oracle_gls_enable_stencil_write oracle_glsc_enable_stencil_write (*mut c_void, bool);
    enable_color oracle_gls_enable_color oracle_glsc_enable_color (*mut c_void, bool, bool, bool, bool);
    blend_function oracle_gls_blend_function oracle_glsc_blend_function (*mut c_void, c_int, c_int);
    blend_function_separate oracle_gls_blend_function_separate oracle_glsc_blend_function_separate (*mut c_void, c_int, c_int, c_int, c_int);
    blend_op oracle_gls_blend_op oracle_glsc_blend_op (*mut c_void, c_int);
    depth_function oracle_gls_depth_function oracle_glsc_depth_function (*mut c_void, c_int);
    stencil_function oracle_gls_stencil_function oracle_glsc_stencil_function (*mut c_void, c_int, c_int);
    stencil_op oracle_gls_stencil_op oracle_glsc_stencil_op (*mut c_void, c_int, c_int, c_int, c_int);
    set_viewport oracle_gls_set_viewport oracle_glsc_set_viewport (*mut c_void, c_int, c_int, c_int, c_int);
    get_viewport oracle_gls_get_viewport oracle_glsc_get_viewport (*const c_void, *mut c_void);
    set_scissor_rect oracle_gls_set_scissor_rect oracle_glsc_set_scissor_rect (*mut c_void, *const c_void);
    ortho oracle_gls_ortho oracle_glsc_ortho (*mut c_void, f32, f32, f32, f32, f32, f32);
    frustum oracle_gls_frustum oracle_glsc_frustum (*mut c_void, f32, f32, f32, f32, f32, f32);
    projection_push oracle_gls_projection_push oracle_glsc_projection_push (*mut c_void);
    projection_pop oracle_gls_projection_pop oracle_glsc_projection_pop (*mut c_void);
    debug_marker_begin oracle_gls_debug_marker_begin oracle_glsc_debug_marker_begin (*mut c_void, *const c_char, *const f32);
    debug_marker_end oracle_gls_debug_marker_end oracle_glsc_debug_marker_end (*mut c_void);
}
