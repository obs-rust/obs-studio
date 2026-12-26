//! Render targets, render state and drawing against the C: the same GL calls
//! in the same order, the same log and the same results, also when any one of
//! the calls fails. Where the port differs on purpose, it is checked alone.

use core::ffi::{CStr, c_int, c_void};
use core::ptr;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use obs_c_oracle::gl_drawing::{self, GlDrawing};
use obs_c_oracle::gl_shaders::{self, GlShaders};

use super::alloc_count::{allocations, uncounted};
use super::buffers::{Vertices, block};
use super::gl_port::device::{CopyMethod, Device};
use super::gl_port::drawing::{Matrix, Scene, gs_rect};
use super::glsl::port::Stage;
use super::recorder::{
    Failure, Recording, TOO_MANY_ERRORS, assert_same, note, record, set_anisotropy,
};
use super::shaders::{param, shader};
use super::textures::GS_RGBA;
use super::{gl_port_drawing, gl_port_shaders};

type Handle = *mut c_void;
const NONE: Handle = ptr::null_mut();

const GS_DYNAMIC: u32 = 1 << 1;
const GS_RENDER_TARGET: u32 = 1 << 2;
const GS_TRIS: c_int = 3;
const GS_Z24_S8: c_int = 2;

/// All functions of one build. The handles of the two tables go together.
#[derive(Clone, Copy)]
pub struct Api {
    pub shaders: GlShaders,
    pub drawing: GlDrawing,
}

pub const PORT: Api = Api {
    shaders: gl_port_shaders::PORT,
    drawing: gl_port_drawing::PORT,
};
pub const RELEASE: Api = Api {
    shaders: gl_shaders::RELEASE,
    drawing: gl_drawing::RELEASE,
};
pub const CHECKED: Api = Api {
    shaders: gl_shaders::CHECKED,
    drawing: gl_drawing::CHECKED,
};

thread_local! {
    /// What `gs_effect_update_params()` does, or no effect.
    static EFFECT: RefCell<Option<Rc<dyn Fn()>>> = const { RefCell::new(None) };
    static MATRIX: Cell<Matrix> = const { Cell::new([[0.0; 4]; 4]) };
}

extern "C" fn get_effect() -> Handle {
    // Any address: only the fakes here look at it.
    if EFFECT.with_borrow(Option::is_some) {
        ptr::dangling_mut::<u64>().cast()
    } else {
        NONE
    }
}

extern "C" fn update_params(effect: Handle) {
    assert!(!effect.is_null());
    uncounted(|| note("gs_effect_update_params".into()));
    let steps = EFFECT.with_borrow(Clone::clone).unwrap();
    steps();
}

unsafe extern "C" fn get_matrix(matrix: Handle) {
    // SAFETY: an out parameter.
    unsafe { matrix.cast::<Matrix>().write(MATRIX.get()) };
}

/// libobs, for the port.
pub const SCENE: Scene = Scene {
    effect: get_effect,
    update_params,
    matrix: get_matrix,
};

/// The same for the C.
pub fn install_scene(api: &GlDrawing) {
    // SAFETY: the functions stay.
    unsafe { (api.set_scene)(Some(get_effect), Some(update_params), Some(get_matrix)) };
}

/// Sets what the next draws call back, and the matrix that they get.
pub fn set_scene(effect: Option<Rc<dyn Fn()>>, matrix: Matrix) {
    EFFECT.set(effect);
    MATRIX.set(matrix);
}

type Steps<'a> = &'a dyn Fn(&Api, Handle);

fn run(api: &Api, checked: bool, failure: Option<Failure>, steps: Steps<'_>) -> Recording {
    let _anisotropy = set_anisotropy(true);
    let recording = record(checked, failure, || {
        // SAFETY: a new device, freed after its last use.
        unsafe {
            let device = (api.shaders.device_new)();
            steps(api, device);
            (api.shaders.device_free)(device);
        }
    });
    set_scene(None, Matrix::default());
    recording
}

/// Returns the number of calls.
fn compare_run(checked: bool, failure: Option<Failure>, steps: Steps<'_>) -> usize {
    let api = if checked { CHECKED } else { RELEASE };
    let c = run(&api, checked, failure, steps);
    let port = run(&PORT, checked, failure, steps);
    assert_same(&format!("checked {checked}, {failure:?}"), port, &c);
    c.calls
}

/// Compares the steps without a failure, and with each call failing.
fn compare_failures(steps: Steps<'_>) {
    for checked in [false, true] {
        let calls = compare_run(checked, None, steps);
        assert_ne!(calls, 0);
        for call in 0..calls {
            for errors in [1, TOO_MANY_ERRORS] {
                compare_run(checked, Some(Failure { call, errors }), steps);
            }
        }
    }
}

const VERTEX: &CStr = c"uniform float4x4 ViewProj;
struct In { float4 pos : POSITION; float2 uv : TEXCOORD0; };
struct Out { float4 pos : POSITION; float2 uv : TEXCOORD0; };
Out main(In v) { Out o; o.pos = mul(v.pos, ViewProj); o.uv = v.uv; return o; }
";
/// Without the matrix and without a vertex buffer.
const BARE_VERTEX: &CStr = c"struct In { uint id : VERTEXID; };
struct Out { float4 pos : POSITION; float2 uv : TEXCOORD0; };
Out main(In v) { Out o; o.pos = float4(0.0, 0.0, 0.0, 1.0); o.uv = float2(0.0, 0.0); return o; }
";
const PIXEL: &CStr = c"uniform texture2d image;
uniform float4 tint = {1.0, 0.5, 0.25, 1.0};
sampler_state smp { Filter = Linear; AddressU = Clamp; AddressV = Clamp; };
struct In { float4 pos : POSITION; float2 uv : TEXCOORD0; };
float4 main(In v) : TARGET { return image.Sample(smp, v.uv) * tint; }
";
const OTHER_PIXEL: &CStr = c"uniform float4 other = {1.0, 2.0, 3.0, 4.0};
struct In { float4 pos : POSITION; float2 uv : TEXCOORD0; };
float4 main(In v) : TARGET { return other; }
";
const UNLINKABLE_PIXEL: &CStr = c"uniform float link_error;
struct In { float4 pos : POSITION; float2 uv : TEXCOORD0; };
float4 main(In v) : TARGET { return float4(link_error, 0.0, 0.0, 0.0); }
";

/// Different numbers in every place.
const TURN: Matrix = [
    [1.0, 0.5, -0.25, 0.1],
    [0.3, 2.0, 0.7, -0.6],
    [-1.5, 0.2, 3.0, 0.9],
    [10.0, 20.0, -30.0, 1.0],
];

/// A 4x4 texture. Null when GL fails.
///
/// # Safety
/// A live device.
pub unsafe fn target(api: &Api, device: Handle, flags: u32) -> Handle {
    // SAFETY: as the caller promises.
    unsafe { (api.shaders.texture_create)(device, 4, 4, GS_RGBA, 1, ptr::null(), flags) }
}

/// A 4x4 cube texture to draw to. Null when GL fails.
///
/// # Safety
/// A live device.
pub unsafe fn cube(api: &Api, device: Handle, flags: u32) -> Handle {
    // SAFETY: as the caller promises.
    unsafe { (api.shaders.cubetexture_create)(device, 4, GS_RGBA, 1, ptr::null(), flags) }
}

/// Null when GL fails.
///
/// # Safety
/// A live device.
unsafe fn vertices(api: &Api, device: Handle, num: usize) -> Handle {
    let data = Vertices {
        num,
        points: true,
        normals: false,
        tangents: false,
        colors: false,
        textures: vec![2],
        seed: 1,
    };
    // SAFETY: as the caller promises. The buffer takes over the data.
    unsafe { (api.drawing.vertexbuffer_create)(device, data.data(), 0) }
}

/// Draws, and writes down where the draw is in the trace.
///
/// # Safety
/// A live device.
unsafe fn draw(api: &Api, device: Handle, mode: c_int, start: u32, count: u32) {
    note(format!("draw {mode} {start} {count}"));
    // SAFETY: as the caller promises.
    unsafe { (api.drawing.device_draw)(device, mode, start, count) };
}

/// Notes what the device says about itself.
///
/// # Safety
/// A live device.
unsafe fn describe(api: &Api, device: Handle, known: &[Handle]) {
    let place = |handle: Handle| {
        if handle.is_null() {
            "none".to_owned()
        } else {
            format!("{:?}", known.iter().position(|&it| it == handle))
        }
    };
    // SAFETY: as the caller promises.
    unsafe {
        let mut viewport = gs_rect::default();
        (api.drawing.get_viewport)(device, (&raw mut viewport).cast());
        note(format!(
            "target {}, depth {}, space {}, srgb {}, cull {}, {viewport:?}",
            place((api.drawing.get_render_target)(device)),
            place((api.drawing.get_zstencil_target)(device)),
            (api.drawing.get_color_space)(device),
            (api.drawing.framebuffer_srgb_enabled)(device),
            (api.drawing.get_cull_mode)(device),
        ));
    }
}

fn position(trace: &[String], text: &str) -> usize {
    trace.iter().position(|line| line == text).unwrap()
}

/// The lines between two notes.
fn between<'a>(trace: &'a [String], from: &str, to: &str) -> &'a [String] {
    &trace[position(trace, from) + 1..position(trace, to)]
}

fn has(lines: &[String], start: &str) -> bool {
    lines.iter().any(|line| line.starts_with(start))
}

/// With and without a target, a vertex buffer, indices and an effect that sets
/// parameters while the draw runs.
#[test]
fn draws_make_the_same_calls() {
    compare_failures(&|api, device| {
        let (s, d) = (api.shaders, api.drawing);
        // SAFETY: live handles. Nothing is drawn if GL did not make one.
        unsafe {
            (d.make_empty_vao)(device);
            let vertex = shader(&s, device, Stage::Vertex, VERTEX);
            let bare = shader(&s, device, Stage::Vertex, BARE_VERTEX);
            let pixel = shader(&s, device, Stage::Pixel, PIXEL);
            let other = shader(&s, device, Stage::Pixel, OTHER_PIXEL);
            let image = target(api, device, 0);
            let onto = target(api, device, GS_RENDER_TARGET);
            let points = vertices(api, device, 6);
            let short = block(&[0_u16, 1, 2, 3]);
            let long = block(&[0_u32, 1, 2]);
            let indices = [
                (d.indexbuffer_create)(device, 0, short, 4, 0),
                (d.indexbuffer_create)(device, 1, long, 3, GS_DYNAMIC),
            ];
            let swap = (d.swapchain_new)(device, 64, 48);
            (d.ortho)(device, 0.0, 64.0, 0.0, 48.0, -100.0, 100.0);

            let made = [vertex, bare, pixel, other, image, onto, points];
            if made.iter().all(|it| !it.is_null()) {
                let tint = param(&s, pixel, c"tint");
                let picture = param(&s, pixel, c"image");
                let count = Cell::new(0.0_f32);
                let effect: Rc<dyn Fn()> = Rc::new(move || {
                    count.set(count.get() + 1.0);
                    let values = [count.get(); 4];
                    (s.shader_set_val)(tint, values.as_ptr().cast(), 16);
                    (s.shader_set_texture)(picture, image);
                });
                set_scene(Some(effect), TURN);
                (s.load_vertexshader)(device, vertex);
                (s.load_pixelshader)(device, pixel);
                (d.load_vertexbuffer)(device, points);
                (d.set_swapchain)(device, swap);
                draw(api, device, GS_TRIS, 0, 0);
                draw(api, device, GS_TRIS, 3, 3);
                for buffer in indices {
                    (d.load_indexbuffer)(device, buffer);
                    draw(api, device, GS_TRIS, 0, 0);
                    draw(api, device, GS_TRIS, 1, 2);
                }
                (d.load_indexbuffer)(device, NONE);

                // Upside down on a texture, and without the swap chain
                (d.set_render_target)(device, onto, NONE);
                draw(api, device, GS_TRIS, 0, 0);
                (d.set_swapchain)(device, NONE);
                draw(api, device, GS_TRIS, 0, 0);

                // Another program, without a vertex buffer
                set_scene(None, TURN);
                (s.load_vertexshader)(device, bare);
                (s.load_pixelshader)(device, other);
                (d.load_vertexbuffer)(device, NONE);
                for mode in [0, 1, 2, 3, 4, 77] {
                    draw(api, device, mode, 0, 3);
                }
                (d.set_render_target)(device, NONE, NONE);
            }
            (d.set_swapchain)(device, NONE);
            (d.swapchain_free)(swap);
            for it in indices {
                (d.indexbuffer_destroy)(it);
            }
            (d.vertexbuffer_destroy)(points);
            for it in [other, pixel, bare, vertex] {
                (s.shader_destroy)(it);
            }
            for it in [image, onto] {
                (s.texture_destroy)(it);
            }
        }
    });
}

/// Each thing that a draw needs is missing once.
#[test]
fn draws_that_cannot_work_log_the_same() {
    compare_failures(&|api, device| {
        let (s, d) = (api.shaders, api.drawing);
        // SAFETY: live handles, or null, which the draw reports.
        unsafe {
            let vertex = shader(&s, device, Stage::Vertex, BARE_VERTEX);
            let pixel = shader(&s, device, Stage::Pixel, PIXEL);
            let broken = shader(&s, device, Stage::Pixel, UNLINKABLE_PIXEL);
            let swap = (d.swapchain_new)(device, 64, 48);
            draw(api, device, GS_TRIS, 0, 3);
            (s.load_vertexshader)(device, vertex);
            draw(api, device, GS_TRIS, 0, 3);
            (s.load_pixelshader)(device, broken);
            draw(api, device, GS_TRIS, 0, 3);
            draw(api, device, GS_TRIS, 0, 0);
            (d.set_swapchain)(device, swap);
            draw(api, device, GS_TRIS, 0, 0);
            // GL does not link it.
            draw(api, device, GS_TRIS, 0, 3);
            (s.load_pixelshader)(device, pixel);
            draw(api, device, GS_TRIS, 0, 3);
            for it in [broken, pixel, vertex] {
                (s.shader_destroy)(it);
            }
            (d.set_swapchain)(device, NONE);
            (d.swapchain_free)(swap);
        }
    });
}

/// The callback changes the device: the draw uses the shader and the target of
/// afterwards, but the vertex buffer of before.
#[test]
fn a_draw_sees_what_its_callback_changed() {
    for checked in [false, true] {
        compare_run(checked, None, &|api, device| {
            let (s, d) = (api.shaders, api.drawing);
            // SAFETY: live handles.
            unsafe {
                let vertex = shader(&s, device, Stage::Vertex, VERTEX);
                let before = shader(&s, device, Stage::Pixel, PIXEL);
                let after = shader(&s, device, Stage::Pixel, OTHER_PIXEL);
                let onto = target(api, device, GS_RENDER_TARGET);
                let points = [3, 6].map(|num| vertices(api, device, num));
                let swap = (d.swapchain_new)(device, 64, 48);
                (s.load_vertexshader)(device, vertex);
                (s.load_pixelshader)(device, before);
                (d.load_vertexbuffer)(device, points[0]);
                (d.set_swapchain)(device, swap);
                let effect: Rc<dyn Fn()> = Rc::new(move || {
                    (s.load_pixelshader)(device, after);
                    (d.set_render_target)(device, onto, NONE);
                    (d.load_vertexbuffer)(device, points[1]);
                });
                set_scene(Some(effect), TURN);
                draw(api, device, GS_TRIS, 0, 3);
                draw(api, device, GS_TRIS, 0, 3);
                (d.set_render_target)(device, NONE, NONE);
                (d.set_swapchain)(device, NONE);
                (d.swapchain_free)(swap);
                for it in points {
                    (d.vertexbuffer_destroy)(it);
                }
                for it in [after, before, vertex] {
                    (s.shader_destroy)(it);
                }
                (s.texture_destroy)(onto);
            }
        });
    }
}

#[test]
fn render_targets_make_the_same_calls() {
    compare_failures(&|api, device| {
        let (s, d) = (api.shaders, api.drawing);
        // SAFETY: live handles. A null texture means the window.
        unsafe {
            let a = target(api, device, GS_RENDER_TARGET);
            let b = target(api, device, GS_RENDER_TARGET);
            let depths = [1, 2, 3, 4].map(|format| (d.zstencil_create)(device, 4, 4, format));
            let known = [a, b, depths[0], depths[1], depths[2], depths[3]];
            let set = |texture, depth| {
                note("set".into());
                (d.set_render_target)(device, texture, depth);
                describe(api, device, &known);
            };
            // Without a target there is nothing to do.
            set(NONE, NONE);
            // Twice the same
            set(a, NONE);
            set(a, NONE);
            for depth in depths {
                set(a, depth);
            }
            set(b, depths[3]);
            set(b, NONE);
            set(a, depths[3]);
            set(NONE, NONE);
            set(NONE, depths[0]);
            set(a, depths[0]);
            // The color space changes also for the same target.
            for space in [0, 1, 2] {
                (d.set_render_target_with_color_space)(device, a, depths[0], space);
                describe(api, device, &known);
            }
            // What was attached is known when the context comes back.
            (d.leave_context)(device);
            describe(api, device, &known);
            set(a, depths[0]);
            set(b, depths[1]);
            (d.leave_context)(device);
            set(a, depths[1]);
            (d.enable_framebuffer_srgb)(device, true);
            describe(api, device, &known);
            (d.enable_framebuffer_srgb)(device, false);
            describe(api, device, &known);
            set(NONE, NONE);
            for it in depths {
                (d.zstencil_destroy)(it);
            }
            (d.zstencil_destroy)(NONE);
            (s.texture_destroy)(a);
            (s.texture_destroy)(b);
        }
    });
}

/// A target that cannot be one leaves the target of before.
#[test]
fn wrong_render_targets_log_the_same() {
    compare_failures(&|api, device| {
        let (s, d) = (api.shaders, api.drawing);
        // SAFETY: live handles.
        unsafe {
            let onto = target(api, device, GS_RENDER_TARGET);
            let plain = target(api, device, 0);
            let cubes = [0, GS_RENDER_TARGET].map(|flags| cube(api, device, flags));
            let no_data = ptr::null();
            let volume =
                (d.voltexture_create)(device, 4, 4, 4, GS_RGBA, 1, no_data, GS_RENDER_TARGET);
            let known = [onto, plain, cubes[0], cubes[1], volume];
            (d.set_render_target)(device, onto, NONE);
            for wrong in [plain, cubes[1], volume] {
                (d.set_render_target)(device, wrong, NONE);
                describe(api, device, &known);
                (d.set_render_target_with_color_space)(device, wrong, NONE, 2);
                describe(api, device, &known);
            }
            for wrong in [onto, cubes[0], volume] {
                (d.set_cube_render_target)(device, wrong, 0, NONE);
                describe(api, device, &known);
            }
            // GS_ZS_NONE, which a real GL refuses
            let none = (d.zstencil_create)(device, 4, 4, 0);
            (d.zstencil_destroy)(none);
            (d.set_render_target)(device, NONE, NONE);
            for it in cubes {
                (s.cubetexture_destroy)(it);
            }
            (d.voltexture_destroy)(volume);
            (s.texture_destroy)(plain);
            (s.texture_destroy)(onto);
        }
    });
}

/// The sides of a cube with another target between them, as the C can do it.
#[test]
fn cube_render_targets_make_the_same_calls() {
    compare_failures(&|api, device| {
        let (s, d) = (api.shaders, api.drawing);
        // SAFETY: live handles.
        unsafe {
            let cube = cube(api, device, GS_RENDER_TARGET);
            let depth = (d.zstencil_create)(device, 4, 4, GS_Z24_S8);
            for side in 0..6 {
                (d.set_cube_render_target)(device, cube, side, depth);
                (d.set_cube_render_target)(device, cube, side, depth);
                (d.set_viewport)(device, 0, 0, 4, 4);
                (d.set_cube_render_target)(device, NONE, 0, NONE);
            }
            (d.zstencil_destroy)(depth);
            (s.cubetexture_destroy)(cube);
        }
    });
}

/// Without another target between them, the C attaches only the first side
/// (#8040).
#[test]
fn each_side_of_a_cube_is_attached() {
    let recording = run(&PORT, true, None, &|api, device| {
        let (s, d) = (api.shaders, api.drawing);
        // SAFETY: live handles.
        unsafe {
            let cube = cube(api, device, GS_RENDER_TARGET);
            note("sides".into());
            for side in [0, 1, 1, 5, 0] {
                (d.set_cube_render_target)(device, cube, side, NONE);
            }
            note("end".into());
            (d.set_cube_render_target)(device, NONE, 0, NONE);
            (s.cubetexture_destroy)(cube);
        }
    });
    let sides: Vec<_> = between(&recording.trace, "sides", "end")
        .iter()
        .filter_map(|line| line.strip_prefix("glFramebufferTexture2D(36009, 36064, "))
        .map(|rest| rest.split(',').next().unwrap())
        .collect();
    // From GL_TEXTURE_CUBE_MAP_POSITIVE_X on
    assert_eq!(sides, ["34069", "34070", "34074", "34069"]);
    assert!(recording.leaked.is_empty());
}

/// In the C it stays the target (#8040). A new texture can have its address.
#[test]
fn a_destroyed_render_target_is_not_one_any_more() {
    let recording = run(&PORT, true, None, &|api, device| {
        let (s, d) = (api.shaders, api.drawing);
        // SAFETY: live handles.
        unsafe {
            for round in 0..3 {
                let texture = target(api, device, GS_RENDER_TARGET);
                note(format!("set {round}"));
                (d.set_render_target)(device, texture, NONE);
                note(format!("end {round}"));
                assert_eq!((d.get_render_target)(device), texture);
                (s.texture_destroy)(texture);
                assert!((d.get_render_target)(device).is_null());
                // Reads the target.
                (d.set_viewport)(device, 0, 0, 4, 4);
            }
            // Another one that is destroyed changes nothing.
            let texture = target(api, device, GS_RENDER_TARGET);
            let other = target(api, device, GS_RENDER_TARGET);
            (d.set_render_target)(device, texture, NONE);
            (s.texture_destroy)(other);
            assert_eq!((d.get_render_target)(device), texture);
            note("again".into());
            (d.set_render_target)(device, texture, NONE);
            note("no calls".into());
            (s.texture_destroy)(texture);
        }
    });
    let trace = &recording.trace;
    for round in 0..3 {
        let calls = between(trace, &format!("set {round}"), &format!("end {round}"));
        for call in ["glBindFramebuffer(36009, ", "glFramebufferTexture2D("] {
            assert!(has(calls, call), "{round}: {calls:#?}");
        }
    }
    assert!(between(trace, "again", "no calls").is_empty());
    assert!(recording.leaked.is_empty());
}

fn a_destroyed_depth_buffer(context_left: bool) {
    let recording = run(&PORT, true, None, &|api, device| {
        let (s, d) = (api.shaders, api.drawing);
        // SAFETY: live handles.
        unsafe {
            let texture = target(api, device, GS_RENDER_TARGET);
            for round in 0..3 {
                let depth = (d.zstencil_create)(device, 4, 4, GS_Z24_S8);
                note(format!("set {round}"));
                (d.set_render_target)(device, texture, depth);
                note(format!("end {round}"));
                if context_left {
                    (d.leave_context)(device);
                }
                (d.zstencil_destroy)(depth);
                assert!((d.get_zstencil_target)(device).is_null());
            }
            (s.texture_destroy)(texture);
        }
    });
    for round in 0..3 {
        let (from, to) = (format!("set {round}"), format!("end {round}"));
        let calls = between(&recording.trace, &from, &to);
        assert!(
            has(calls, "glFramebufferRenderbuffer("),
            "{round}: {calls:#?}"
        );
    }
    assert!(recording.leaked.is_empty());
}

/// In the C a new one at the same address is not attached (#8040).
#[test]
fn a_destroyed_depth_buffer_is_not_used_any_more() {
    a_destroyed_depth_buffer(false);
}

/// The device does not have it any more, but the framebuffer of the texture
/// still knows it.
#[test]
fn a_depth_buffer_destroyed_in_a_later_context_is_not_used_any_more() {
    a_destroyed_depth_buffer(true);
}

/// A copy of a part of the target through a framebuffer of that size. The one
/// that is drawn to stays bound, so it must not be deleted.
#[test]
fn a_copy_does_not_delete_the_framebuffer_that_is_drawn_to() {
    let recording = run(&PORT, true, None, &|api, device| {
        let (s, d) = (api.shaders, api.drawing);
        // SAFETY: live handles.
        unsafe {
            let texture = target(api, device, GS_RENDER_TARGET);
            let copy = target(api, device, 0);
            (*device.cast::<Device>()).copy_method = CopyMethod::Framebuffer;
            (d.set_render_target)(device, texture, NONE);
            note("copy".into());
            for size in [2, 3, 0] {
                (d.copy_texture_region)(device, copy, 0, 0, texture, 0, 0, size, size);
            }
            (d.set_render_target)(device, texture, NONE);
            note("copied".into());
            (s.texture_destroy)(copy);
            (s.texture_destroy)(texture);
        }
    });
    let trace = &recording.trace;
    let bound = trace
        .iter()
        .find_map(|line| {
            line.strip_prefix("glBindFramebuffer(36009, ")?
                .strip_suffix(')')
        })
        .unwrap();
    let calls = between(trace, "copy", "copied");
    assert!(has(calls, "glCopyTexSubImage2D("));
    let deleted = format!("glDeleteFramebuffers(1, [{bound}])");
    assert!(!calls.contains(&deleted), "{calls:#?}");
    assert!(trace.contains(&deleted));
    assert!(recording.leaked.is_empty());
}

/// Every value of every enum, and numbers that are none.
#[test]
fn render_state_makes_the_same_calls() {
    compare_failures(&|api, device| {
        let d = api.drawing;
        // SAFETY: a live device.
        unsafe {
            for mode in [0, 1, 1, 2, 2, 0, 2, 1, 0] {
                (d.set_cull_mode)(device, mode);
                describe(api, device, &[]);
            }
            for on in [true, false] {
                (d.enable_blending)(device, on);
                (d.enable_depth_test)(device, on);
                (d.enable_stencil_test)(device, on);
                (d.enable_stencil_write)(device, on);
                (d.enable_color)(device, on, !on, on, !on);
            }
            for i in 0..12 {
                (d.blend_function)(device, i, 11 - i);
                (d.blend_function_separate)(device, i, 11 - i, (i + 3) % 12, (i + 5) % 12);
            }
            for i in 0..6 {
                (d.blend_op)(device, i);
            }
            for i in 0..9 {
                (d.depth_function)(device, i);
                (d.stencil_function)(device, i % 5, i);
            }
            for i in 0..7 {
                (d.stencil_op)(device, i % 5, i, (i + 1) % 7, (i + 2) % 7);
            }
        }
    });
}

#[test]
fn clears_and_viewports_make_the_same_calls() {
    compare_failures(&|api, device| {
        let (s, d) = (api.shaders, api.drawing);
        // SAFETY: live handles.
        unsafe {
            let color = [0.25_f32, 0.5, 0.75, 1.0];
            for flags in 0..8 {
                // Read only for GS_CLEAR_COLOR
                let color = if flags & 1 != 0 {
                    color.as_ptr()
                } else {
                    ptr::null()
                };
                (d.clear)(device, flags, color.cast(), 0.5, 7);
            }
            let onto = target(api, device, GS_RENDER_TARGET);
            let swap = (d.swapchain_new)(device, 64, 48);
            let view = || {
                (d.set_viewport)(device, 3, 5, 20, 10);
                (d.set_viewport)(device, -3, -5, 200, 100);
                describe(api, device, &[onto]);
            };
            view();
            (d.set_swapchain)(device, swap);
            view();
            (d.set_render_target)(device, onto, NONE);
            view();
            (d.set_render_target)(device, NONE, NONE);
            view();
            (d.set_swapchain)(device, NONE);
            (d.swapchain_free)(swap);
            (s.texture_destroy)(onto);

            let rect = gs_rect {
                x: 1,
                y: 2,
                cx: 3,
                cy: 4,
            };
            (d.set_scissor_rect)(device, (&raw const rect).cast());
            (d.set_scissor_rect)(device, ptr::null());
            (d.debug_marker_begin)(device, c"a marker".as_ptr(), color.as_ptr());
            (d.debug_marker_end)(device);
        }
    });
}

/// The matrix that the shader gets is the same to the bit, for each projection
/// and on both kinds of target.
#[test]
fn projections_reach_the_shader() {
    compare_run(false, None, &|api, device| {
        let (s, d) = (api.shaders, api.drawing);
        // SAFETY: live handles.
        unsafe {
            let vertex = shader(&s, device, Stage::Vertex, VERTEX);
            let pixel = shader(&s, device, Stage::Pixel, OTHER_PIXEL);
            let points = vertices(api, device, 3);
            let onto = target(api, device, GS_RENDER_TARGET);
            let swap = (d.swapchain_new)(device, 64, 48);
            (d.set_swapchain)(device, swap);
            (s.load_vertexshader)(device, vertex);
            (s.load_pixelshader)(device, pixel);
            (d.load_vertexbuffer)(device, points);
            set_scene(None, TURN);
            let both = || {
                for texture in [NONE, onto] {
                    (d.set_render_target)(device, texture, NONE);
                    draw(api, device, GS_TRIS, 0, 0);
                }
            };
            both();
            // Nothing to go back to
            (d.projection_pop)(device);
            both();
            (d.ortho)(device, 0.0, 1919.7, 3.3, 1080.1, -100.0, 100.0);
            both();
            (d.projection_push)(device);
            (d.frustum)(device, -1.3, 1.1, 0.7, -0.9, 0.1, 77.7);
            both();
            (d.projection_push)(device);
            (d.ortho)(device, -5.5, 3.25, 17.0, -9.1, 0.3, 0.9);
            both();
            for _ in 0..3 {
                (d.projection_pop)(device);
                both();
            }
            // Left on the stack
            (d.projection_push)(device);
            (d.set_render_target)(device, NONE, NONE);
            (d.set_swapchain)(device, NONE);
            (d.swapchain_free)(swap);
            (d.vertexbuffer_destroy)(points);
            (s.shader_destroy)(pixel);
            (s.shader_destroy)(vertex);
            (s.texture_destroy)(onto);
        }
    });
}

/// A new scene starts without the textures of the last one.
#[test]
fn a_scene_begins_with_empty_units() {
    compare_failures(&|api, device| {
        let (s, d) = (api.shaders, api.drawing);
        // SAFETY: live handles.
        unsafe {
            let pixel = shader(&s, device, Stage::Pixel, PIXEL);
            let image = target(api, device, 0);
            (s.load_pixelshader)(device, pixel);
            (s.load_texture)(device, image, 0);
            (d.begin_scene)(device);
            (d.begin_scene)(device);
            (s.shader_destroy)(pixel);
            (s.texture_destroy)(image);
        }
    });
}

/// One frame after the first: targets, state, a callback and draws.
#[test]
fn a_frame_does_not_allocate() {
    let _anisotropy = set_anisotropy(true);
    record(false, None, || {
        let api = &PORT;
        let (s, d) = (api.shaders, api.drawing);
        // SAFETY: live handles.
        unsafe {
            let device = (s.device_new)();
            let vertex = shader(&s, device, Stage::Vertex, VERTEX);
            let pixel = shader(&s, device, Stage::Pixel, PIXEL);
            let points = vertices(api, device, 3);
            let targets = [0; 2].map(|_| target(api, device, GS_RENDER_TARGET));
            let depth = (d.zstencil_create)(device, 4, 4, GS_Z24_S8);
            let tint = param(&s, pixel, c"tint");
            let count = Cell::new(0.0_f32);
            let effect: Rc<dyn Fn()> = Rc::new(move || {
                count.set(count.get() + 1.0);
                (s.shader_set_vec4)(tint, [count.get(); 4].as_ptr().cast());
            });
            set_scene(Some(effect), TURN);
            let frame = || {
                (d.begin_scene)(device);
                (s.load_vertexshader)(device, vertex);
                (s.load_pixelshader)(device, pixel);
                (d.load_vertexbuffer)(device, points);
                for texture in targets {
                    (d.projection_push)(device);
                    (d.ortho)(device, 0.0, 4.0, 0.0, 4.0, -1.0, 1.0);
                    (d.set_render_target)(device, texture, depth);
                    (d.set_viewport)(device, 0, 0, 4, 4);
                    (d.clear)(device, 6, ptr::null(), 1.0, 0);
                    (d.blend_function)(device, 1, 5);
                    (d.device_draw)(device, GS_TRIS, 0, 0);
                    (d.projection_pop)(device);
                }
                (d.leave_context)(device);
            };
            assert_ne!(allocations(frame), 0);
            assert_eq!(allocations(frame), 0);
            set_scene(None, Matrix::default());
            (d.zstencil_destroy)(depth);
            for it in targets {
                (s.texture_destroy)(it);
            }
            (d.vertexbuffer_destroy)(points);
            (s.shader_destroy)(pixel);
            (s.shader_destroy)(vertex);
            (s.device_free)(device);
        }
    });
}
