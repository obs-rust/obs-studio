//! [`PORT`]: the port's shaders, programs and texture units behind the same
//! table as the C's.

use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr;

use obs_c_oracle::gl_shaders::GlShaders;

use super::alloc_count::uncounted;
use super::gl_port::buffers::Attrib;
use super::gl_port::device::{CopyMethod, Device};
use super::gl_port::gl::{Gl, VertexArray};
use super::gl_port::params::{Param, gs_shader_param_info};
use super::gl_port::samplers::Decode;
use super::gl_port::shaders::Stage;
use super::gl_port::textures::Shape;
use super::gl_port::{host, samplers, shaders, textures};

unsafe extern "C" fn set_log(_: Option<extern "C" fn(c_int, *const c_char)>) {}

/// As `draw()` in `gl_shaders.c`.
///
/// # Safety
/// A live device with both shaders loaded.
unsafe fn draw_with(device: *mut Device) -> bool {
    // SAFETY: as the caller promises.
    unsafe {
        let ready = shaders::use_program(device, |device, attribs| {
            VertexArray::new(device.gl).bind();
            for Attrib {
                ty,
                index,
                location,
            } in attribs
            {
                uncounted(|| {
                    let line = format!("attribute {} {index} at {location}", *ty as c_int);
                    host::log(host::LOG_DEBUG, &line);
                });
            }
        });
        if ready {
            shaders::update_params(device);
        }
        ready
    }
}

/// `field = |args| call`, as functions of the C ABI.
macro_rules! table {
    ($($field:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)? = $call:expr;)*) => {
        $(unsafe extern "C" fn $field($($arg: $ty),*) $(-> $ret)? {
            // SAFETY: the tests keep the contract of the C functions.
            unsafe { $call }
        })*
        pub const PORT: GlShaders = GlShaders { set_log, $($field),* };
    };
}

table! {
    device_new() -> *mut c_void = { let gl = Gl::current(); Box::into_raw(Box::new(Device::new(gl, false, CopyMethod::Arb))).cast() };
    device_free(a: *mut c_void) = drop(Box::from_raw(a.cast::<Device>()));
    set_raw_sampler(a: *mut c_void, b: *mut c_void) = (*a.cast::<Device>()).units.raw_sampler = b.cast();
    draw(a: *mut c_void) -> bool = draw_with(a.cast());
    texture_create(a: *mut c_void, b: u32, c: u32, d: c_int, e: u32, f: *const *const u8, g: u32) -> *mut c_void = textures::texture_create(a.cast(), Shape::Flat { width: b, height: c }, d, e, f, g).cast();
    texture_destroy(a: *mut c_void) = textures::texture_destroy(a.cast());
    cubetexture_create(a: *mut c_void, b: u32, c: c_int, d: u32, e: *const *const u8, f: u32) -> *mut c_void = textures::texture_create(a.cast(), Shape::Cube { size: b }, c, d, e, f).cast();
    cubetexture_destroy(a: *mut c_void) = textures::texture_destroy(a.cast());
    samplerstate_create(a: *mut c_void, b: *const c_void) -> *mut c_void = samplers::samplerstate_create(a.cast(), b.cast()).cast();
    samplerstate_destroy(a: *mut c_void) = samplers::samplerstate_destroy(a.cast());
    vertexshader_create(a: *mut c_void, b: *const c_char, c: *const c_char, d: *mut *mut c_char) -> *mut c_void = shaders::shader_from_text(a.cast(), Stage::Vertex, b, c, d).cast();
    pixelshader_create(a: *mut c_void, b: *const c_char, c: *const c_char, d: *mut *mut c_char) -> *mut c_void = shaders::shader_from_text(a.cast(), Stage::Pixel, b, c, d).cast();
    shader_destroy(a: *mut c_void) = shaders::shader_destroy(a.cast());
    shader_get_num_params(a: *const c_void) -> c_int = shaders::shader_params(a.cast()).len() as c_int;
    shader_get_param_by_idx(a: *mut c_void, b: u32) -> *mut c_void = shaders::shader_params(a.cast()).get(b as usize).map_or(ptr::null_mut(), |param| ptr::from_ref(param).cast_mut().cast());
    shader_get_param_by_name(a: *mut c_void, b: *const c_char) -> *mut c_void = shaders::param_by_name(a.cast(), CStr::from_ptr(b)).cast();
    shader_get_viewproj_matrix(a: *const c_void) -> *mut c_void = shaders::param_by_name(a.cast(), c"ViewProj").cast();
    shader_get_world_matrix(a: *const c_void) -> *mut c_void = shaders::param_by_name(a.cast(), c"World").cast();
    shader_get_param_info(a: *const c_void, b: *mut c_void) = { let param = &*a.cast::<Param>(); b.cast::<gs_shader_param_info>().write(gs_shader_param_info { ty: param.ty.raw(), name: param.name.as_ptr() }) };
    shader_set_bool(a: *mut c_void, b: bool) = { let value = c_int::from(b); (*a.cast::<Param>()).set_value(&raw const value) };
    shader_set_float(a: *mut c_void, b: f32) = (*a.cast::<Param>()).set_value(&raw const b);
    shader_set_int(a: *mut c_void, b: c_int) = (*a.cast::<Param>()).set_value(&raw const b);
    shader_set_matrix3(a: *mut c_void, b: *const c_void) = (*a.cast::<Param>()).set_matrix3(b);
    shader_set_matrix4(a: *mut c_void, b: *const c_void) = (*a.cast::<Param>()).set_value(b.cast::<[f32; 16]>());
    shader_set_vec2(a: *mut c_void, b: *const c_void) = (*a.cast::<Param>()).set_value(b.cast::<[f32; 2]>());
    shader_set_vec3(a: *mut c_void, b: *const c_void) = (*a.cast::<Param>()).set_value(b.cast::<[f32; 3]>());
    shader_set_vec4(a: *mut c_void, b: *const c_void) = (*a.cast::<Param>()).set_value(b.cast::<[f32; 4]>());
    shader_set_texture(a: *mut c_void, b: *mut c_void) = (*a.cast::<Param>()).texture.set(b.cast());
    shader_set_val(a: *mut c_void, b: *const c_void, c: usize) = (*a.cast::<Param>()).set_checked(core::slice::from_raw_parts(b.cast(), c));
    shader_set_default(a: *mut c_void) = (*a.cast::<Param>()).set_default();
    shader_set_next_sampler(a: *mut c_void, b: *mut c_void) = (*a.cast::<Param>()).next_sampler.set(b.cast());
    load_texture(a: *mut c_void, b: *mut c_void, c: c_int) = shaders::load_texture(a.cast(), b.cast(), c, Decode::Skip);
    load_texture_srgb(a: *mut c_void, b: *mut c_void, c: c_int) = shaders::load_texture(a.cast(), b.cast(), c, Decode::Srgb);
    load_samplerstate(a: *mut c_void, b: *mut c_void, c: c_int) = shaders::load_samplerstate(a.cast(), b.cast(), c);
    load_vertexshader(a: *mut c_void, b: *mut c_void) = shaders::load_vertexshader(a.cast(), b.cast());
    load_pixelshader(a: *mut c_void, b: *mut c_void) = shaders::load_pixelshader(a.cast(), b.cast());
    get_vertex_shader(a: *const c_void) -> *mut c_void = (*a.cast::<Device>()).vertex_shader.cast();
    get_pixel_shader(a: *const c_void) -> *mut c_void = (*a.cast::<Device>()).pixel_shader.cast();
}
