//! Runs the port's GLSL, shaders, buffers, textures, timers and draws on Mesa's software
//! renderer: a check that does not depend on the C, since the port can match the C and
//! still be wrong.
//!
//! It needs libEGL and Mesa, but no display and no GPU. Without them the test
//! says so and passes, unless `OBS_TEST_REQUIRE_GL` is set.

use core::ffi::{c_char, c_int, c_uint, c_void};
use core::ptr;
use std::collections::BTreeSet;
use std::ffi::{CStr, CString};

use obs_c_oracle::gl_buffers::{CHECKED, GlBuffers, GlLoader, RELEASE, gladLoadGLLoader};
use obs_c_oracle::gl_drawing;
use obs_c_oracle::gl_shaders::{self, GlShaders};
use obs_c_oracle::gl_textures::{self, GlTextures};

use super::buffers::{Vertices, free_data};
use super::drawing;
use super::effects;
use super::gl_port::PORT;
use super::glsl::port::Stage;
use super::glsl::rust_translate;
use super::textures;
use super::{gl_port_shaders, gl_port_textures};

const REQUIRE: &str = "OBS_TEST_REQUIRE_GL";

type Create = unsafe extern "C" fn(c_uint) -> c_uint;
type CreateProgram = unsafe extern "C" fn() -> c_uint;
type Source = unsafe extern "C" fn(c_uint, c_int, *const *const c_char, *const c_int);
type Use = unsafe extern "C" fn(c_uint);
type Attach = unsafe extern "C" fn(c_uint, c_uint);
type GetIv = unsafe extern "C" fn(c_uint, c_uint, *mut c_int);
type GetLog = unsafe extern "C" fn(c_uint, c_int, *mut c_int, *mut c_char);
type GetAttribLocation = unsafe extern "C" fn(c_uint, *const c_char) -> c_int;

const COMPILE_STATUS: c_uint = 0x8B81;
const LINK_STATUS: c_uint = 0x8B82;

/// An OpenGL 3.3 core context, current on this thread.
struct Gl {
    get_proc: GlLoader,
    renderer: String,
    create_shader: Create,
    shader_source: Source,
    compile_shader: Use,
    get_shader_iv: GetIv,
    get_shader_log: GetLog,
    create_program: CreateProgram,
    attach_shader: Attach,
    link_program: Use,
    get_program_iv: GetIv,
    get_program_log: GetLog,
    get_attrib_location: GetAttribLocation,
    delete_program: Use,
}

impl Gl {
    /// `Err` says what this machine does not have.
    fn new() -> Result<Self, String> {
        const PLATFORM_SURFACELESS: c_uint = 0x31DD;
        const OPENGL_API: c_uint = 0x30A2;
        // Major and minor version, then the core profile.
        const CONTEXT: [c_int; 7] = [0x3098, 3, 0x30FB, 3, 0x30FD, 1, 0x3038];
        const GL_RENDERER: c_uint = 0x1F01;

        // SAFETY: loads the system's libEGL. The types are the ones of the EGL
        // and GL headers, with every handle as a pointer.
        unsafe {
            let egl = libloading::Library::new("libEGL.so.1").map_err(|e| e.to_string())?;
            // Never closed: Mesa's threads run its code until the process ends
            // (#7990).
            let egl = Box::leak(Box::new(egl));
            let get_proc: GlLoader = *egl.get(b"eglGetProcAddress\0").map_err(|e| e.to_string())?;
            macro_rules! function {
                ($name:literal, $ty:ty) => {{
                    let address = get_proc($name.as_ptr());
                    if address.is_null() {
                        return Err(format!("no {:?}", $name));
                    }
                    core::mem::transmute::<*mut c_void, $ty>(address)
                }};
            }
            let get_display = function!(
                c"eglGetPlatformDisplay",
                unsafe extern "C" fn(c_uint, *mut c_void, *const isize) -> *mut c_void
            );
            let initialize = function!(
                c"eglInitialize",
                unsafe extern "C" fn(*mut c_void, *mut c_int, *mut c_int) -> c_uint
            );
            let bind_api = function!(c"eglBindAPI", unsafe extern "C" fn(c_uint) -> c_uint);
            let create_context = function!(
                c"eglCreateContext",
                unsafe extern "C" fn(
                    *mut c_void,
                    *mut c_void,
                    *mut c_void,
                    *const c_int,
                ) -> *mut c_void
            );
            let make_current = function!(
                c"eglMakeCurrent",
                unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *mut c_void) -> c_uint
            );

            let display = get_display(PLATFORM_SURFACELESS, ptr::null_mut(), ptr::null());
            if display.is_null() || initialize(display, ptr::null_mut(), ptr::null_mut()) == 0 {
                return Err("no surfaceless EGL display".into());
            }
            if bind_api(OPENGL_API) == 0 {
                return Err("no desktop OpenGL".into());
            }
            let context =
                create_context(display, ptr::null_mut(), ptr::null_mut(), CONTEXT.as_ptr());
            if context.is_null()
                || make_current(display, ptr::null_mut(), ptr::null_mut(), context) == 0
            {
                return Err("no OpenGL 3.3 core context".into());
            }

            let get_string = function!(
                c"glGetString",
                unsafe extern "C" fn(c_uint) -> *const c_char
            );
            let renderer = CStr::from_ptr(get_string(GL_RENDERER))
                .to_string_lossy()
                .into_owned();
            // Other drivers accept more than GLSL allows.
            if !renderer.contains("llvmpipe") && !renderer.contains("softpipe") {
                return Err(format!("not a software renderer: {renderer}"));
            }
            Ok(Self {
                get_proc,
                renderer,
                create_shader: function!(c"glCreateShader", Create),
                shader_source: function!(c"glShaderSource", Source),
                compile_shader: function!(c"glCompileShader", Use),
                get_shader_iv: function!(c"glGetShaderiv", GetIv),
                get_shader_log: function!(c"glGetShaderInfoLog", GetLog),
                create_program: function!(c"glCreateProgram", CreateProgram),
                attach_shader: function!(c"glAttachShader", Attach),
                link_program: function!(c"glLinkProgram", Use),
                get_program_iv: function!(c"glGetProgramiv", GetIv),
                get_program_log: function!(c"glGetProgramInfoLog", GetLog),
                get_attrib_location: function!(c"glGetAttribLocation", GetAttribLocation),
                delete_program: function!(c"glDeleteProgram", Use),
            })
        }
    }

    fn result(
        object: c_uint,
        status: c_uint,
        get_iv: GetIv,
        get_log: GetLog,
    ) -> Result<(), String> {
        let mut ok = 0;
        let mut log = vec![0_u8; 4096];
        // SAFETY: a live object, and a log buffer of the given size.
        unsafe {
            get_iv(object, status, &raw mut ok);
            if ok != 0 {
                return Ok(());
            }
            get_log(object, 4096, ptr::null_mut(), log.as_mut_ptr().cast());
        }
        let log = CStr::from_bytes_until_nul(&log).unwrap();
        Err(log.to_string_lossy().into_owned())
    }

    fn compile(&self, stage: Stage, glsl: &str) -> Result<c_uint, String> {
        let ty = match stage {
            Stage::Vertex => 0x8B31,
            Stage::Pixel => 0x8B30,
        };
        let glsl = CString::new(glsl).unwrap();
        let source = glsl.as_ptr();
        // SAFETY: the context is current, and glsl is NUL-terminated.
        let shader = unsafe {
            let shader = (self.create_shader)(ty);
            (self.shader_source)(shader, 1, &raw const source, ptr::null());
            (self.compile_shader)(shader);
            shader
        };
        Self::result(
            shader,
            COMPILE_STATUS,
            self.get_shader_iv,
            self.get_shader_log,
        )?;
        Ok(shader)
    }

    /// Links both shaders. Each of `attributes` must be an active input of
    /// the program, as `gl_shader_init()` looks them up by name.
    fn link(&self, vertex: c_uint, pixel: c_uint, attributes: &[String]) -> Result<(), String> {
        // SAFETY: the context is current, and both shaders are compiled.
        let program = unsafe {
            let program = (self.create_program)();
            (self.attach_shader)(program, vertex);
            (self.attach_shader)(program, pixel);
            (self.link_program)(program);
            program
        };
        let result = Self::result(
            program,
            LINK_STATUS,
            self.get_program_iv,
            self.get_program_log,
        )
        .and_then(|()| {
            let missing = attributes
                .iter()
                .filter(|name| {
                    let name = CString::new(name.as_str()).unwrap();
                    // SAFETY: a linked program and a NUL-terminated name.
                    let location = unsafe { (self.get_attrib_location)(program, name.as_ptr()) };
                    location < 0
                })
                .collect::<Vec<_>>();
            if missing.is_empty() {
                Ok(())
            } else {
                Err(format!("no attribute {missing:?}"))
            }
        });
        // SAFETY: the program is not used again.
        unsafe { (self.delete_program)(program) };
        result
    }

    /// Translates both shaders of a pass, then compiles and links them.
    fn pass(&self, vertex: &CStr, pixel: &CStr) -> Result<(), String> {
        let vertex = rust_translate(vertex, Stage::Vertex).map_err(|e| format!("{e:?}"))?;
        let pixel = rust_translate(pixel, Stage::Pixel).map_err(|e| format!("{e:?}"))?;
        let inputs = vertex
            .attributes
            .iter()
            .filter(|(_, _, input)| *input)
            .map(|(name, _, _)| name.clone())
            .collect::<Vec<_>>();
        let v = self.compile(Stage::Vertex, &vertex.glsl)?;
        let p = self.compile(Stage::Pixel, &pixel.glsl)?;
        self.link(v, p, &inputs)
    }
}

/// Runs `test` with a context, in a process of its own: the driver reads its
/// settings from the environment and stays loaded. `name` is the test that
/// calls this.
fn with_mesa(name: &str, test: impl FnOnce(&Gl)) {
    const CHILD: &str = "OBS_GL_MESA_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name = format!("{}::{name}", module_path!());
        let name = name.split_once("::").unwrap().1;
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture", "--test-threads=1"])
            .env(CHILD, "1")
            .env("LIBGL_ALWAYS_SOFTWARE", "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let status = output.status;
        assert!(
            stdout.contains("running 1 test") && status.success(),
            "{status}\n{stdout}\n{stderr}"
        );
        print!("{stdout}");
        return;
    }

    match Gl::new() {
        Ok(gl) => test(&gl),
        Err(missing) => {
            assert!(std::env::var_os(REQUIRE).is_none(), "{missing}");
            println!("skipped: {missing}");
        }
    }
}

/// Every pass of every effect file: both shaders compile, and link to each
/// other.
#[test]
fn effect_shaders_compile_and_link() {
    with_mesa("effect_shaders_compile_and_link", check_effects);
}

fn check_effects(gl: &Gl) {
    let mut failures = Vec::new();
    let mut passes = BTreeSet::new();
    for pass in effects::shaders().chunks(2) {
        let [vertex, pixel] = pass else {
            panic!("{}: a pass without a pixel shader", pass[0].name);
        };
        assert_eq!((vertex.stage, pixel.stage), (Stage::Vertex, Stage::Pixel));
        // Many passes share both shaders.
        if !passes.insert((vertex.text.clone(), pixel.text.clone())) {
            continue;
        }
        if let Err(error) = gl.pass(&vertex.text, &pixel.text) {
            failures.push(format!("{}: {error}", pixel.name));
        }
    }
    println!("{} passes on {}", passes.len(), gl.renderer);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Valid effect shaders that the C translates wrongly (#7835). The port
/// differs from the C there on purpose (`src/shader_parser.rs`).
const FIXED: &[(&str, &str, &str)] = &[
    (
        "an attribute name that starts with another one's",
        "struct V { float4 pos : POSITION; float2 uv : TEXCOORD0; float2 uv2 : TEXCOORD1; };\n\
         V main(V v) { return v; }",
        "struct V { float4 pos : POSITION; float2 uv : TEXCOORD0; float2 uv2 : TEXCOORD1; };\n\
         float4 main(V v) : TARGET { return float4(v.uv, v.uv2); }",
    ),
    (
        "the same, declared the other way round",
        "struct V { float4 pos : POSITION; float2 uv2 : TEXCOORD1; float2 uv : TEXCOORD0; };\n\
         V main(V v) { return v; }",
        "struct V { float4 pos : POSITION; float2 uv2 : TEXCOORD1; float2 uv : TEXCOORD0; };\n\
         float4 main(V v) : TARGET { return float4(v.uv, v.uv2); }",
    ),
    (
        "an array parameter",
        "struct V { float4 pos : POSITION; float2 uv : TEXCOORD0; };\n\
         V main(V v) { return v; }",
        "uniform float weights[4];\n\
         struct V { float4 pos : POSITION; float2 uv : TEXCOORD0; };\n\
         float4 main(V v) : TARGET { return float4(v.uv, weights[1], weights[3]); }",
    ),
    (
        "plain parameters of main",
        "struct V { float4 pos : POSITION; float2 uv : TEXCOORD0; };\n\
         V main(float4 pos : POSITION, float2 uv : TEXCOORD0)\n\
         { V v; v.pos = pos; v.uv = uv; return v; }",
        "float4 main(float4 pos : POSITION, float2 uv : TEXCOORD0) : TARGET\n\
         { return float4(uv, pos.xy); }",
    ),
];

#[test]
fn fixed_shaders_compile_and_link() {
    with_mesa("fixed_shaders_compile_and_link", check_fixed);
}

fn check_fixed(gl: &Gl) {
    let failures = FIXED
        .iter()
        .filter_map(|(what, vertex, pixel)| {
            let vertex = CString::new(*vertex).unwrap();
            let pixel = CString::new(*pixel).unwrap();
            gl.pass(&vertex, &pixel)
                .err()
                .map(|e| format!("{what}: {e}"))
        })
        .collect::<Vec<_>>();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

const GL_ARRAY_BUFFER: c_uint = 0x8892;
const GL_ELEMENT_ARRAY_BUFFER: c_uint = 0x8893;

type GetError = unsafe extern "C" fn() -> c_uint;
type GetInteger = unsafe extern "C" fn(c_uint, *mut c_int);
type GetIndexed = unsafe extern "C" fn(c_uint, c_uint, *mut c_int);
type GetData = unsafe extern "C" fn(c_uint, isize, isize, *mut c_void);
type BindBuffer = unsafe extern "C" fn(c_uint, c_uint);
type IsBuffer = unsafe extern "C" fn(c_uint) -> u8;
type Finish = unsafe extern "C" fn();

/// What a draw would read, from the state of GL.
struct State {
    get_error: GetError,
    get_integer: GetInteger,
    get_attrib: GetIndexed,
    get_parameter: GetIndexed,
    get_data: GetData,
    bind_buffer: BindBuffer,
    is_buffer: IsBuffer,
    finish: Finish,
}

impl State {
    fn new(gl: &Gl) -> Self {
        macro_rules! function {
            ($name:literal, $ty:ty) => {{
                // SAFETY: the types of the GL header.
                unsafe {
                    let address = (gl.get_proc)($name.as_ptr());
                    assert!(!address.is_null(), "{:?}", $name);
                    core::mem::transmute::<*mut c_void, $ty>(address)
                }
            }};
        }
        Self {
            get_error: function!(c"glGetError", GetError),
            get_integer: function!(c"glGetIntegerv", GetInteger),
            get_attrib: function!(c"glGetVertexAttribiv", GetIndexed),
            get_parameter: function!(c"glGetBufferParameteriv", GetIndexed),
            get_data: function!(c"glGetBufferSubData", GetData),
            bind_buffer: function!(c"glBindBuffer", BindBuffer),
            is_buffer: function!(c"glIsBuffer", IsBuffer),
            finish: function!(c"glFinish", Finish),
        }
    }

    /// Enabled, buffer, width, type and normalized of an attribute location.
    fn attrib(&self, location: c_uint) -> [c_int; 5] {
        [0x8622, 0x889F, 0x8623, 0x8625, 0x886A].map(|what| {
            let mut value = -1;
            // SAFETY: the context is current, and `value` is one integer.
            unsafe { (self.get_attrib)(location, what, &raw mut value) };
            value
        })
    }

    fn index_buffer(&self) -> c_int {
        let mut value = -1;
        // SAFETY: as above.
        unsafe { (self.get_integer)(0x8895, &raw mut value) };
        value
    }

    fn content(&self, target: c_uint, name: c_int) -> Vec<u8> {
        let mut size = 0;
        // SAFETY: as above, and `content` has the size of the buffer.
        unsafe {
            (self.bind_buffer)(target, name as c_uint);
            (self.get_parameter)(target, 0x8764, &raw mut size);
            let mut content = vec![0; size as usize];
            (self.get_data)(
                target,
                0,
                content.len() as isize,
                content.as_mut_ptr().cast(),
            );
            content
        }
    }

    fn check_error(&self) {
        // SAFETY: the context is current.
        assert_eq!(unsafe { (self.get_error)() }, 0);
    }
}

#[test]
fn buffers_reach_the_gpu() {
    with_mesa("buffers_reach_the_gpu", |gl| {
        // SAFETY: the context is current.
        unsafe { gladLoadGLLoader(gl.get_proc) };
        let state = State::new(gl);
        for (name, api) in [
            ("release C", RELEASE),
            ("checked C", CHECKED),
            ("port", PORT),
        ] {
            println!("{name}");
            check_vertex_buffer(&state, &api);
            check_index_buffer(&state, &api);
        }
    });
}

/// The attribute types and numbers of [`check_vertex_buffer`]'s buffer, by
/// location, and the width that a draw should see.
const INPUTS: [(c_int, usize, c_int); 6] = [
    (0, 0, 4),
    (1, 0, 4),
    (2, 0, 4),
    (3, 0, 4),
    (4, 0, 2),
    (4, 1, 3),
];

fn check_vertex_buffer(state: &State, api: &GlBuffers) {
    let old = Vertices {
        num: 5,
        points: true,
        normals: true,
        tangents: true,
        colors: true,
        textures: vec![2, 3],
        seed: 1,
    };
    let new = Vertices {
        seed: 2,
        ..old.clone()
    };
    let check = |vertices: &Vertices| {
        let mut names = Vec::new();
        for (location, (ty, index, width)) in INPUTS.into_iter().enumerate() {
            let [enabled, name, size, component, normalized] = state.attrib(location as c_uint);
            let float_or_byte = if ty == 3 { 0x1401 } else { 0x1406 };
            assert_eq!(
                [enabled, size, component, normalized],
                [1, width, float_or_byte, 1],
                "{ty} {index}"
            );
            assert_eq!(
                state.content(GL_ARRAY_BUFFER, name),
                vertices.content(ty, index),
                "{ty} {index}"
            );
            names.push(name as c_uint);
        }
        names
    };
    let types = INPUTS.map(|input| input.0);
    let indexes = INPUTS.map(|input| input.1);
    let locations = [0, 1, 2, 3, 4, 5];
    // SAFETY: live handles, data that the buffer takes over or that lives for
    // the call, and arrays of the same length.
    unsafe {
        let device = (api.device_new)(false);
        for flags in [0, 2] {
            let buffer = (api.vertexbuffer_create)(device, old.data(), flags);
            assert!(!buffer.is_null());
            let load = || {
                (api.load)(
                    buffer,
                    ptr::null_mut(),
                    types.as_ptr(),
                    indexes.as_ptr(),
                    locations.as_ptr(),
                    types.len(),
                )
            };
            assert!(load());
            let names = check(&old);
            if flags != 0 {
                let data = new.data();
                (api.vertexbuffer_flush_direct)(buffer, data);
                free_data(data);
                assert!(load());
                check(&new);
                (api.vertexbuffer_flush)(buffer);
                check(&old);
            }
            state.check_error();
            (api.vertexbuffer_destroy)(buffer);
            for name in names {
                assert_eq!((state.is_buffer)(name), 0);
            }
        }
        (api.device_free)(device);
    }
}

fn check_index_buffer(state: &State, api: &GlBuffers) {
    let vertices = Vertices {
        num: 3,
        points: true,
        normals: false,
        tangents: false,
        colors: false,
        textures: vec![],
        seed: 1,
    };
    let old = [1u32, 2, 0x0001_0000];
    let new = [7u32, 8, 9];
    let bytes = |indices: [u32; 3]| indices.map(u32::to_ne_bytes).concat();
    // SAFETY: as in `check_vertex_buffer`.
    unsafe {
        let device = (api.device_new)(false);
        let vertex = (api.vertexbuffer_create)(device, vertices.data(), 0);
        let index = (api.indexbuffer_create)(device, 1, super::buffers::block(&old), 3, 2);
        let load = || (api.load)(vertex, index, ptr::null(), ptr::null(), ptr::null(), 0);
        assert!(load());
        let name = state.index_buffer();
        assert_eq!(state.content(GL_ELEMENT_ARRAY_BUFFER, name), bytes(old));
        (api.indexbuffer_flush_direct)(index, new.as_ptr().cast());
        // The flush leaves the vertex array without an index buffer.
        assert!(load());
        assert_eq!(state.content(GL_ELEMENT_ARRAY_BUFFER, name), bytes(new));
        state.check_error();
        (api.indexbuffer_destroy)(index);
        assert_eq!((state.is_buffer)(name as c_uint), 0);
        (api.vertexbuffer_destroy)(vertex);
        (api.device_free)(device);
    }
}

/// Both kinds of timer give a time, and an outer timer covers the inner one.
#[test]
fn timers_measure_the_gpu() {
    with_mesa("timers_measure_the_gpu", |gl| {
        // SAFETY: the context is current.
        unsafe { gladLoadGLLoader(gl.get_proc) };
        let state = State::new(gl);
        for (name, api) in [
            ("release C", RELEASE),
            ("checked C", CHECKED),
            ("port", PORT),
        ] {
            for chained in [false, true] {
                println!("{name}, chained {chained}");
                check_timers(&state, &api, chained);
            }
        }
    });
}

fn check_timers(state: &State, api: &GlBuffers, chained: bool) {
    // SAFETY: live handles and out parameters, and the context is current.
    unsafe {
        let device = (api.device_new)(chained);
        let range = (api.timer_range_create)(device);
        let outer = (api.timer_create)(device);
        let inner = (api.timer_create)(device);
        for _ in 0..3 {
            (api.timer_range_begin)(range);
            (api.timer_begin)(outer);
            (api.timer_begin)(inner);
            (state.finish)();
            (api.timer_end)(inner);
            (state.finish)();
            (api.timer_end)(outer);
            (api.timer_range_end)(range);
            (state.finish)();
            let (mut disjoint, mut frequency) = (true, 0);
            assert!((api.timer_range_get_data)(
                range,
                &raw mut disjoint,
                &raw mut frequency
            ));
            assert_eq!((disjoint, frequency), (false, 1_000_000_000));
            let mut ticks = [0; 2];
            assert!((api.timer_get_data)(outer, &raw mut ticks[0]));
            assert!((api.timer_get_data)(inner, &raw mut ticks[1]));
            assert!(ticks[0] >= ticks[1], "{ticks:?}");
            assert!((1..10_000_000_000).contains(&ticks[0]), "{ticks:?}");
        }
        state.check_error();
        (api.timer_destroy)(outer);
        (api.timer_destroy)(inner);
        (api.timer_range_destroy)(range);
        (api.device_free)(device);
        state.check_error();
    }
}

/// The content of a texture, by way of a staging surface.
fn staged(api: &GlTextures, device: *mut c_void, texture: *mut c_void, macos: bool) -> Vec<u8> {
    // SAFETY: live handles and out parameters, and the context is current.
    unsafe {
        let size = [api.texture_get_width, api.texture_get_height].map(|get| get(texture));
        let format = (api.texture_get_color_format)(texture);
        let surface = (api.stagesurface_create)(device, size[0], size[1], format);
        assert!(!surface.is_null());
        let stage = if macos {
            api.stage_texture_macos
        } else {
            api.stage_texture
        };
        stage(device, surface, texture);
        let (mut address, mut pitch) = (ptr::null_mut(), 0);
        assert!((api.stagesurface_map)(
            surface,
            &raw mut address,
            &raw mut pitch
        ));
        let content = core::slice::from_raw_parts(address, (pitch * size[1]) as usize).to_vec();
        (api.stagesurface_unmap)(surface);
        (api.stagesurface_destroy)(surface);
        content
    }
}

#[test]
fn textures_reach_the_gpu_and_come_back() {
    with_mesa("textures_reach_the_gpu_and_come_back", |gl| {
        // SAFETY: the context is current.
        unsafe { gladLoadGLLoader(gl.get_proc) };
        let state = State::new(gl);
        for (name, api) in [
            ("release C", gl_textures::RELEASE),
            ("checked C", gl_textures::CHECKED),
            ("port", gl_port_textures::PORT),
        ] {
            println!("{name}");
            for macos in [false, true] {
                check_textures(&state, &api, macos);
            }
            check_compressed(&state, &api, name == "port");
        }
    });
}

fn check_textures(state: &State, api: &GlTextures, macos: bool) {
    const WIDTH: u32 = 5;
    const HEIGHT: u32 = 3;
    let image = |start: u8| -> Vec<u8> { (0..60).map(|i| start + i).collect() };
    let (first, second) = (image(10), image(100));
    let data = [first.as_ptr()];
    // SAFETY: as in `check_vertex_buffer`.
    unsafe {
        for copy_type in [textures::COPY_ARB, textures::COPY_FRAMEBUFFER] {
            let device = (api.device_new)(copy_type);
            let create = |data: *const *const u8, flags| {
                let texture =
                    (api.texture_create)(device, WIDTH, HEIGHT, textures::GS_RGBA, 1, data, flags);
                assert!(!texture.is_null());
                texture
            };
            let from = create(data.as_ptr(), textures::GS_DYNAMIC);
            assert_eq!(staged(api, device, from, macos), first);

            let (mut address, mut pitch) = (ptr::null_mut(), 0);
            assert!((api.texture_map)(from, &raw mut address, &raw mut pitch));
            assert_eq!(pitch, WIDTH * 4);
            ptr::copy_nonoverlapping(second.as_ptr(), address, second.len());
            (api.texture_unmap)(from);
            assert_eq!(staged(api, device, from, macos), second);

            let to = create(data.as_ptr(), 0);
            (api.copy_texture_region)(device, to, 2, 1, from, 1, 0, 3, 2);
            let mut expected = first.clone();
            for row in 0..2 {
                let (into, out) = ((row + 1) * 20 + 8, row * 20 + 4);
                expected[into..into + 12].copy_from_slice(&second[out..out + 12]);
            }
            assert_eq!(staged(api, device, to, macos), expected);
            (api.copy_texture)(device, to, from);
            assert_eq!(staged(api, device, to, macos), second);
            state.check_error();
            (api.texture_destroy)(from);
            (api.texture_destroy)(to);
            (api.device_free)(device);
        }
    }
}

/// The C tells GL a wrong size, which GL rejects. A cube of 5x5 pixels is 2x2
/// blocks.
fn check_compressed(state: &State, api: &GlTextures, port: bool) {
    let image = [0u8; 4096];
    let images = [image.as_ptr(); 24];
    // SAFETY: as in `check_vertex_buffer`.
    unsafe {
        let device = (api.device_new)(textures::COPY_ARB);
        for format in [textures::GS_DXT1, textures::GS_DXT5] {
            let cube = (api.cubetexture_create)(device, 5, format, 1, images.as_ptr(), 0);
            assert_eq!(!cube.is_null(), port);
            (api.cubetexture_destroy)(cube);
            let volume = (api.voltexture_create)(device, 8, 8, 4, format, 1, images.as_ptr(), 0);
            assert_eq!(!volume.is_null(), port);
            (api.voltexture_destroy)(volume);
        }
        (api.device_free)(device);
        state.check_error();
    }
}

/// Draws a triangle over all of a 2x2 image and reads it back.
struct Canvas {
    viewport: unsafe extern "C" fn(c_int, c_int, c_int, c_int),
    bind_array: Use,
    array: c_uint,
    draw: unsafe extern "C" fn(c_uint, c_int, c_int),
    read: unsafe extern "C" fn(c_int, c_int, c_int, c_int, c_uint, c_uint, *mut c_void),
}

impl Canvas {
    fn new(gl: &Gl) -> Self {
        type Generate = unsafe extern "C" fn(c_int, *mut c_uint);
        type Bind = unsafe extern "C" fn(c_uint, c_uint);
        const FRAMEBUFFER: c_uint = 0x8D40;
        const RENDERBUFFER: c_uint = 0x8D41;
        const RGBA8: c_uint = 0x8058;
        const COLOR_ATTACHMENT0: c_uint = 0x8CE0;
        // SAFETY: the types are the ones of the GL headers, and the context is
        // current.
        unsafe {
            macro_rules! function {
                ($name:literal, $ty:ty) => {{
                    let address = (gl.get_proc)($name.as_ptr());
                    assert!(!address.is_null(), "{:?}", $name);
                    core::mem::transmute::<*mut c_void, $ty>(address)
                }};
            }
            let (mut frame, mut color, mut array) = (0, 0, 0);
            function!(c"glGenFramebuffers", Generate)(1, &raw mut frame);
            function!(c"glBindFramebuffer", Bind)(FRAMEBUFFER, frame);
            function!(c"glGenRenderbuffers", Generate)(1, &raw mut color);
            function!(c"glBindRenderbuffer", Bind)(RENDERBUFFER, color);
            function!(
                c"glRenderbufferStorage",
                unsafe extern "C" fn(c_uint, c_uint, c_int, c_int)
            )(RENDERBUFFER, RGBA8, 2, 2);
            function!(
                c"glFramebufferRenderbuffer",
                unsafe extern "C" fn(c_uint, c_uint, c_uint, c_uint)
            )(FRAMEBUFFER, COLOR_ATTACHMENT0, RENDERBUFFER, color);
            function!(c"glGenVertexArrays", Generate)(1, &raw mut array);
            Self {
                viewport: function!(
                    c"glViewport",
                    unsafe extern "C" fn(c_int, c_int, c_int, c_int)
                ),
                bind_array: function!(c"glBindVertexArray", Use),
                array,
                draw: function!(c"glDrawArrays", unsafe extern "C" fn(c_uint, c_int, c_int)),
                read: function!(
                    c"glReadPixels",
                    unsafe extern "C" fn(c_int, c_int, c_int, c_int, c_uint, c_uint, *mut c_void)
                ),
            }
        }
    }

    /// With the program, values, textures and samplers that are set.
    fn draw(&self) -> [[u8; 4]; 4] {
        let mut pixels = [[0; 4]; 4];
        // SAFETY: the context is current, and `pixels` has room for 2x2 RGBA.
        unsafe {
            (self.viewport)(0, 0, 2, 2);
            (self.bind_array)(self.array);
            (self.draw)(4, 0, 3);
            (self.read)(0, 0, 2, 2, 0x1908, 0x1401, pixels.as_mut_ptr().cast());
        }
        pixels
    }
}

#[test]
fn shaders_draw_with_their_values() {
    with_mesa("shaders_draw_with_their_values", |gl| {
        // SAFETY: the context is current.
        unsafe { gladLoadGLLoader(gl.get_proc) };
        let state = State::new(gl);
        let canvas = Canvas::new(gl);
        for (name, api) in [
            ("release C", gl_shaders::RELEASE),
            ("checked C", gl_shaders::CHECKED),
            ("port", gl_port_shaders::PORT),
        ] {
            println!("{name}");
            check_shaders(&state, &canvas, &api);
        }
    });
}

fn check_shaders(state: &State, canvas: &Canvas, api: &GlShaders) {
    const VERTEX: &CStr = c"uniform float4x4 ViewProj;
        struct Out { float4 pos : POSITION; float2 uv : TEXCOORD0; };
        Out main(uint id : VERTEXID) {
            Out o;
            float x = float(id & uint(1)) * 4.0 - 1.0;
            float y = float(id >> 1) * 4.0 - 1.0;
            o.pos = mul(float4(x, y, 0.0, 1.0), ViewProj);
            o.uv = float2(x, y) * 0.5 + 0.5;
            return o;
        }";
    const PIXEL: &CStr = c"uniform texture2d image;
        uniform float4 tint = {1.0, 1.0, 1.0, 1.0};
        uniform float3 more;
        uniform bool swap;
        sampler_state smp { Filter = Point; AddressU = Clamp; AddressV = Clamp; };
        struct In { float4 pos : POSITION; float2 uv : TEXCOORD0; };
        float4 main(In v) : TARGET {
            float4 color = image.Sample(smp, v.uv) * tint + float4(more, 0.0);
            return swap ? color.bgra : color;
        }";
    const IMAGE: [[u8; 4]; 4] = [
        [0, 51, 102, 255],
        [51, 102, 0, 255],
        [102, 0, 51, 255],
        [102, 102, 102, 255],
    ];
    let mut turn = [0.0f32; 16];
    for i in 0..4 {
        turn[i * 5] = 1.0;
    }
    // SAFETY: as in `check_vertex_buffer`.
    unsafe {
        let device = (api.device_new)();
        let create = |create: unsafe extern "C" fn(_, _, _, _) -> _, text: &CStr| {
            let mut message: *mut c_char = ptr::null_mut();
            let file = c"mesa".as_ptr();
            let shader: *mut c_void = create(device, text.as_ptr(), file, &raw mut message);
            let said = (!message.is_null()).then(|| CStr::from_ptr(message));
            assert!(!shader.is_null(), "{said:?}");
            shader
        };
        let vertex = create(api.vertexshader_create, VERTEX);
        let pixel = create(api.pixelshader_create, PIXEL);
        let data = [IMAGE.as_ptr().cast::<u8>()];
        let image = || (api.texture_create)(device, 2, 2, textures::GS_RGBA, 1, data.as_ptr(), 0);
        let first = image();
        let get = |name: &CStr| (api.shader_get_param_by_name)(pixel, name.as_ptr());
        (api.load_vertexshader)(device, vertex);
        (api.load_pixelshader)(device, pixel);
        (api.shader_set_matrix4)(
            (api.shader_get_viewproj_matrix)(vertex),
            turn.as_ptr().cast(),
        );
        (api.shader_set_texture)(get(c"image"), first);
        (api.shader_set_vec3)(get(c"more"), [0.0f32; 3].as_ptr().cast());
        (api.shader_set_bool)(get(c"swap"), false);
        assert!((api.draw)(device));
        assert_eq!(canvas.draw(), IMAGE);

        // Changed values, and one that was not declared with a default
        (api.shader_set_vec3)(get(c"more"), [0.2f32, 0.0, 0.4].as_ptr().cast());
        (api.shader_set_bool)(get(c"swap"), true);
        assert!((api.draw)(device));
        let changed = IMAGE.map(|[r, g, b, a]| [b + 102, g, r + 51, a]);
        assert_eq!(canvas.draw(), changed);
        (api.shader_set_vec4)(get(c"tint"), [0.0f32, 1.0, 0.0, 1.0].as_ptr().cast());
        assert!((api.draw)(device));
        assert_eq!(canvas.draw(), IMAGE.map(|[_, g, _, a]| [102, g, 51, a]));

        // Upside down
        (api.shader_set_default)(get(c"tint"));
        turn[5] = -1.0;
        (api.shader_set_matrix4)(
            (api.shader_get_viewproj_matrix)(vertex),
            turn.as_ptr().cast(),
        );
        assert!((api.draw)(device));
        let [a, b, c, d] = changed;
        assert_eq!(canvas.draw(), [c, d, a, b]);

        // Without the texture GL reads black, and a new one is drawn.
        (api.texture_destroy)(first);
        assert!((api.draw)(device));
        assert_eq!(canvas.draw(), [[102, 0, 51, 255]; 4]);
        let second = image();
        (api.shader_set_texture)(get(c"image"), second);
        assert!((api.draw)(device));
        assert_eq!(canvas.draw(), [c, d, a, b]);

        state.check_error();
        (api.shader_destroy)(pixel);
        (api.shader_destroy)(vertex);
        (api.texture_destroy)(second);
        (api.device_free)(device);
        state.check_error();
    }
}

#[test]
fn draws_onto_textures() {
    with_mesa("draws_onto_textures", |gl| {
        // SAFETY: the context is current.
        unsafe { gladLoadGLLoader(gl.get_proc) };
        drawing::install_scene(&gl_drawing::RELEASE);
        drawing::install_scene(&gl_drawing::CHECKED);
        let state = State::new(gl);
        let reader = Reader::new(gl);
        for (name, api) in [
            ("release C", drawing::RELEASE),
            ("checked C", drawing::CHECKED),
            ("port", drawing::PORT),
        ] {
            println!("{name}");
            let painter = Painter::new(&api);
            // SAFETY: the context is current, and each check only uses handles
            // of the painter's device that it makes itself.
            unsafe {
                check_targets(&painter, &reader);
                check_render_state(&painter, &reader);
                check_cube_sides(&painter, &reader, name == "port");
            }
            state.check_error();
            painter.free();
            state.check_error();
        }
    });
}

type Pixels = [[u8; 4]; 16];
type ReadPixels = unsafe extern "C" fn(c_int, c_int, c_int, c_int, c_uint, c_uint, *mut c_void);
type GetAttachment = unsafe extern "C" fn(c_uint, c_uint, c_uint, *mut c_int);
type AttachTexture = unsafe extern "C" fn(c_uint, c_uint, c_uint, c_uint, c_int);
type Generate = unsafe extern "C" fn(c_int, *mut c_uint);

const TEXTURE_2D: c_uint = 0x0DE1;
const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const NONE: *mut c_void = ptr::null_mut();

/// Reads one image of a 4x4 texture through a framebuffer of its own.
struct Reader {
    frame: c_uint,
    bind: BindBuffer,
    attach: AttachTexture,
    read: ReadPixels,
    get_attachment: GetAttachment,
}

impl Reader {
    fn new(gl: &Gl) -> Self {
        macro_rules! function {
            ($name:literal, $ty:ty) => {{
                // SAFETY: the types of the GL header.
                unsafe {
                    let address = (gl.get_proc)($name.as_ptr());
                    assert!(!address.is_null(), "{:?}", $name);
                    core::mem::transmute::<*mut c_void, $ty>(address)
                }
            }};
        }
        let generate = function!(c"glGenFramebuffers", Generate);
        let mut frame = 0;
        // SAFETY: the context is current, and `frame` is one name.
        unsafe { generate(1, &raw mut frame) };
        Self {
            frame,
            bind: function!(c"glBindFramebuffer", BindBuffer),
            attach: function!(c"glFramebufferTexture2D", AttachTexture),
            read: function!(c"glReadPixels", ReadPixels),
            get_attachment: function!(c"glGetFramebufferAttachmentParameteriv", GetAttachment),
        }
    }

    /// The texture that GL draws to.
    fn attached(&self) -> c_uint {
        let mut name = 0;
        // SAFETY: the context is current, and `name` is one integer. The draw
        // framebuffer, its color, and the name of the object.
        unsafe { (self.get_attachment)(0x8CA9, 0x8CE0, 0x8CD1, &raw mut name) };
        name as c_uint
    }

    /// `target` is the one of a 2D texture or of a side of a cube. The first
    /// row is the lowest one of GL.
    fn pixels(&self, target: c_uint, texture: c_uint) -> Pixels {
        const READ_FRAMEBUFFER: c_uint = 0x8CA8;
        const COLOR_ATTACHMENT0: c_uint = 0x8CE0;
        let mut pixels = [[0; 4]; 16];
        // SAFETY: the context is current, and `pixels` has room for 4x4 RGBA.
        unsafe {
            (self.bind)(READ_FRAMEBUFFER, self.frame);
            (self.attach)(READ_FRAMEBUFFER, COLOR_ATTACHMENT0, target, texture, 0);
            (self.read)(0, 0, 4, 4, 0x1908, 0x1401, pixels.as_mut_ptr().cast());
            (self.bind)(READ_FRAMEBUFFER, 0);
        }
        pixels
    }
}

/// A device with a shader that fills the viewport with two colors.
struct Painter<'a> {
    api: &'a drawing::Api,
    device: *mut c_void,
    vertex: *mut c_void,
    pixel: *mut c_void,
}

impl<'a> Painter<'a> {
    fn new(api: &'a drawing::Api) -> Self {
        /// A triangle over all of the viewport, at the depth `z`.
        const VERTEX: &CStr = c"uniform float4x4 ViewProj;
            uniform float z;
            struct Out { float4 pos : POSITION; float2 uv : TEXCOORD0; };
            Out main(uint id : VERTEXID) {
                Out o;
                float x = float(id & uint(1)) * 4.0 - 1.0;
                float y = float(id >> 1) * 4.0 - 1.0;
                o.pos = mul(float4(x, y, z, 1.0), ViewProj);
                o.uv = float2(x, y) * 0.5 + 0.5;
                return o;
            }";
        const PIXEL: &CStr = c"uniform float4 top;
            uniform float4 bottom;
            struct In { float4 pos : POSITION; float2 uv : TEXCOORD0; };
            float4 main(In v) : TARGET { return v.uv.y > 0.5 ? top : bottom; }";
        let mut identity = [[0.0; 4]; 4];
        for (i, row) in identity.iter_mut().enumerate() {
            row[i] = 1.0;
        }
        drawing::set_scene(None, identity);
        let (s, d) = (&api.shaders, &api.drawing);
        // SAFETY: the context is current, and the handles are live.
        unsafe {
            let device = (s.device_new)();
            (d.make_empty_vao)(device);
            let vertex = super::shaders::shader(s, device, Stage::Vertex, VERTEX);
            let pixel = super::shaders::shader(s, device, Stage::Pixel, PIXEL);
            assert!(!vertex.is_null() && !pixel.is_null());
            (s.load_vertexshader)(device, vertex);
            (s.load_pixelshader)(device, pixel);
            // x and y as they are, so y goes up, and a larger z is nearer.
            (d.ortho)(device, -1.0, 1.0, 1.0, -1.0, -1.0, 1.0);
            // GS_NEITHER and GS_BACK: the triangle is only drawn if GL knows
            // which side is its front.
            (d.set_cull_mode)(device, 2);
            (d.set_cull_mode)(device, 0);
            Self {
                api,
                device,
                vertex,
                pixel,
            }
        }
    }

    fn free(self) {
        let s = &self.api.shaders;
        // SAFETY: the last use of the handles.
        unsafe {
            (s.shader_destroy)(self.pixel);
            (s.shader_destroy)(self.vertex);
            (s.device_free)(self.device);
        }
    }

    /// A 4x4 texture to draw to.
    unsafe fn target(&self) -> *mut c_void {
        // SAFETY: a live device.
        unsafe { drawing::target(self.api, self.device, 1 << 2) }
    }

    /// What is in the target.
    unsafe fn pixels(&self, reader: &Reader, texture: *mut c_void) -> Pixels {
        // SAFETY: a live 2D texture, whose object is its GL name.
        let name = unsafe { *(self.api.drawing.texture_get_obj)(texture).cast::<c_uint>() };
        reader.pixels(TEXTURE_2D, name)
    }

    /// `flags`: 1 for the color, 2 for the depth, 4 for the stencil.
    unsafe fn clear(&self, flags: u32, color: [u8; 4]) {
        let color = floats(color);
        // SAFETY: a live device.
        unsafe { (self.api.drawing.clear)(self.device, flags, color.as_ptr().cast(), 1.0, 0) };
    }

    unsafe fn draw(&self, z: f32, top: [u8; 4], bottom: [u8; 4]) {
        let s = &self.api.shaders;
        // SAFETY: live handles.
        unsafe {
            let set = |name, color| {
                let color = floats(color);
                let param = super::shaders::param(s, self.pixel, name);
                (s.shader_set_vec4)(param, color.as_ptr().cast());
            };
            set(c"top", top);
            set(c"bottom", bottom);
            (s.shader_set_float)(super::shaders::param(s, self.vertex, c"z"), z);
            (self.api.drawing.device_draw)(self.device, 3, 0, 3);
        }
    }
}

fn floats(color: [u8; 4]) -> [f32; 4] {
    color.map(|value| f32::from(value) / 255.0)
}

/// A viewport, the depth test, and a depth buffer that two textures share.
///
/// # Safety
/// The context is current.
unsafe fn check_targets(painter: &Painter<'_>, reader: &Reader) {
    let (d, device) = (&painter.api.drawing, painter.device);
    // SAFETY: live handles.
    unsafe {
        let (first, second) = (painter.target(), painter.target());
        let depth = (d.zstencil_create)(device, 4, 4, 2);

        // A part of the target, and the rest stays
        (d.set_render_target)(device, first, depth);
        painter.clear(7, BLUE);
        (d.set_viewport)(device, 0, 0, 2, 4);
        painter.draw(0.0, RED, GREEN);
        // A texture has the top row first.
        let row = |left| [left, left, BLUE, BLUE];
        let expected = [row(RED), row(RED), row(GREEN), row(GREEN)].concat();
        assert_eq!(painter.pixels(reader, first).to_vec(), expected);

        // Only what is nearer is drawn over it (GS_LESS).
        (d.set_viewport)(device, 0, 0, 4, 4);
        (d.enable_depth_test)(device, true);
        (d.depth_function)(device, 1);
        painter.clear(7, BLUE);
        painter.draw(0.0, RED, RED);
        painter.draw(-0.5, GREEN, GREEN);
        assert_eq!(painter.pixels(reader, first), [RED; 16]);
        painter.draw(0.5, GREEN, GREEN);
        assert_eq!(painter.pixels(reader, first), [GREEN; 16]);

        // The other texture with the same depth, and then without one
        (d.set_render_target)(device, second, depth);
        painter.clear(1, BLUE);
        painter.draw(0.0, RED, RED);
        assert_eq!(painter.pixels(reader, second), [BLUE; 16]);
        (d.set_render_target)(device, second, NONE);
        painter.draw(0.0, RED, RED);
        assert_eq!(painter.pixels(reader, second), [RED; 16]);
        assert_eq!(painter.pixels(reader, first), [GREEN; 16]);

        (d.enable_depth_test)(device, false);
        (d.set_render_target)(device, NONE, NONE);
        (d.zstencil_destroy)(depth);
        (painter.api.shaders.texture_destroy)(first);
        (painter.api.shaders.texture_destroy)(second);
    }
}

/// Blending, the color mask and the scissor.
///
/// # Safety
/// The context is current.
unsafe fn check_render_state(painter: &Painter<'_>, reader: &Reader) {
    let (d, device) = (&painter.api.drawing, painter.device);
    // SAFETY: live handles.
    unsafe {
        let texture = painter.target();
        (d.set_render_target)(device, texture, NONE);
        (d.set_viewport)(device, 0, 0, 4, 4);

        // By the source's alpha, which itself is taken as it is
        (d.enable_blending)(device, true);
        (d.blend_function_separate)(device, 4, 5, 1, 0);
        painter.clear(1, BLUE);
        painter.draw(0.0, [255, 0, 0, 51], [255, 0, 0, 51]);
        assert_eq!(painter.pixels(reader, texture), [[51, 0, 204, 51]; 16]);
        (d.enable_blending)(device, false);

        painter.clear(1, BLUE);
        (d.enable_color)(device, true, false, false, true);
        painter.clear(1, [255, 255, 0, 0]);
        (d.enable_color)(device, true, true, true, true);
        assert_eq!(painter.pixels(reader, texture), [[255, 0, 255, 0]; 16]);

        // x, y, width and height
        let rect = [1, 1, 2, 2];
        painter.clear(1, GREEN);
        (d.set_scissor_rect)(device, rect.as_ptr().cast());
        painter.clear(1, RED);
        (d.set_scissor_rect)(device, ptr::null());
        let inside = |i: usize| (1..3).contains(&(i % 4)) && (1..3).contains(&(i / 4));
        let expected: Pixels = core::array::from_fn(|i| if inside(i) { RED } else { GREEN });
        assert_eq!(painter.pixels(reader, texture), expected);

        (d.set_render_target)(device, NONE, NONE);
        (painter.api.shaders.texture_destroy)(texture);
    }
}

/// `in_a_row`: without another target between the sides, which the C gets
/// wrong (#8040).
///
/// # Safety
/// The context is current.
unsafe fn check_cube_sides(painter: &Painter<'_>, reader: &Reader, in_a_row: bool) {
    let (s, d) = (&painter.api.shaders, &painter.api.drawing);
    let device = painter.device;
    let color = |side: u8| [side * 40, 0, 255 - side, 255];
    // SAFETY: live handles.
    unsafe {
        let cube = drawing::cube(painter.api, device, 1 << 2);
        for side in 0..6 {
            if !in_a_row {
                (d.set_cube_render_target)(device, NONE, 0, NONE);
            }
            (d.set_cube_render_target)(device, cube, c_int::from(side), NONE);
            painter.clear(1, color(side));
        }
        let name = reader.attached();
        assert_ne!(name, 0);
        (d.set_cube_render_target)(device, NONE, 0, NONE);
        for side in 0..6 {
            let pixels = reader.pixels(0x8515 + c_uint::from(side), name);
            assert_eq!(pixels, [color(side); 16], "{side}");
        }
        (s.cubetexture_destroy)(cube);
    }
}
