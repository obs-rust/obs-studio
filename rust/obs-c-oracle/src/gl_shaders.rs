//! The original shaders, programs and texture units of libobs-opengl
//! (`oracle/gl_shaders.c`), in a release and in an error-checking build.

use core::ffi::{c_char, c_int, c_void};

macro_rules! tables {
    ($($field:ident $release:ident $checked:ident ($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        /// The functions of one build. The names are the ones of
        /// `gl-shader.c.h` and `gl-subsystem.c.h` without the prefix.
        #[derive(Clone, Copy)]
        pub struct GlShaders {
            $(pub $field: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)*
        }
        unsafe extern "C" {
            $(
                fn $release($(_: $arg),*) $(-> $ret)?;
                fn $checked($(_: $arg),*) $(-> $ret)?;
            )*
        }
        pub const RELEASE: GlShaders = GlShaders { $($field: $release),* };
        pub const CHECKED: GlShaders = GlShaders { $($field: $checked),* };
    };
}

tables! {
    set_log oracle_gls_set_log oracle_glsc_set_log (Option<extern "C" fn(c_int, *const c_char)>);
    device_new oracle_gls_device_new oracle_glsc_device_new () -> *mut c_void;
    device_free oracle_gls_device_free oracle_glsc_device_free (*mut c_void);
    set_raw_sampler oracle_gls_set_raw_sampler oracle_glsc_set_raw_sampler (*mut c_void, *mut c_void);
    draw oracle_gls_draw oracle_glsc_draw (*mut c_void) -> bool;
    texture_create oracle_gls_texture_create oracle_glsc_texture_create (*mut c_void, u32, u32, c_int, u32, *const *const u8, u32) -> *mut c_void;
    texture_destroy oracle_gls_texture_destroy oracle_glsc_texture_destroy (*mut c_void);
    cubetexture_create oracle_gls_cubetexture_create oracle_glsc_cubetexture_create (*mut c_void, u32, c_int, u32, *const *const u8, u32) -> *mut c_void;
    cubetexture_destroy oracle_gls_cubetexture_destroy oracle_glsc_cubetexture_destroy (*mut c_void);
    samplerstate_create oracle_gls_samplerstate_create oracle_glsc_samplerstate_create (*mut c_void, *const c_void) -> *mut c_void;
    samplerstate_destroy oracle_gls_samplerstate_destroy oracle_glsc_samplerstate_destroy (*mut c_void);
    vertexshader_create oracle_gls_vertexshader_create oracle_glsc_vertexshader_create (*mut c_void, *const c_char, *const c_char, *mut *mut c_char) -> *mut c_void;
    pixelshader_create oracle_gls_pixelshader_create oracle_glsc_pixelshader_create (*mut c_void, *const c_char, *const c_char, *mut *mut c_char) -> *mut c_void;
    shader_destroy oracle_gls_shader_destroy oracle_glsc_shader_destroy (*mut c_void);
    shader_get_num_params oracle_gls_shader_get_num_params oracle_glsc_shader_get_num_params (*const c_void) -> c_int;
    shader_get_param_by_idx oracle_gls_shader_get_param_by_idx oracle_glsc_shader_get_param_by_idx (*mut c_void, u32) -> *mut c_void;
    shader_get_param_by_name oracle_gls_shader_get_param_by_name oracle_glsc_shader_get_param_by_name (*mut c_void, *const c_char) -> *mut c_void;
    shader_get_viewproj_matrix oracle_gls_shader_get_viewproj_matrix oracle_glsc_shader_get_viewproj_matrix (*const c_void) -> *mut c_void;
    shader_get_world_matrix oracle_gls_shader_get_world_matrix oracle_glsc_shader_get_world_matrix (*const c_void) -> *mut c_void;
    shader_get_param_info oracle_gls_shader_get_param_info oracle_glsc_shader_get_param_info (*const c_void, *mut c_void);
    shader_set_bool oracle_gls_shader_set_bool oracle_glsc_shader_set_bool (*mut c_void, bool);
    shader_set_float oracle_gls_shader_set_float oracle_glsc_shader_set_float (*mut c_void, f32);
    shader_set_int oracle_gls_shader_set_int oracle_glsc_shader_set_int (*mut c_void, c_int);
    shader_set_matrix3 oracle_gls_shader_set_matrix3 oracle_glsc_shader_set_matrix3 (*mut c_void, *const c_void);
    shader_set_matrix4 oracle_gls_shader_set_matrix4 oracle_glsc_shader_set_matrix4 (*mut c_void, *const c_void);
    shader_set_vec2 oracle_gls_shader_set_vec2 oracle_glsc_shader_set_vec2 (*mut c_void, *const c_void);
    shader_set_vec3 oracle_gls_shader_set_vec3 oracle_glsc_shader_set_vec3 (*mut c_void, *const c_void);
    shader_set_vec4 oracle_gls_shader_set_vec4 oracle_glsc_shader_set_vec4 (*mut c_void, *const c_void);
    shader_set_texture oracle_gls_shader_set_texture oracle_glsc_shader_set_texture (*mut c_void, *mut c_void);
    shader_set_val oracle_gls_shader_set_val oracle_glsc_shader_set_val (*mut c_void, *const c_void, usize);
    shader_set_default oracle_gls_shader_set_default oracle_glsc_shader_set_default (*mut c_void);
    shader_set_next_sampler oracle_gls_shader_set_next_sampler oracle_glsc_shader_set_next_sampler (*mut c_void, *mut c_void);
    load_texture oracle_gls_load_texture oracle_glsc_load_texture (*mut c_void, *mut c_void, c_int);
    load_texture_srgb oracle_gls_load_texture_srgb oracle_glsc_load_texture_srgb (*mut c_void, *mut c_void, c_int);
    load_samplerstate oracle_gls_load_samplerstate oracle_glsc_load_samplerstate (*mut c_void, *mut c_void, c_int);
    load_vertexshader oracle_gls_load_vertexshader oracle_glsc_load_vertexshader (*mut c_void, *mut c_void);
    load_pixelshader oracle_gls_load_pixelshader oracle_glsc_load_pixelshader (*mut c_void, *mut c_void);
    get_vertex_shader oracle_gls_get_vertex_shader oracle_glsc_get_vertex_shader (*const c_void) -> *mut c_void;
    get_pixel_shader oracle_gls_get_pixel_shader oracle_glsc_get_pixel_shader (*const c_void) -> *mut c_void;
}
