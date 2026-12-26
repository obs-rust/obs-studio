//! [`PORT`]: the port's drawing, render targets and render state behind the
//! same table as the C's. The devices, shaders and textures are the ones of
//! [`super::gl_port_shaders`].

use core::ffi::{c_char, c_int, c_void};

use obs_c_oracle::gl_drawing::GlDrawing;

use super::drawing::SCENE;
use super::gl_port::device::Device;
use super::gl_port::drawing::{self, Frustum, SwapChain, gs_rect};
use super::gl_port::gl::VertexArray;
use super::gl_port::state::{self, Switch};
use super::gl_port::textures::{self, Region, Shape};
use super::gl_port::{buffers, targets};

type Handle = *mut c_void;

/// `field = |args| call`, as functions of the C ABI.
macro_rules! table {
    ($($field:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)? = $call:expr;)*) => {
        $(unsafe extern "C" fn $field($($arg: $ty),*) $(-> $ret)? {
            // SAFETY: the tests keep the contract of the C functions.
            unsafe { $call }
        })*
        pub const PORT: GlDrawing = GlDrawing { set_scene, swapchain_new, $($field),* };
    };
}

type Effect = Option<extern "C" fn() -> Handle>;
type Update = Option<extern "C" fn(Handle)>;
type GetMatrix = Option<unsafe extern "C" fn(Handle)>;

/// The port gets [`SCENE`] with each draw.
unsafe extern "C" fn set_scene(_: Effect, _: Update, _: GetMatrix) {}

unsafe extern "C" fn swapchain_new(_device: Handle, width: u32, height: u32) -> Handle {
    Box::into_raw(Box::new(SwapChain { width, height })).cast()
}

table! {
    make_empty_vao(a: Handle) = { let device = &mut *a.cast::<Device>(); device.empty_array = Some(VertexArray::new(device.gl)); if let Some(array) = &mut device.empty_array { array.generate(); } };
    swapchain_free(a: Handle) = drop(Box::from_raw(a.cast::<SwapChain>()));
    set_swapchain(a: Handle, b: Handle) = (*a.cast::<Device>()).swap = b.cast();
    leave_context(a: Handle) = (*a.cast::<Device>()).leave_context();
    zstencil_create(a: Handle, b: u32, c: u32, d: c_int) -> Handle = targets::zstencil_create(a.cast(), b, c, d).cast();
    zstencil_destroy(a: Handle) = targets::zstencil_destroy(a.cast());
    vertexbuffer_create(a: Handle, b: Handle, c: u32) -> Handle = buffers::vertexbuffer_create(a.cast(), b.cast(), c).cast();
    vertexbuffer_destroy(a: Handle) = buffers::vertexbuffer_destroy(a.cast());
    load_vertexbuffer(a: Handle, b: Handle) = buffers::load_vertexbuffer(a.cast(), b.cast());
    indexbuffer_create(a: Handle, b: c_int, c: Handle, d: usize, e: u32) -> Handle = buffers::indexbuffer_create(a.cast(), b, c, d, e).cast();
    indexbuffer_destroy(a: Handle) = buffers::indexbuffer_destroy(a.cast());
    load_indexbuffer(a: Handle, b: Handle) = buffers::load_indexbuffer(a.cast(), b.cast());
    voltexture_create(a: Handle, b: u32, c: u32, d: u32, e: c_int, f: u32, g: *const *const u8, h: u32) -> Handle = textures::texture_create(a.cast(), Shape::Volume { width: b, height: c, depth: d }, e, f, g, h).cast();
    voltexture_destroy(a: Handle) = textures::texture_destroy(a.cast());
    copy_texture_region(a: Handle, b: Handle, c: u32, d: u32, e: Handle, f: u32, g: u32, h: u32, i: u32) = textures::copy_texture(a.cast(), b.cast(), e.cast(), Region { to: (c, d), from: (f, g), size: (h, i) });
    texture_get_obj(a: Handle) -> Handle = textures::texture_object(a.cast());
    get_color_space(a: Handle) -> c_int = (*a.cast::<Device>()).target.color_space;
    get_render_target(a: *const c_void) -> Handle = (*a.cast::<Device>()).target.texture.cast();
    get_zstencil_target(a: *const c_void) -> Handle = (*a.cast::<Device>()).target.depth.cast();
    set_render_target(a: Handle, b: Handle, c: Handle) = targets::set_render_target(a.cast(), b.cast(), c.cast(), None);
    set_render_target_with_color_space(a: Handle, b: Handle, c: Handle, d: c_int) = targets::set_render_target(a.cast(), b.cast(), c.cast(), Some(d));
    set_cube_render_target(a: Handle, b: Handle, c: c_int, d: Handle) = targets::set_cube_render_target(a.cast(), b.cast(), c, d.cast());
    enable_framebuffer_srgb(a: Handle, b: bool) = targets::enable_framebuffer_srgb(a.cast(), b);
    framebuffer_srgb_enabled(a: Handle) -> bool = (*a.cast::<Device>()).target.framebuffer_srgb;
    begin_scene(a: Handle) = drawing::begin_scene(a.cast());
    device_draw(a: Handle, b: c_int, c: u32, d: u32) = drawing::draw(a.cast(), &SCENE, b, c, d);
    clear(a: Handle, b: u32, c: *const c_void, d: f32, e: u8) = drawing::clear(a.cast(), b, c.cast(), d, e);
    set_cull_mode(a: Handle, b: c_int) = state::set_cull_mode(a.cast(), b);
    get_cull_mode(a: *const c_void) -> c_int = (*a.cast::<Device>()).cull_mode;
    enable_blending(a: Handle, b: bool) = state::enable((*a.cast::<Device>()).gl, Switch::Blending, b);
    enable_depth_test(a: Handle, b: bool) = state::enable((*a.cast::<Device>()).gl, Switch::DepthTest, b);
    enable_stencil_test(a: Handle, b: bool) = state::enable((*a.cast::<Device>()).gl, Switch::StencilTest, b);
    enable_stencil_write(a: Handle, b: bool) = state::enable_stencil_write((*a.cast::<Device>()).gl, b);
    enable_color(a: Handle, b: bool, c: bool, d: bool, e: bool) = state::enable_color((*a.cast::<Device>()).gl, [b, c, d, e]);
    blend_function(a: Handle, b: c_int, c: c_int) = state::blend_function((*a.cast::<Device>()).gl, b, c);
    blend_function_separate(a: Handle, b: c_int, c: c_int, d: c_int, e: c_int) = state::blend_function_separate((*a.cast::<Device>()).gl, [b, c], [d, e]);
    blend_op(a: Handle, b: c_int) = state::blend_op((*a.cast::<Device>()).gl, b);
    depth_function(a: Handle, b: c_int) = state::depth_function((*a.cast::<Device>()).gl, b);
    stencil_function(a: Handle, b: c_int, c: c_int) = state::stencil_function((*a.cast::<Device>()).gl, b, c);
    stencil_op(a: Handle, b: c_int, c: c_int, d: c_int, e: c_int) = state::stencil_op((*a.cast::<Device>()).gl, b, [c, d, e]);
    set_viewport(a: Handle, b: c_int, c: c_int, d: c_int, e: c_int) = drawing::set_viewport(a.cast(), gs_rect { x: b, y: c, cx: d, cy: e });
    get_viewport(a: *const c_void, b: Handle) = b.cast::<gs_rect>().write((*a.cast::<Device>()).viewport);
    set_scissor_rect(a: Handle, b: *const c_void) = drawing::set_scissor(a.cast(), b.cast::<gs_rect>().as_ref());
    ortho(a: Handle, left: f32, right: f32, top: f32, bottom: f32, near: f32, far: f32) = { let matrix = Frustum { left, right, top, bottom, near, far }.ortho(); (*a.cast::<Device>()).projection.current = matrix };
    frustum(a: Handle, left: f32, right: f32, top: f32, bottom: f32, near: f32, far: f32) = { let matrix = Frustum { left, right, top, bottom, near, far }.perspective(); (*a.cast::<Device>()).projection.current = matrix };
    projection_push(a: Handle) = (*a.cast::<Device>()).projection.push();
    projection_pop(a: Handle) = (*a.cast::<Device>()).projection.pop();
    debug_marker_begin(a: Handle, b: *const c_char, _c: *const f32) = drawing::marker_begin(a.cast(), b);
    debug_marker_end(a: Handle) = drawing::marker_end(a.cast());
}
