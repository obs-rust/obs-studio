//! `oracle_*` builds of the textures, samplers and staging surfaces of
//! `libobs-opengl` (oracle/gl_textures.c).
//!
//! [`RELEASE`] does not check the GL calls made on every frame, [`CHECKED`]
//! does, as a debug build of OBS.

use core::ffi::{c_char, c_int, c_void};

/// One build of the C. Handles are the C's pointers.
#[derive(Clone, Copy)]
pub struct GlTextures {
    pub set_log: unsafe extern "C" fn(Option<extern "C" fn(c_int, *const c_char)>),
    /// With an `enum copy_type`.
    pub device_new: unsafe extern "C" fn(c_int) -> *mut c_void,
    pub device_free: unsafe extern "C" fn(*mut c_void),
    pub texture_create: unsafe extern "C" fn(
        *mut c_void,
        u32,
        u32,
        c_int,
        u32,
        *const *const u8,
        u32,
    ) -> *mut c_void,
    pub voltexture_create: unsafe extern "C" fn(
        *mut c_void,
        u32,
        u32,
        u32,
        c_int,
        u32,
        *const *const u8,
        u32,
    ) -> *mut c_void,
    pub cubetexture_create:
        unsafe extern "C" fn(*mut c_void, u32, c_int, u32, *const *const u8, u32) -> *mut c_void,
    pub texture_destroy: unsafe extern "C" fn(*mut c_void),
    pub cubetexture_destroy: unsafe extern "C" fn(*mut c_void),
    pub voltexture_destroy: unsafe extern "C" fn(*mut c_void),
    pub texture_get_width: unsafe extern "C" fn(*const c_void) -> u32,
    pub texture_get_height: unsafe extern "C" fn(*const c_void) -> u32,
    pub texture_get_color_format: unsafe extern "C" fn(*const c_void) -> c_int,
    pub cubetexture_get_color_format: unsafe extern "C" fn(*const c_void) -> c_int,
    pub cubetexture_get_size: unsafe extern "C" fn(*const c_void) -> u32,
    pub get_texture_type: unsafe extern "C" fn(*const c_void) -> c_int,
    pub texture_is_rect: unsafe extern "C" fn(*const c_void) -> bool,
    pub texture_get_obj: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    pub texture_map: unsafe extern "C" fn(*mut c_void, *mut *mut u8, *mut u32) -> bool,
    pub texture_unmap: unsafe extern "C" fn(*mut c_void),
    pub copy_texture: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void),
    pub copy_texture_region:
        unsafe extern "C" fn(*mut c_void, *mut c_void, u32, u32, *mut c_void, u32, u32, u32, u32),
    pub stagesurface_create: unsafe extern "C" fn(*mut c_void, u32, u32, c_int) -> *mut c_void,
    pub stagesurface_destroy: unsafe extern "C" fn(*mut c_void),
    pub stagesurface_get_width: unsafe extern "C" fn(*const c_void) -> u32,
    pub stagesurface_get_height: unsafe extern "C" fn(*const c_void) -> u32,
    pub stagesurface_get_color_format: unsafe extern "C" fn(*const c_void) -> c_int,
    pub stagesurface_map: unsafe extern "C" fn(*mut c_void, *mut *mut u8, *mut u32) -> bool,
    pub stagesurface_unmap: unsafe extern "C" fn(*mut c_void),
    pub stage_texture: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void),
    /// `device_stage_texture` as built for macOS.
    pub stage_texture_macos: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void),
    pub samplerstate_create: unsafe extern "C" fn(*mut c_void, *const c_void) -> *mut c_void,
    pub samplerstate_destroy: unsafe extern "C" fn(*mut c_void),
}

macro_rules! build {
    ($table:ident, $($field:ident = $symbol:ident($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        pub const $table: GlTextures = {
            unsafe extern "C" { $(fn $symbol($(_: $arg),*) $(-> $ret)?;)* }
            GlTextures { $($field: $symbol),* }
        };
    };
}

build! {
    RELEASE,
    set_log = oracle_glt_set_log(Option<extern "C" fn(c_int, *const c_char)>);
    device_new = oracle_glt_device_new(c_int) -> *mut c_void;
    device_free = oracle_glt_device_free(*mut c_void);
    texture_create = oracle_glt_texture_create(*mut c_void, u32, u32, c_int, u32, *const *const u8, u32) -> *mut c_void;
    voltexture_create = oracle_glt_voltexture_create(*mut c_void, u32, u32, u32, c_int, u32, *const *const u8, u32) -> *mut c_void;
    cubetexture_create = oracle_glt_cubetexture_create(*mut c_void, u32, c_int, u32, *const *const u8, u32) -> *mut c_void;
    texture_destroy = oracle_glt_texture_destroy(*mut c_void);
    cubetexture_destroy = oracle_glt_cubetexture_destroy(*mut c_void);
    voltexture_destroy = oracle_glt_voltexture_destroy(*mut c_void);
    texture_get_width = oracle_glt_texture_get_width(*const c_void) -> u32;
    texture_get_height = oracle_glt_texture_get_height(*const c_void) -> u32;
    texture_get_color_format = oracle_glt_texture_get_color_format(*const c_void) -> c_int;
    cubetexture_get_color_format = oracle_glt_cubetexture_get_color_format(*const c_void) -> c_int;
    cubetexture_get_size = oracle_glt_cubetexture_get_size(*const c_void) -> u32;
    get_texture_type = oracle_glt_get_texture_type(*const c_void) -> c_int;
    texture_is_rect = oracle_glt_texture_is_rect(*const c_void) -> bool;
    texture_get_obj = oracle_glt_texture_get_obj(*mut c_void) -> *mut c_void;
    texture_map = oracle_glt_texture_map(*mut c_void, *mut *mut u8, *mut u32) -> bool;
    texture_unmap = oracle_glt_texture_unmap(*mut c_void);
    copy_texture = oracle_glt_copy_texture(*mut c_void, *mut c_void, *mut c_void);
    copy_texture_region = oracle_glt_copy_texture_region(*mut c_void, *mut c_void, u32, u32, *mut c_void, u32, u32, u32, u32);
    stagesurface_create = oracle_glt_stagesurface_create(*mut c_void, u32, u32, c_int) -> *mut c_void;
    stagesurface_destroy = oracle_glt_stagesurface_destroy(*mut c_void);
    stagesurface_get_width = oracle_glt_stagesurface_get_width(*const c_void) -> u32;
    stagesurface_get_height = oracle_glt_stagesurface_get_height(*const c_void) -> u32;
    stagesurface_get_color_format = oracle_glt_stagesurface_get_color_format(*const c_void) -> c_int;
    stagesurface_map = oracle_glt_stagesurface_map(*mut c_void, *mut *mut u8, *mut u32) -> bool;
    stagesurface_unmap = oracle_glt_stagesurface_unmap(*mut c_void);
    stage_texture = oracle_glt_stage_texture(*mut c_void, *mut c_void, *mut c_void);
    stage_texture_macos = oracle_glt_stage_texture_macos(*mut c_void, *mut c_void, *mut c_void);
    samplerstate_create = oracle_glt_samplerstate_create(*mut c_void, *const c_void) -> *mut c_void;
    samplerstate_destroy = oracle_glt_samplerstate_destroy(*mut c_void);
}

build! {
    CHECKED,
    set_log = oracle_gltc_set_log(Option<extern "C" fn(c_int, *const c_char)>);
    device_new = oracle_gltc_device_new(c_int) -> *mut c_void;
    device_free = oracle_gltc_device_free(*mut c_void);
    texture_create = oracle_gltc_texture_create(*mut c_void, u32, u32, c_int, u32, *const *const u8, u32) -> *mut c_void;
    voltexture_create = oracle_gltc_voltexture_create(*mut c_void, u32, u32, u32, c_int, u32, *const *const u8, u32) -> *mut c_void;
    cubetexture_create = oracle_gltc_cubetexture_create(*mut c_void, u32, c_int, u32, *const *const u8, u32) -> *mut c_void;
    texture_destroy = oracle_gltc_texture_destroy(*mut c_void);
    cubetexture_destroy = oracle_gltc_cubetexture_destroy(*mut c_void);
    voltexture_destroy = oracle_gltc_voltexture_destroy(*mut c_void);
    texture_get_width = oracle_gltc_texture_get_width(*const c_void) -> u32;
    texture_get_height = oracle_gltc_texture_get_height(*const c_void) -> u32;
    texture_get_color_format = oracle_gltc_texture_get_color_format(*const c_void) -> c_int;
    cubetexture_get_color_format = oracle_gltc_cubetexture_get_color_format(*const c_void) -> c_int;
    cubetexture_get_size = oracle_gltc_cubetexture_get_size(*const c_void) -> u32;
    get_texture_type = oracle_gltc_get_texture_type(*const c_void) -> c_int;
    texture_is_rect = oracle_gltc_texture_is_rect(*const c_void) -> bool;
    texture_get_obj = oracle_gltc_texture_get_obj(*mut c_void) -> *mut c_void;
    texture_map = oracle_gltc_texture_map(*mut c_void, *mut *mut u8, *mut u32) -> bool;
    texture_unmap = oracle_gltc_texture_unmap(*mut c_void);
    copy_texture = oracle_gltc_copy_texture(*mut c_void, *mut c_void, *mut c_void);
    copy_texture_region = oracle_gltc_copy_texture_region(*mut c_void, *mut c_void, u32, u32, *mut c_void, u32, u32, u32, u32);
    stagesurface_create = oracle_gltc_stagesurface_create(*mut c_void, u32, u32, c_int) -> *mut c_void;
    stagesurface_destroy = oracle_gltc_stagesurface_destroy(*mut c_void);
    stagesurface_get_width = oracle_gltc_stagesurface_get_width(*const c_void) -> u32;
    stagesurface_get_height = oracle_gltc_stagesurface_get_height(*const c_void) -> u32;
    stagesurface_get_color_format = oracle_gltc_stagesurface_get_color_format(*const c_void) -> c_int;
    stagesurface_map = oracle_gltc_stagesurface_map(*mut c_void, *mut *mut u8, *mut u32) -> bool;
    stagesurface_unmap = oracle_gltc_stagesurface_unmap(*mut c_void);
    stage_texture = oracle_gltc_stage_texture(*mut c_void, *mut c_void, *mut c_void);
    stage_texture_macos = oracle_gltc_stage_texture_macos(*mut c_void, *mut c_void, *mut c_void);
    samplerstate_create = oracle_gltc_samplerstate_create(*mut c_void, *const c_void) -> *mut c_void;
    samplerstate_destroy = oracle_gltc_samplerstate_destroy(*mut c_void);
}

/// Oracle-only hooks for the device's current framebuffer.
#[derive(Clone, Copy)]
pub struct GlFramebufferHooks {
    /// The texture's framebuffer becomes the device's, as drawing to it does.
    pub use_texture_fbo: unsafe extern "C" fn(*mut c_void, *mut c_void),
    pub device_has_fbo: unsafe extern "C" fn(*const c_void) -> bool,
}

unsafe extern "C" {
    fn oracle_glt_use_texture_fbo(device: *mut c_void, texture: *mut c_void);
    fn oracle_glt_device_has_fbo(device: *const c_void) -> bool;
    fn oracle_gltc_use_texture_fbo(device: *mut c_void, texture: *mut c_void);
    fn oracle_gltc_device_has_fbo(device: *const c_void) -> bool;
}

pub const RELEASE_FRAMEBUFFER: GlFramebufferHooks = GlFramebufferHooks {
    use_texture_fbo: oracle_glt_use_texture_fbo,
    device_has_fbo: oracle_glt_device_has_fbo,
};

pub const CHECKED_FRAMEBUFFER: GlFramebufferHooks = GlFramebufferHooks {
    use_texture_fbo: oracle_gltc_use_texture_fbo,
    device_has_fbo: oracle_gltc_device_has_fbo,
};
