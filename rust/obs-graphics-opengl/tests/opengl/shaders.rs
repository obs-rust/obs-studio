//! Shaders, programs and texture units against the C: the same GL calls in the
//! same order, the same log and the same results, also when any one of the
//! calls fails.

use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr;
use std::ffi::CString;
use std::fmt::Write as _;

use obs_c_oracle::gl_shaders::{CHECKED, GlShaders, RELEASE};

use super::alloc_count::allocations;
use super::effects;
use super::gl_port::params::{Param, gs_shader_param_info};
use super::gl_port::samplers::gs_sampler_info;
use super::gl_port_shaders::PORT;
use super::glsl::port::Stage;
use super::recorder::{
    Failure, Recording, TOO_MANY_ERRORS, assert_same, note, record, set_anisotropy,
};
use super::textures::GS_RGBA;

type Handle = *mut c_void;
type Steps<'a> = &'a dyn Fn(&GlShaders, Handle);

const GS_A8: c_int = 1;
const UNITS: usize = 8;

fn run(api: &GlShaders, checked: bool, failure: Option<Failure>, steps: Steps<'_>) -> Recording {
    let _anisotropy = set_anisotropy(true);
    record(checked, failure, || {
        // SAFETY: a new device, freed after its last use.
        unsafe {
            let device = (api.device_new)();
            steps(api, device);
            (api.device_free)(device);
        }
    })
}

/// Returns the number of calls.
fn compare_run(checked: bool, failure: Option<Failure>, steps: Steps<'_>) -> usize {
    let api = if checked { CHECKED } else { RELEASE };
    let c = run(&api, checked, failure, steps);
    let port = run(&PORT, checked, failure, steps);
    assert_same(&format!("checked {checked}, {failure:?}"), port, &c);
    c.calls
}

/// Compares the steps without a failure, in both builds, and returns what the
/// port did in the release build.
fn compare(steps: Steps<'_>) -> Vec<String> {
    for checked in [false, true] {
        compare_run(checked, None, steps);
    }
    run(&PORT, false, None, steps).trace
}

/// Compares the steps without a failure, and with each call failing. Returns
/// the number of runs.
fn compare_failures(steps: Steps<'_>) -> usize {
    let mut runs = 0;
    for checked in [false, true] {
        let calls = compare_run(checked, None, steps);
        for call in 0..calls {
            for errors in [1, TOO_MANY_ERRORS] {
                compare_run(checked, Some(Failure { call, errors }), steps);
            }
        }
        runs += 1 + 2 * calls;
    }
    runs
}

fn count(trace: &[String], text: &str) -> usize {
    trace.iter().filter(|line| line.contains(text)).count()
}

/// The place of a note.
fn at(trace: &[String], text: &str) -> usize {
    trace.iter().position(|line| line == text).unwrap()
}

const VERTEX: &CStr = c"uniform float4x4 ViewProj;
uniform float4x4 World;
struct In { float4 pos : POSITION; float3 normal : NORMAL; float3 tangent : TANGENT;
    float4 color : COLOR; float2 uv : TEXCOORD0; float2 second : TEXCOORD1; };
struct Out { float4 pos : POSITION; float2 uv : TEXCOORD0; };
Out main(In v) { Out o; o.pos = mul(v.pos, ViewProj); o.uv = v.uv; return o; }
";

const PIXEL: &CStr = c"uniform texture2d image;
uniform float4 tint = {1.0, 0.5, 0.25, 1.0};
uniform texture2d raw;
uniform bool flag;
uniform float one;
uniform int number = 7;
uniform float2 two;
uniform float3 three;
uniform int2 int_two;
uniform int3 int_three;
uniform int4 int_four;
uniform float4x4 turn;
uniform float unused_value;
sampler_state smp { Filter = Linear; AddressU = Clamp; AddressV = Clamp; };
struct In { float4 pos : POSITION; float2 uv : TEXCOORD0; };
float4 main(In v) : TARGET { return image.Sample(smp, v.uv) + raw.Load(int3(0, 0, 0)); }
";

/// A pixel shader with this many textures and samplers. The last texture is
/// read through the last sampler, and so on back.
fn wide(textures: usize, samplers: usize) -> CString {
    let mut text = String::new();
    for i in 0..textures {
        let _ = writeln!(text, "uniform texture2d image{i};");
    }
    for i in 0..samplers {
        let _ = writeln!(text, "sampler_state smp{i} {{ Filter = Point; }};");
    }
    text += "struct In { float4 pos : POSITION; float2 uv : TEXCOORD0; };
        float4 main(In v) : TARGET { float4 sum = float4(0.0, 0.0, 0.0, 0.0);\n";
    for i in 0..textures {
        let sampler = samplers.saturating_sub(textures - i);
        let _ = writeln!(text, "sum += image{i}.Sample(smp{sampler}, v.uv);");
    }
    CString::new(text + "return sum; }").unwrap()
}

/// Makes a shader, and notes the message for the caller.
///
/// # Safety
/// A live device.
unsafe fn shader(api: &GlShaders, device: Handle, stage: Stage, text: &CStr) -> Handle {
    let create = match stage {
        Stage::Vertex => api.vertexshader_create,
        Stage::Pixel => api.pixelshader_create,
    };
    let mut message: *mut c_char = ptr::null_mut();
    // SAFETY: live handles, C strings and an out parameter.
    unsafe {
        let file = c"test.effect".as_ptr();
        let shader = create(device, text.as_ptr(), file, &raw mut message);
        note(format!("created {}", !shader.is_null()));
        if !message.is_null() {
            note(format!("message {:?}", CStr::from_ptr(message)));
            obs_util::ffi::darray::bfree(message.cast());
        }
        shader
    }
}

/// # Safety
/// A live shader that has this parameter.
unsafe fn param(api: &GlShaders, shader: Handle, name: &CStr) -> Handle {
    // SAFETY: as the caller promises.
    let param = unsafe { (api.shader_get_param_by_name)(shader, name.as_ptr()) };
    assert!(!param.is_null(), "{name:?}");
    param
}

/// Null when GL fails, as for [`sampler`].
///
/// # Safety
/// A live device.
unsafe fn texture(api: &GlShaders, device: Handle, format: c_int) -> Handle {
    // SAFETY: as the caller promises.
    unsafe { (api.texture_create)(device, 4, 4, format, 1, ptr::null(), 0) }
}

/// # Safety
/// A live device.
unsafe fn sampler(api: &GlShaders, device: Handle, filter: c_int) -> Handle {
    let info = gs_sampler_info {
        filter,
        address_u: 0,
        address_v: 0,
        address_w: 0,
        max_anisotropy: 1,
        border_color: 0,
    };
    // SAFETY: as the caller promises.
    unsafe { (api.samplerstate_create)(device, (&raw const info).cast()) }
}

/// Draws if both shaders are there, and writes that down.
///
/// # Safety
/// A live device.
unsafe fn draw(api: &GlShaders, device: Handle) {
    // SAFETY: as the caller promises.
    unsafe {
        let ready =
            !(api.get_vertex_shader)(device).is_null() && !(api.get_pixel_shader)(device).is_null();
        note(format!("draw {}", ready && (api.draw)(device)));
    }
}

/// Every setter, with values that depend on `seed`.
///
/// # Safety
/// A live shader made of [`PIXEL`].
unsafe fn set_all(api: &GlShaders, shader: Handle, seed: f32) {
    let floats: [f32; 16] = core::array::from_fn(|i| seed + i as f32);
    let ints: [c_int; 4] = core::array::from_fn(|i| seed as c_int + i as c_int);
    let values = floats.as_ptr().cast::<c_void>();
    // SAFETY: live parameters, and values with enough room.
    unsafe {
        let get = |name| param(api, shader, name);
        (api.shader_set_bool)(get(c"flag"), seed > 1.5);
        (api.shader_set_float)(get(c"one"), seed);
        (api.shader_set_int)(get(c"number"), ints[0]);
        (api.shader_set_vec2)(get(c"two"), values);
        (api.shader_set_vec3)(get(c"three"), values);
        (api.shader_set_vec4)(get(c"tint"), values);
        (api.shader_set_val)(get(c"int_two"), ints.as_ptr().cast(), 8);
        (api.shader_set_val)(get(c"int_three"), ints.as_ptr().cast(), 12);
        (api.shader_set_val)(get(c"int_four"), ints.as_ptr().cast(), 16);
        if seed > 1.5 {
            (api.shader_set_matrix3)(get(c"turn"), values);
        } else {
            (api.shader_set_matrix4)(get(c"turn"), values);
        }
    }
}

/// Notes all that a caller can ask about the parameters.
///
/// # Safety
/// A live shader.
unsafe fn describe(api: &GlShaders, shader: Handle) {
    // SAFETY: a live shader and its parameters.
    unsafe {
        let view_proj = (api.shader_get_viewproj_matrix)(shader);
        let world = (api.shader_get_world_matrix)(shader);
        for index in 0..(api.shader_get_num_params)(shader) {
            let param = (api.shader_get_param_by_idx)(shader, index as u32);
            let mut info = gs_shader_param_info {
                ty: -1,
                name: ptr::null(),
            };
            (api.shader_get_param_info)(param, (&raw mut info).cast());
            note(format!(
                "parameter {:?} {}, by name {}, ViewProj {}, World {}",
                CStr::from_ptr(info.name),
                info.ty,
                (api.shader_get_param_by_name)(shader, info.name) == param,
                view_proj == param,
                world == param,
            ));
        }
        let none = (api.shader_get_param_by_name)(shader, c"nothing".as_ptr());
        note(format!("none {}", none.is_null()));
    }
}

/// Each pass of each effect, made and drawn. Without the GLSL: the tests of
/// `shader_parser` compare that, also where it differs on purpose.
#[test]
fn every_effect_pass_is_drawn_the_same() {
    let shaders = effects::shaders();
    assert!(shaders.len() > 100, "{}", shaders.len());
    for pass in shaders.chunks(2) {
        let [vertex, pixel] = pass else {
            panic!("{}: a pass without a pixel shader", pass[0].name);
        };
        let steps: Steps<'_> = &|api, device| {
            // SAFETY: live handles.
            unsafe {
                let made = [vertex, pixel].map(|effect| {
                    let made = shader(api, device, effect.stage, &effect.text);
                    assert!(!made.is_null(), "{}", effect.name);
                    describe(api, made);
                    made
                });
                (api.load_vertexshader)(device, made[0]);
                (api.load_pixelshader)(device, made[1]);
                draw(api, device);
                for shader in made {
                    (api.shader_destroy)(shader);
                }
            }
        };
        for (c, checked) in [(RELEASE, false), (CHECKED, true)] {
            let [port, c] = [PORT, c].map(|api| {
                let mut recording = run(&api, checked, None, steps);
                for line in &mut recording.trace {
                    if line.starts_with("glShaderSource(") {
                        line.truncate("glShaderSource(1".len());
                    }
                }
                recording
            });
            assert_eq!(count(&c.trace, "draw true"), 1);
            assert_same(&pixel.name, port, &c);
        }
    }
}

/// The life of some shaders, with everything a caller can do.
///
/// # Safety
/// A live device.
unsafe fn life(api: &GlShaders, device: Handle) {
    // SAFETY: live handles, or null where the C allows it.
    unsafe {
        let raw = sampler(api, device, 0);
        (api.set_raw_sampler)(device, raw);
        let vertex = shader(api, device, Stage::Vertex, VERTEX);
        let pixel = shader(api, device, Stage::Pixel, PIXEL);
        let image = texture(api, device, GS_RGBA);
        let gray = texture(api, device, GS_A8);
        let cube = (api.cubetexture_create)(device, 4, GS_RGBA, 1, ptr::null(), 0);
        let other_sampler = sampler(api, device, 1);

        // Without a pixel shader
        (api.load_texture)(device, image, 0);
        (api.load_samplerstate)(device, other_sampler, 0);

        // The wrong kind
        if !vertex.is_null() && !pixel.is_null() {
            (api.load_vertexshader)(device, pixel);
            (api.load_pixelshader)(device, vertex);
        }
        (api.load_vertexshader)(device, vertex);
        (api.load_pixelshader)(device, pixel);
        note(format!(
            "loaded {} {}",
            (api.get_vertex_shader)(device) == vertex,
            (api.get_pixel_shader)(device) == pixel
        ));

        if !pixel.is_null() {
            describe(api, pixel);
            set_all(api, pixel, 1.0);
            (api.shader_set_texture)(param(api, pixel, c"image"), image);
        }
        draw(api, device);
        draw(api, device);
        if !pixel.is_null() {
            set_all(api, pixel, 2.0);
            (api.shader_set_default)(param(api, pixel, c"tint"));
            (api.shader_set_default)(param(api, pixel, c"number"));
            // sRGB decoding, and a sampler for one draw
            let srgb: [Handle; 2] = [image, ptr::without_provenance_mut(1)];
            let param = param(api, pixel, c"image");
            (api.shader_set_val)(param, srgb.as_ptr().cast(), size_of_val(&srgb));
            (api.shader_set_next_sampler)(param, other_sampler);
        }
        draw(api, device);
        draw(api, device);

        // Loaded directly, over a texture of another kind
        for unit in [0, 1, 2, 7] {
            (api.load_texture_srgb)(device, gray, unit);
            (api.load_texture)(device, gray, unit);
            (api.load_texture)(device, cube, unit);
            (api.load_texture)(device, image, unit);
        }
        for unit in [-1, 0, 1, 7, 8] {
            (api.load_samplerstate)(device, other_sampler, unit);
            (api.load_samplerstate)(device, ptr::null_mut(), unit);
        }
        for unit in [-1, 8, c_int::MIN, c_int::MAX] {
            (api.load_texture)(device, image, unit);
        }
        (api.load_texture_srgb)(device, image, 0);
        draw(api, device);
        (api.load_texture)(device, ptr::null_mut(), 0);

        // Another program, and back
        let second = shader(api, device, Stage::Pixel, &wide(2, 1));
        (api.load_pixelshader)(device, second);
        draw(api, device);
        (api.load_pixelshader)(device, pixel);
        draw(api, device);
        (api.load_pixelshader)(device, ptr::null_mut());
        (api.load_samplerstate)(device, other_sampler, 3);

        (api.shader_destroy)(vertex);
        (api.shader_destroy)(second);
        (api.shader_destroy)(pixel);
        (api.samplerstate_destroy)(other_sampler);
        (api.texture_destroy)(image);
        (api.texture_destroy)(gray);
        (api.cubetexture_destroy)(cube);
        (api.set_raw_sampler)(device, ptr::null_mut());
        (api.samplerstate_destroy)(raw);
    }
}

#[test]
fn loading_and_drawing_make_the_same_calls() {
    // SAFETY: a live device.
    let steps: Steps<'_> = &|api, device| unsafe { life(api, device) };
    let trace = compare(steps);
    assert_eq!(count(&trace, "glCreateProgram"), 2);
    // The six inputs of the vertex shader, on each of the seven draws.
    assert_eq!(count(&trace, "log 400: attribute 4 "), 14);
    let runs = compare_failures(steps);
    assert!(runs > 500, "{runs}");
}

#[test]
fn errors_of_the_compiler_are_the_same() {
    // The fake compiler looks for these words.
    for bad in [Stage::Vertex, Stage::Pixel] {
        for word in ["compile_error", "link_error", "warning", "no_attribute"] {
            let text = |stage| {
                let text = if stage == Stage::Vertex {
                    VERTEX
                } else {
                    PIXEL
                };
                let name = if stage == bad { word } else { "fine" };
                let text = text.to_str().unwrap();
                CString::new(format!("uniform float {name};\n{text}")).unwrap()
            };
            compare_failures(&|api, device| {
                // SAFETY: live handles or null.
                unsafe {
                    let vertex = shader(api, device, Stage::Vertex, &text(Stage::Vertex));
                    let pixel = shader(api, device, Stage::Pixel, &text(Stage::Pixel));
                    (api.load_vertexshader)(device, vertex);
                    (api.load_pixelshader)(device, pixel);
                    draw(api, device);
                    // It is tried again.
                    draw(api, device);
                    (api.shader_destroy)(pixel);
                    (api.shader_destroy)(vertex);
                }
            });
        }
    }
}

#[test]
fn errors_of_the_parser_are_the_same() {
    for text in [
        c"",
        c"uniform float a",
        c"float4 f() { return 1; }",
        c"float4 main( {",
    ] {
        for stage in [Stage::Vertex, Stage::Pixel] {
            let trace = compare(&|api, device| {
                // SAFETY: a live device.
                unsafe { shader(api, device, stage, text) };
            });
            assert_eq!(count(&trace, "shader_create (GL) failed"), 1, "{text:?}");
        }
    }
}

/// A caller can store any number of bytes. Nothing is cut or written past the
/// end: the draw reports the size and uploads nothing.
#[test]
fn a_value_of_the_wrong_size_is_reported_and_not_uploaded() {
    let trace = compare(&|api, device| {
        let floats = [1.0f32; 64];
        let values = floats.as_ptr().cast::<c_void>();
        // SAFETY: live handles, and values with enough room.
        unsafe {
            let vertex = shader(api, device, Stage::Vertex, VERTEX);
            let pixel = shader(api, device, Stage::Pixel, PIXEL);
            (api.load_vertexshader)(device, vertex);
            (api.load_pixelshader)(device, pixel);
            for name in [c"ViewProj", c"World"] {
                (api.shader_set_matrix4)(param(api, vertex, name), values);
            }
            set_all(api, pixel, 1.0);
            draw(api, device);
            note("wrong".into());
            let get = |name| param(api, pixel, name);
            // Checked when it is set, and the old value stays
            (api.shader_set_val)(get(c"one"), values, 256);
            (api.shader_set_val)(get(c"turn"), values, 60);
            (api.shader_set_val)(get(c"image"), values, 8);
            (api.shader_set_default)(get(c"image"));
            // Stored: more and fewer bytes than the shader takes
            (api.shader_set_matrix4)(get(c"one"), values);
            (api.shader_set_float)(get(c"turn"), 1.0);
            (api.shader_set_vec4)(get(c"two"), values);
            draw(api, device);
            draw(api, device);
            note("right".into());
            (api.shader_set_float)(get(c"one"), 5.0);
            (api.shader_set_vec2)(get(c"two"), values);
            draw(api, device);
            (api.shader_destroy)(pixel);
            (api.shader_destroy)(vertex);
        }
    });
    let (wrong, right) =
        trace[at(&trace, "wrong")..].split_at(at(&trace, "right") - at(&trace, "wrong"));
    assert_eq!(count(wrong, "does not match the size of the input"), 4);
    assert_eq!(count(wrong, "'one' set to invalid size 64, expected 4"), 2);
    assert_eq!(count(wrong, "'turn' set to invalid size 4, expected 64"), 2);
    assert_eq!(count(wrong, "'two' set to invalid size 16, expected 8"), 2);
    assert_eq!(count(wrong, "glUniform"), 0, "{wrong:#?}");
    assert_eq!(count(right, "glUniform"), 2, "{right:#?}");
}

/// The first 8 are used, and the shader is made.
#[test]
fn more_textures_and_samplers_than_units() {
    for (textures, samplers) in [(8, 8), (9, 1), (1, 9), (9, 9), (20, 20), (1, 20)] {
        let trace = compare(&|api, device| {
            // SAFETY: live handles.
            unsafe {
                let vertex = shader(api, device, Stage::Vertex, VERTEX);
                let pixel = shader(api, device, Stage::Pixel, &wide(textures, samplers));
                assert!(!pixel.is_null());
                let image = texture(api, device, GS_RGBA);
                (api.load_vertexshader)(device, vertex);
                (api.load_pixelshader)(device, pixel);
                for index in 0..textures {
                    let param = (api.shader_get_param_by_idx)(pixel, index as u32);
                    (api.shader_set_texture)(param, image);
                }
                draw(api, device);
                draw(api, device);
                (api.texture_destroy)(image);
                (api.shader_destroy)(pixel);
                (api.shader_destroy)(vertex);
            }
        });
        let too_many = usize::from(textures.max(samplers) > UNITS);
        assert_eq!(count(&trace, "only the first 8 of each are used"), too_many);
        // GL_TEXTURE0 is 33984.
        assert_eq!(
            count(&trace, "glActiveTexture(33991)"),
            usize::from(textures >= UNITS)
        );
        assert_eq!(count(&trace, "glActiveTexture(33992)"), 0);
    }
}

/// A destroyed shader is unloaded, and a new one, which can get its address,
/// is loaded like any other.
#[test]
fn a_shader_destroyed_while_it_is_loaded() {
    for vertex_first in [false, true] {
        for drawn in [false, true] {
            let steps: Steps<'_> = &|api, device| {
                // SAFETY: live handles or null.
                unsafe {
                    let loaded = || {
                        note(format!(
                            "loaded {} {}",
                            !(api.get_vertex_shader)(device).is_null(),
                            !(api.get_pixel_shader)(device).is_null()
                        ));
                    };
                    let image = texture(api, device, GS_RGBA);
                    for _ in 0..2 {
                        let vertex = shader(api, device, Stage::Vertex, VERTEX);
                        let pixel = shader(api, device, Stage::Pixel, &wide(1, 1));
                        (api.load_vertexshader)(device, vertex);
                        (api.load_pixelshader)(device, pixel);
                        loaded();
                        (api.load_texture)(device, image, 0);
                        if drawn {
                            draw(api, device);
                        }
                        (api.shader_destroy)(if vertex_first { vertex } else { pixel });
                        loaded();
                        (api.shader_destroy)(if vertex_first { pixel } else { vertex });
                        loaded();
                    }
                    (api.texture_destroy)(image);
                }
            };
            let trace = compare(steps);
            assert_eq!(count(&trace, "loaded true true"), 2);
            assert_eq!(count(&trace, "loaded false false"), 2);
            compare_failures(steps);
        }
    }
}

/// Also a texture that was set on a shader which is not loaded, or never drew
/// (#7977).
#[test]
fn a_texture_destroyed_while_a_shader_has_it() {
    for drawn in [false, true] {
        for loaded in [false, true] {
            let steps: Steps<'_> = &|api, device| {
                // SAFETY: live handles or null.
                unsafe {
                    let vertex = shader(api, device, Stage::Vertex, VERTEX);
                    let pixel = shader(api, device, Stage::Pixel, &wide(1, 1));
                    let other = shader(api, device, Stage::Pixel, &wide(1, 1));
                    let image = texture(api, device, GS_RGBA);
                    (api.load_vertexshader)(device, vertex);
                    (api.load_pixelshader)(device, pixel);
                    if !pixel.is_null() {
                        (api.shader_set_texture)(param(api, pixel, c"image0"), image);
                    }
                    if drawn {
                        draw(api, device);
                    }
                    if !loaded {
                        (api.load_pixelshader)(device, other);
                    }
                    (api.texture_destroy)(image);
                    note("destroyed".into());
                    (api.load_pixelshader)(device, pixel);
                    draw(api, device);
                    note("drawn".into());
                    // It can get the same address, and must be bound.
                    let image = texture(api, device, GS_RGBA);
                    note("new".into());
                    (api.load_texture)(device, image, 0);
                    note("bound".into());
                    (api.texture_destroy)(image);
                    for it in [other, vertex, pixel] {
                        (api.shader_destroy)(it);
                    }
                }
            };
            let trace = compare(steps);
            let bound = |from, to| {
                trace[at(&trace, from)..at(&trace, to)]
                    .iter()
                    .filter(|line| line.starts_with("glBindTexture(") && !line.ends_with(", 0)"))
                    .count()
            };
            assert_eq!(bound("destroyed", "drawn"), 0, "{trace:#?}");
            assert_eq!(bound("new", "bound"), 1, "{trace:#?}");
            compare_failures(steps);
        }
    }
}

/// A sampler that is set for the next draw and destroyed before it (#8037), also
/// while the shader is not loaded. Without the C, which reads freed memory. The
/// draw uses the sampler of the shader.
#[test]
fn a_sampler_destroyed_before_the_draw_it_is_for() {
    for loaded in [false, true] {
        let trace = run(&PORT, true, None, &|api, device| {
            // SAFETY: live handles.
            unsafe {
                let vertex = shader(api, device, Stage::Vertex, VERTEX);
                let pixel = shader(api, device, Stage::Pixel, &wide(1, 1));
                let other = shader(api, device, Stage::Pixel, &wide(1, 1));
                let image = texture(api, device, GS_RGBA);
                (api.load_vertexshader)(device, vertex);
                (api.load_pixelshader)(device, pixel);
                let param = param(api, pixel, c"image0");
                (api.shader_set_texture)(param, image);
                note("own sampler".into());
                draw(api, device);

                let mut next = [0, 1].map(|filter| sampler(api, device, filter));
                (api.shader_set_next_sampler)(param, next[0]);
                if !loaded {
                    (api.load_pixelshader)(device, other);
                }
                // Another one that is destroyed changes nothing.
                (api.samplerstate_destroy)(next[1]);
                let set = &(*param.cast::<Param>()).next_sampler;
                assert_eq!(set.get().cast(), next[0]);
                (api.samplerstate_destroy)(next[0]);
                assert!(set.get().is_null(), "loaded {loaded}");

                // They can get the same addresses.
                next = [0, 1].map(|filter| sampler(api, device, filter));
                (api.load_pixelshader)(device, pixel);
                (api.shader_set_texture)(param, image);
                note("after".into());
                draw(api, device);
                note("end".into());
                for it in next {
                    (api.samplerstate_destroy)(it);
                }
                (api.texture_destroy)(image);
                for it in [other, pixel, vertex] {
                    (api.shader_destroy)(it);
                }
            }
        });
        assert!(trace.leaked.is_empty(), "{trace:#?}");
        let trace = trace.trace;
        let binds = |from, to| -> Vec<_> {
            trace[at(&trace, from)..at(&trace, to)]
                .iter()
                .filter(|line| line.starts_with("glBindSampler("))
                .collect()
        };
        // The unit keeps the sampler of the shader, so the later draw binds
        // nothing, or that one again after the other shader.
        let own = binds("own sampler", "draw true");
        assert_eq!(own.len(), 1, "{trace:#?}");
        assert!(
            binds("after", "end").iter().all(|line| own.contains(line)),
            "{trace:#?}"
        );
    }
}

/// Setting values and drawing, once the program exists.
#[test]
fn drawing_does_not_allocate() {
    let _anisotropy = set_anisotropy(true);
    record(false, None, || {
        let api = &PORT;
        // SAFETY: live handles.
        unsafe {
            let device = (api.device_new)();
            let vertex = shader(api, device, Stage::Vertex, VERTEX);
            let pixels = [1.0, 2.0].map(|seed| {
                let pixel = shader(api, device, Stage::Pixel, PIXEL);
                (pixel, texture(api, device, GS_RGBA), seed)
            });
            (api.load_vertexshader)(device, vertex);
            let draw_all = || {
                for (pixel, image, seed) in pixels {
                    (api.load_pixelshader)(device, pixel);
                    (api.shader_set_texture)(param(api, pixel, c"image"), image);
                    for seed in [seed, seed + 1.0] {
                        set_all(api, pixel, seed);
                        assert!((api.draw)(device));
                    }
                }
            };
            for name in [c"ViewProj", c"World"] {
                (api.shader_set_matrix4)(param(api, vertex, name), [0.0f32; 16].as_ptr().cast());
            }
            assert_ne!(allocations(draw_all), 0);
            assert_eq!(allocations(draw_all), 0);
            for (pixel, image, _) in pixels {
                (api.shader_destroy)(pixel);
                (api.texture_destroy)(image);
            }
            (api.shader_destroy)(vertex);
            (api.device_free)(device);
        }
    });
}
