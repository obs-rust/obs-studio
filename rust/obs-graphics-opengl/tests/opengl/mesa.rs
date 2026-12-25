//! Compiles the port's GLSL with Mesa's software renderer: a check that does
//! not depend on the C, since a shader can match the C and still be wrong.
//!
//! It needs libEGL and Mesa, but no display and no GPU. Without them the test
//! says so and passes, unless `OBS_TEST_REQUIRE_GL` is set.

use core::ffi::{c_char, c_int, c_uint, c_void};
use core::ptr;
use std::collections::BTreeSet;
use std::ffi::{CStr, CString};

use super::effects;
use super::glsl::port::Stage;
use super::glsl::rust_translate;

const REQUIRE: &str = "OBS_TEST_REQUIRE_GL";

/// Shipped passes that are not valid GLSL, with a part of the error. The C
/// gives the same GLSL. Remove a pass here together with its fix.
const KNOWN_FAILURES: [(&str, &str); 1] = [
    // obs-rust/obs-studio#7815
    (
        "plugins/obs-filters/data/sdr_on_hdr_filter.effect#3",
        "pow(vec3, float)",
    ),
];

type Create = unsafe extern "C" fn(c_uint) -> c_uint;
type CreateProgram = unsafe extern "C" fn() -> c_uint;
type Source = unsafe extern "C" fn(c_uint, c_int, *const *const c_char, *const c_int);
type Use = unsafe extern "C" fn(c_uint);
type Attach = unsafe extern "C" fn(c_uint, c_uint);
type GetIv = unsafe extern "C" fn(c_uint, c_uint, *mut c_int);
type GetLog = unsafe extern "C" fn(c_uint, c_int, *mut c_int, *mut c_char);

const COMPILE_STATUS: c_uint = 0x8B81;
const LINK_STATUS: c_uint = 0x8B82;

/// An OpenGL 3.3 core context, current on this thread.
struct Gl {
    _egl: libloading::Library,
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

        type Proc = unsafe extern "C" fn(*const c_char) -> *mut c_void;
        // SAFETY: loads the system's libEGL. The types are the ones of the EGL
        // and GL headers, with every handle as a pointer.
        unsafe {
            let egl = libloading::Library::new("libEGL.so.1").map_err(|e| e.to_string())?;
            let get_proc: Proc = *egl.get(b"eglGetProcAddress\0").map_err(|e| e.to_string())?;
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
                delete_program: function!(c"glDeleteProgram", Use),
                _egl: egl,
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

    fn link(&self, vertex: c_uint, pixel: c_uint) -> Result<(), String> {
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
        );
        // SAFETY: the program is not used again.
        unsafe { (self.delete_program)(program) };
        result
    }
}

/// Every pass of every effect file: both shaders compile, and link to each
/// other. The driver reads its settings from the environment and stays loaded,
/// so this runs in a process of its own.
#[test]
fn effect_shaders_compile_and_link() {
    const CHILD: &str = "OBS_GL_MESA_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name = concat!(module_path!(), "::effect_shaders_compile_and_link");
        let name = name.split_once("::").unwrap().1;
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture", "--test-threads=1"])
            .env(CHILD, "1")
            .env("LIBGL_ALWAYS_SOFTWARE", "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stdout.contains("running 1 test"), "{stdout}");
        assert!(output.status.success(), "{stdout}\n{stderr}");
        print!("{stdout}");
        return;
    }

    let gl = match Gl::new() {
        Ok(gl) => gl,
        Err(missing) => {
            assert!(std::env::var_os(REQUIRE).is_none(), "{missing}");
            println!("skipped: {missing}");
            return;
        }
    };
    let mut failures = Vec::new();
    let mut known = Vec::new();
    let mut passes = BTreeSet::new();
    for pass in effects::shaders().chunks(2) {
        let [vertex, pixel] = pass else {
            panic!("{}: a pass without a pixel shader", pass[0].name);
        };
        assert_eq!((vertex.stage, pixel.stage), (Stage::Vertex, Stage::Pixel));
        let glsl = pass
            .iter()
            .map(|shader| rust_translate(&shader.text, shader.stage).unwrap().glsl)
            .collect::<Vec<_>>();
        // Many passes share both shaders.
        if !passes.insert(glsl.clone()) {
            continue;
        }
        let result = gl
            .compile(Stage::Vertex, &glsl[0])
            .and_then(|v| Ok((v, gl.compile(Stage::Pixel, &glsl[1])?)))
            .and_then(|(v, p)| gl.link(v, p));
        if let Err(error) = result {
            match KNOWN_FAILURES
                .iter()
                .find(|(name, part)| *name == pixel.name && error.contains(part))
            {
                Some((name, _)) => known.push(*name),
                None => failures.push(format!("{}: {error}", pixel.name)),
            }
        }
    }
    println!("{} passes on {}", passes.len(), gl.renderer);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(known, KNOWN_FAILURES.map(|(name, _)| name));
}
