//! A fake OpenGL that writes down every call, for comparing the port with the
//! C: the same steps must make the same calls with the same data, in the same
//! order, and log the same. Any one call can be made to fail.
//!
//! The functions go into the pointers of the glad loader, which both sides
//! call GL through. To record another function, add it to [`install`].

use core::ffi::{CStr, c_char, c_int, c_uint, c_void};
use core::fmt::Debug;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Mutex, MutexGuard, Once, PoisonError};

use obs_c_oracle::{gl_buffers, gl_drawing, gl_shaders, gl_textures};

use super::alloc_count::uncounted;
use super::gl_port::gl::glad::*;

/// Which call fails, and how many errors it leaves in GL's queue.
#[derive(Clone, Copy, Debug)]
pub struct Failure {
    pub call: usize,
    pub errors: usize,
}

/// One more than the C reads before it gives up. Fewer would leave none for
/// that case, and more would stay in the queue.
pub const TOO_MANY_ERRORS: usize = 9;

#[derive(Default)]
struct Fake {
    trace: Vec<String>,
    failure: Option<Failure>,
    calls: usize,
    errors: VecDeque<c_uint>,
    last_name: c_uint,
    /// Every object that was made and not deleted: its kind and name.
    live: BTreeSet<(&'static str, c_uint)>,
    mapped: Vec<u8>,
    clock: u64,
    check_hot_calls: bool,
    /// The text of each shader, and of the shaders of each program. See
    /// [`text_has`].
    texts: BTreeMap<c_uint, String>,
}

/// What a run did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Recording {
    /// The GL calls, log lines and notes, in order.
    pub trace: Vec<String>,
    /// The number of calls that could have failed.
    pub calls: usize,
    /// The objects that were not deleted.
    pub leaked: BTreeSet<(&'static str, c_uint)>,
}

thread_local! {
    static FAKE: RefCell<Fake> = RefCell::default();
}

fn with<T>(run: impl FnOnce(&mut Fake) -> T) -> T {
    uncounted(|| FAKE.with_borrow_mut(run))
}

/// Records what `run` does with GL on this thread.
pub fn record(check_hot_calls: bool, failure: Option<Failure>, run: impl FnOnce()) -> Recording {
    install();
    with(|fake| {
        *fake = Fake {
            failure,
            check_hot_calls,
            ..Fake::default()
        };
    });
    run();
    with(|fake| Recording {
        trace: std::mem::take(&mut fake.trace),
        calls: fake.calls,
        leaked: std::mem::take(&mut fake.live),
    })
}

/// Writes down something else that must be the same, as a returned value.
pub fn note(text: String) {
    with(|fake| fake.trace.push(text));
}

pub fn check_hot_calls() -> bool {
    with(|fake| fake.check_hot_calls)
}

pub fn log(level: c_int, message: &str) {
    note(format!("log {level}: {message}"));
}

/// [`log`] for the C.
extern "C" fn c_log(level: c_int, message: *const c_char) {
    // SAFETY: the oracle passes a C string.
    let message = unsafe { CStr::from_ptr(message) };
    log(level, &message.to_string_lossy());
}

/// The bytes behind a pointer argument.
struct Bytes(*const c_void, isize);

impl Debug for Bytes {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if self.0.is_null() {
            return f.write_str("null");
        }
        // SAFETY: GL reads this many bytes from the argument.
        let bytes = unsafe { core::slice::from_raw_parts(self.0.cast::<u8>(), self.1 as usize) };
        write!(f, "{bytes:02x?}")
    }
}

/// Writes down a call. False if it is the one that fails; it then has no other
/// effect than its errors.
fn call(name: &str, args: &[&dyn Debug]) -> bool {
    let args: Vec<_> = uncounted(|| args.iter().map(|arg| format!("{arg:?}")).collect());
    let recorded = with(|fake| {
        fake.trace.push(format!("{name}({})", args.join(", ")));
        let number = fake.calls;
        fake.calls += 1;
        match fake.failure {
            Some(failure) if failure.call == number => {
                const GL_OUT_OF_MEMORY: c_uint = 0x0505;
                fake.errors
                    .extend(core::iter::repeat_n(GL_OUT_OF_MEMORY, failure.errors));
                false
            }
            _ => true,
        }
    });
    drop(args);
    recorded
}

/// If the text of a shader or program has a word that makes the fake compiler
/// do something: `compile_error`, `link_error`, `warning` or `no_attribute`.
fn text_has(name: c_uint, word: &str) -> bool {
    with(|fake| {
        fake.texts
            .get(&name)
            .is_some_and(|text| text.contains(word))
    })
}

/// A `glCreate*` function. 0 if it fails.
fn create(function: &str, kind: &'static str, args: &[&dyn Debug]) -> c_uint {
    if !call(function, args) {
        return 0;
    }
    with(|fake| {
        fake.last_name += 1;
        fake.live.insert((kind, fake.last_name));
        fake.last_name
    })
}

/// A `glDelete*` function for one object. 0 is no error.
fn delete_one(function: &str, kind: &'static str, name: c_uint) {
    call(function, &[&name]);
    with(|fake| {
        if name != 0 && !fake.live.remove(&(kind, name)) {
            fake.trace.push(format!("deleted a dead {kind}: {name}"));
        }
    });
}

/// A `glGen*` function.
fn generate(function: &str, kind: &'static str, count: c_int, names: *mut c_uint) {
    if !call(function, &[&count]) {
        return;
    }
    with(|fake| {
        for index in 0..count as usize {
            fake.last_name += 1;
            fake.live.insert((kind, fake.last_name));
            // SAFETY: the caller has room for `count` names.
            unsafe { names.add(index).write(fake.last_name) };
        }
    });
}

/// A `glDelete*` function. GL deletes even when an older error is queued.
fn delete(function: &str, kind: &'static str, count: c_int, names: *const c_uint) {
    // SAFETY: the caller passes `count` names.
    let names = unsafe { core::slice::from_raw_parts(names, count as usize) };
    call(function, &[&count, &names]);
    with(|fake| {
        for &name in names {
            if !fake.live.remove(&(kind, name)) {
                fake.trace.push(format!("deleted a dead {kind}: {name}"));
            }
        }
    });
}

/// If the fake GL has anisotropic filtering. That is one variable for all
/// threads, so a test that makes samplers holds the guard meanwhile.
pub fn set_anisotropy(extension: bool) -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    let guard = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    // Loads the fake GL.
    record(false, None, || {});
    // SAFETY: only this function writes it, with the lock held.
    unsafe { GLAD_GL_EXT_texture_filter_anisotropic = extension.into() };
    guard
}

/// Takes the objects that the C forgets to delete out of the port's trace.
/// `create_buffers()` loses the name of a texture coordinate buffer when GL
/// has no memory for its content. `timer_chain_next()` loses a query when a
/// checked build finds an error of the `glEndQuery` before it. `get_fbo()`
/// loses the framebuffer for the size before. `create_gl_sampler()` loses a
/// sampler when it finds an error of an earlier call after making it.
fn without(mut trace: Vec<String>, leaked: &BTreeSet<(&'static str, u32)>) -> Vec<String> {
    for (kind, name) in leaked {
        let function = match *kind {
            "buffer" => "glDeleteBuffers",
            "query" => "glDeleteQueries",
            "framebuffer" => "glDeleteFramebuffers",
            "sampler" => "glDeleteSamplers",
            _ => panic!("the C leaks a {kind}"),
        };
        let last = format!("{name}])");
        let alone = format!("{function}(1, [{name}])");
        let at = trace
            .iter()
            .position(|line| {
                *line == alone || line.starts_with(function) && line.ends_with(&format!(", {last}"))
            })
            .unwrap_or_else(|| panic!("the port does not delete {kind} {name}: {trace:#?}"));
        if trace[at] == alone {
            // And its error check.
            trace.drain(at..at + 2);
        } else {
            let (count, names) = trace[at][function.len() + 1..].split_once(", ").unwrap();
            let count = count.parse::<usize>().unwrap() - 1;
            let names = names.strip_suffix(&format!(", {last}")).unwrap();
            trace[at] = format!("{function}({count}, {names}])");
        }
    }
    trace
}

/// Fails unless the port did the same as the C, and deleted every object.
pub fn assert_same(context: &str, port: Recording, c: &Recording) {
    assert!(port.leaked.is_empty(), "{context}: {port:#?}");
    let port_trace = if c.leaked.is_empty() {
        port.trace
    } else {
        without(port.trace, &c.leaked)
    };
    if port_trace != c.trace {
        let at = port_trace
            .iter()
            .zip(&c.trace)
            .take_while(|(port, c)| port == c)
            .count();
        panic!(
            "{context}: line {at}\nport: {:#?}\nC: {:#?}\nbefore: {:#?}",
            port_trace.get(at..(at + 4).min(port_trace.len())),
            c.trace.get(at..(at + 4).min(c.trace.len())),
            &c.trace[at.saturating_sub(6)..at],
        );
    }
}

/// The bytes of an image that a caller passes to GL, with every row on a 4
/// byte boundary.
fn image_bytes(format: c_uint, ty: c_uint, width: c_int, height: c_int, depth: c_int) -> isize {
    let values = match format {
        0x1903 => 1,
        0x8227 => 2,
        0x1907 => 3,
        _ => 4,
    };
    let pixel = match ty {
        0x1401 => values,
        0x1403 | 0x140B => values * 2,
        0x1406 => values * 4,
        // Four values in 32 bits
        _ => 4,
    };
    let row = (width as isize * pixel + 3) & !3;
    row * height as isize * depth as isize
}

/// The fake functions.
#[allow(clippy::too_many_arguments, reason = "the functions of GL")]
mod gl {
    /// What `glMapBuffer` gives: enough for the buffers of the tests.
    const MAPPED_BYTES: usize = 4096;

    use super::{
        Bytes, CStr, c_char, c_int, c_uint, c_void, call, create, delete, delete_one, generate,
        image_bytes, text_has, with,
    };

    const LOG: &CStr = c"what the compiler says";

    pub extern "system" fn active_texture(unit: c_uint) {
        call("glActiveTexture", &[&unit]);
    }
    pub extern "system" fn bind_sampler(unit: c_uint, name: c_uint) {
        call("glBindSampler", &[&unit, &name]);
    }
    pub extern "system" fn create_shader(ty: c_uint) -> c_uint {
        create("glCreateShader", "shader", &[&ty])
    }
    pub extern "system" fn delete_shader(name: c_uint) {
        delete_one("glDeleteShader", "shader", name);
    }
    pub extern "system" fn shader_source(
        name: c_uint,
        count: c_int,
        texts: *const *const c_char,
        lengths: *const c_int,
    ) {
        assert!(count == 1 && lengths.is_null());
        // SAFETY: one C string.
        let text = unsafe { CStr::from_ptr(*texts) };
        let text = text.to_string_lossy().into_owned();
        call("glShaderSource", &[&name, &text]);
        with(|fake| fake.texts.insert(name, text));
    }
    pub extern "system" fn compile_shader(name: c_uint) {
        call("glCompileShader", &[&name]);
    }
    /// The status, or the length of the log.
    fn status(what: c_uint, failed: bool, says_something: bool) -> c_int {
        match what {
            0x8B81 | 0x8B82 => (!failed).into(),
            0x8B84 if says_something => LOG.to_bytes_with_nul().len() as c_int,
            _ => 0,
        }
    }
    pub extern "system" fn get_shader_iv(name: c_uint, what: c_uint, value: *mut c_int) {
        // Also when it fails: the C prints uninitialised memory if it does not
        // get the length or the log.
        if call("glGetShaderiv", &[&name, &what]) || what == 0x8B84 {
            let failed = text_has(name, "compile_error");
            // SAFETY: an out parameter.
            unsafe { value.write(status(what, failed, failed || text_has(name, "warning"))) };
        }
    }
    fn write_log(function: &str, name: c_uint, room: c_int, written: *mut c_int, log: *mut c_char) {
        call(function, &[&name, &room]);
        assert!(room as usize >= LOG.to_bytes_with_nul().len());
        // SAFETY: out parameters with this much room.
        unsafe {
            written.write(LOG.to_bytes().len() as c_int);
            log.copy_from_nonoverlapping(LOG.as_ptr(), LOG.to_bytes_with_nul().len());
        }
    }
    pub extern "system" fn get_shader_info_log(
        name: c_uint,
        room: c_int,
        written: *mut c_int,
        log: *mut c_char,
    ) {
        write_log("glGetShaderInfoLog", name, room, written, log);
    }
    pub extern "system" fn create_program() -> c_uint {
        create("glCreateProgram", "program", &[])
    }
    pub extern "system" fn delete_program(name: c_uint) {
        delete_one("glDeleteProgram", "program", name);
    }
    pub extern "system" fn attach_shader(program: c_uint, shader: c_uint) {
        call("glAttachShader", &[&program, &shader]);
        with(|fake| {
            let text = fake.texts.get(&shader).cloned().unwrap_or_default();
            *fake.texts.entry(program).or_default() += &text;
        });
    }
    pub extern "system" fn detach_shader(program: c_uint, shader: c_uint) {
        call("glDetachShader", &[&program, &shader]);
    }
    pub extern "system" fn link_program(name: c_uint) {
        call("glLinkProgram", &[&name]);
    }
    pub extern "system" fn get_program_iv(name: c_uint, what: c_uint, value: *mut c_int) {
        if call("glGetProgramiv", &[&name, &what]) || what == 0x8B84 {
            let failed = text_has(name, "link_error");
            // SAFETY: an out parameter.
            unsafe { value.write(status(what, failed, failed)) };
        }
    }
    pub extern "system" fn get_program_info_log(
        name: c_uint,
        room: c_int,
        written: *mut c_int,
        log: *mut c_char,
    ) {
        write_log("glGetProgramInfoLog", name, room, written, log);
    }
    pub extern "system" fn get_attrib_location(program: c_uint, name: *const c_char) -> c_int {
        // SAFETY: a C string.
        let name = unsafe { CStr::from_ptr(name) };
        if !call("glGetAttribLocation", &[&program, &name]) || text_has(program, "no_attribute") {
            return -1;
        }
        c_int::from(name.to_bytes().last().copied().unwrap_or(0)) % 16
    }
    pub extern "system" fn get_uniform_location(program: c_uint, name: *const c_char) -> c_int {
        // SAFETY: a C string.
        let name = unsafe { CStr::from_ptr(name) };
        let unused = name.to_bytes().starts_with(b"unused");
        if !call("glGetUniformLocation", &[&program, &name]) || unused {
            return -1;
        }
        name.to_bytes().iter().map(|&byte| c_int::from(byte)).sum()
    }
    pub extern "system" fn use_program(name: c_uint) {
        call("glUseProgram", &[&name]);
    }
    pub extern "system" fn uniform_1i(location: c_int, value: c_int) {
        call("glUniform1i", &[&location, &value]);
    }
    macro_rules! uniforms {
        ($($fake:ident $function:literal $size:literal;)*) => {$(
            pub extern "system" fn $fake(location: c_int, count: c_int, values: *const c_void) {
                assert_eq!(count, 1);
                call($function, &[&location, &Bytes(values.cast(), $size)]);
            }
        )*};
    }
    uniforms! {
        uniform_1iv "glUniform1iv" 4;
        uniform_2iv "glUniform2iv" 8;
        uniform_3iv "glUniform3iv" 12;
        uniform_4iv "glUniform4iv" 16;
        uniform_1fv "glUniform1fv" 4;
        uniform_2fv "glUniform2fv" 8;
        uniform_3fv "glUniform3fv" 12;
        uniform_4fv "glUniform4fv" 16;
    }
    pub extern "system" fn uniform_matrix_4fv(
        location: c_int,
        count: c_int,
        transpose: u8,
        values: *const c_void,
    ) {
        assert_eq!((count, transpose), (1, 0));
        call(
            "glUniformMatrix4fv",
            &[&location, &Bytes(values.cast(), 64)],
        );
    }

    pub extern "system" fn get_error() -> c_uint {
        with(|fake| {
            let error = fake.errors.pop_front().unwrap_or(0);
            fake.trace.push(format!("glGetError() = {error:#x}"));
            error
        })
    }
    pub extern "system" fn gen_buffers(count: c_int, names: *mut c_uint) {
        generate("glGenBuffers", "buffer", count, names);
    }
    pub extern "system" fn delete_buffers(count: c_int, names: *const c_uint) {
        delete("glDeleteBuffers", "buffer", count, names);
    }
    pub extern "system" fn bind_buffer(target: c_uint, name: c_uint) {
        call("glBindBuffer", &[&target, &name]);
    }
    pub extern "system" fn buffer_data(
        target: c_uint,
        size: isize,
        data: *const c_void,
        usage: c_uint,
    ) {
        call(
            "glBufferData",
            &[&target, &size, &Bytes(data, size), &usage],
        );
    }
    pub extern "system" fn map_buffer_range(
        target: c_uint,
        offset: isize,
        size: isize,
        access: c_uint,
    ) -> *mut c_void {
        if !call("glMapBufferRange", &[&target, &offset, &size, &access]) {
            return core::ptr::null_mut();
        }
        with(|fake| {
            fake.mapped = vec![0xcd; size as usize];
            fake.mapped.as_mut_ptr().cast()
        })
    }
    pub extern "system" fn tex_parameteri(target: c_uint, name: c_uint, value: c_int) {
        call("glTexParameteri", &[&target, &name, &value]);
    }
    pub extern "system" fn bind_texture(target: c_uint, name: c_uint) {
        call("glBindTexture", &[&target, &name]);
    }
    pub extern "system" fn tex_sub_image_2d(
        target: c_uint,
        level: c_int,
        x: c_int,
        y: c_int,
        width: c_int,
        height: c_int,
        format: c_uint,
        ty: c_uint,
        offset: *const c_void,
    ) {
        call(
            "glTexSubImage2D",
            &[
                &target, &level, &x, &y, &width, &height, &format, &ty, &offset,
            ],
        );
    }
    pub extern "system" fn compressed_tex_sub_image_2d(
        target: c_uint,
        level: c_int,
        x: c_int,
        y: c_int,
        width: c_int,
        height: c_int,
        format: c_uint,
        size: c_int,
        offset: *const c_void,
    ) {
        call(
            "glCompressedTexSubImage2D",
            &[
                &target, &level, &x, &y, &width, &height, &format, &size, &offset,
            ],
        );
    }
    pub extern "system" fn get_tex_image(
        target: c_uint,
        level: c_int,
        format: c_uint,
        ty: c_uint,
        offset: *mut c_void,
    ) {
        call("glGetTexImage", &[&target, &level, &format, &ty, &offset]);
    }
    pub extern "system" fn read_pixels(
        x: c_int,
        y: c_int,
        width: c_int,
        height: c_int,
        format: c_uint,
        ty: c_uint,
        offset: *mut c_void,
    ) {
        call(
            "glReadPixels",
            &[&x, &y, &width, &height, &format, &ty, &offset],
        );
    }
    pub extern "system" fn sampler_parameteri(sampler: c_uint, name: c_uint, value: c_int) {
        call("glSamplerParameteri", &[&sampler, &name, &value]);
    }
    pub extern "system" fn bind_renderbuffer(a: c_uint, b: c_uint) {
        call("glBindRenderbuffer", &[&a, &b]);
    }
    pub extern "system" fn renderbuffer_storage(a: c_uint, b: c_uint, c: c_int, d: c_int) {
        call("glRenderbufferStorage", &[&a, &b, &c, &d]);
    }
    pub extern "system" fn framebuffer_renderbuffer(a: c_uint, b: c_uint, c: c_uint, d: c_uint) {
        call("glFramebufferRenderbuffer", &[&a, &b, &c, &d]);
    }
    pub extern "system" fn enable(a: c_uint) {
        call("glEnable", &[&a]);
    }
    pub extern "system" fn disable(a: c_uint) {
        call("glDisable", &[&a]);
    }
    pub extern "system" fn cull_face(a: c_uint) {
        call("glCullFace", &[&a]);
    }
    pub extern "system" fn front_face(a: c_uint) {
        call("glFrontFace", &[&a]);
    }
    pub extern "system" fn stencil_mask(a: c_uint) {
        call("glStencilMask", &[&a]);
    }
    pub extern "system" fn color_mask(a: u8, b: u8, c: u8, d: u8) {
        call("glColorMask", &[&a, &b, &c, &d]);
    }
    pub extern "system" fn blend_func(a: c_uint, b: c_uint) {
        call("glBlendFunc", &[&a, &b]);
    }
    pub extern "system" fn blend_func_separate(a: c_uint, b: c_uint, c: c_uint, d: c_uint) {
        call("glBlendFuncSeparate", &[&a, &b, &c, &d]);
    }
    pub extern "system" fn blend_equation(a: c_uint) {
        call("glBlendEquation", &[&a]);
    }
    pub extern "system" fn depth_func(a: c_uint) {
        call("glDepthFunc", &[&a]);
    }
    pub extern "system" fn stencil_func_separate(a: c_uint, b: c_uint, c: c_int, d: c_uint) {
        call("glStencilFuncSeparate", &[&a, &b, &c, &d]);
    }
    pub extern "system" fn stencil_op_separate(a: c_uint, b: c_uint, c: c_uint, d: c_uint) {
        call("glStencilOpSeparate", &[&a, &b, &c, &d]);
    }
    pub extern "system" fn viewport(a: c_int, b: c_int, c: c_int, d: c_int) {
        call("glViewport", &[&a, &b, &c, &d]);
    }
    pub extern "system" fn scissor(a: c_int, b: c_int, c: c_int, d: c_int) {
        call("glScissor", &[&a, &b, &c, &d]);
    }
    pub extern "system" fn clear_color(a: f32, b: f32, c: f32, d: f32) {
        call("glClearColor", &[&a, &b, &c, &d]);
    }
    pub extern "system" fn clear_depth(a: f64) {
        call("glClearDepth", &[&a]);
    }
    pub extern "system" fn clear_stencil(a: c_int) {
        call("glClearStencil", &[&a]);
    }
    pub extern "system" fn clear(a: c_uint) {
        call("glClear", &[&a]);
    }
    pub extern "system" fn draw_elements(a: c_uint, b: c_int, c: c_uint, d: *const c_void) {
        call("glDrawElements", &[&a, &b, &c, &d]);
    }
    pub extern "system" fn draw_arrays(a: c_uint, b: c_int, c: c_int) {
        call("glDrawArrays", &[&a, &b, &c]);
    }
    pub extern "system" fn push_debug_group(
        source: c_uint,
        id: c_uint,
        length: c_int,
        text: *const c_char,
    ) {
        assert_eq!(length, -1);
        // SAFETY: a C string.
        let text = unsafe { CStr::from_ptr(text) };
        call("glPushDebugGroupKHR", &[&source, &id, &text]);
    }
    pub extern "system" fn pop_debug_group() {
        call("glPopDebugGroupKHR", &[]);
    }
    pub extern "system" fn gen_renderbuffers(count: c_int, names: *mut c_uint) {
        generate("glGenRenderbuffers", "renderbuffer", count, names);
    }
    pub extern "system" fn delete_renderbuffers(count: c_int, names: *const c_uint) {
        delete("glDeleteRenderbuffers", "renderbuffer", count, names);
    }
    pub extern "system" fn bind_framebuffer(target: c_uint, name: c_uint) {
        call("glBindFramebuffer", &[&target, &name]);
    }
    pub extern "system" fn framebuffer_texture_2d(
        target: c_uint,
        attachment: c_uint,
        texture_target: c_uint,
        texture: c_uint,
        level: c_int,
    ) {
        call(
            "glFramebufferTexture2D",
            &[&target, &attachment, &texture_target, &texture, &level],
        );
    }
    pub extern "system" fn read_buffer(source: c_uint) {
        call("glReadBuffer", &[&source]);
    }
    pub extern "system" fn copy_tex_sub_image_2d(
        target: c_uint,
        level: c_int,
        to_x: c_int,
        to_y: c_int,
        x: c_int,
        y: c_int,
        width: c_int,
        height: c_int,
    ) {
        call(
            "glCopyTexSubImage2D",
            &[&target, &level, &to_x, &to_y, &x, &y, &width, &height],
        );
    }
    pub extern "system" fn copy_image_sub_data(
        a: c_uint,
        b: c_uint,
        c: c_int,
        d: c_int,
        e: c_int,
        f: c_int,
        g: c_uint,
        h: c_uint,
        i: c_int,
        j: c_int,
        k: c_int,
        l: c_int,
        m: c_int,
        n: c_int,
        o: c_int,
    ) {
        call(
            "glCopyImageSubData",
            &[&a, &b, &c, &d, &e, &f, &g, &h, &i, &j, &k, &l, &m, &n, &o],
        );
    }
    pub extern "system" fn copy_image_sub_data_nv(
        a: c_uint,
        b: c_uint,
        c: c_int,
        d: c_int,
        e: c_int,
        f: c_int,
        g: c_uint,
        h: c_uint,
        i: c_int,
        j: c_int,
        k: c_int,
        l: c_int,
        m: c_int,
        n: c_int,
        o: c_int,
    ) {
        call(
            "glCopyImageSubDataNV",
            &[&a, &b, &c, &d, &e, &f, &g, &h, &i, &j, &k, &l, &m, &n, &o],
        );
    }
    pub extern "system" fn gen_textures(count: c_int, names: *mut c_uint) {
        generate("glGenTextures", "texture", count, names);
    }
    pub extern "system" fn delete_textures(count: c_int, names: *const c_uint) {
        delete("glDeleteTextures", "texture", count, names);
    }
    pub extern "system" fn gen_samplers(count: c_int, names: *mut c_uint) {
        generate("glGenSamplers", "sampler", count, names);
    }
    pub extern "system" fn delete_samplers(count: c_int, names: *const c_uint) {
        delete("glDeleteSamplers", "sampler", count, names);
    }
    pub extern "system" fn gen_framebuffers(count: c_int, names: *mut c_uint) {
        generate("glGenFramebuffers", "framebuffer", count, names);
    }
    pub extern "system" fn delete_framebuffers(count: c_int, names: *const c_uint) {
        delete("glDeleteFramebuffers", "framebuffer", count, names);
    }
    pub extern "system" fn tex_image_2d(
        target: c_uint,
        level: c_int,
        internal: c_int,
        width: c_int,
        height: c_int,
        border: c_int,
        format: c_uint,
        ty: c_uint,
        data: *const c_void,
    ) {
        let data = Bytes(data, image_bytes(format, ty, width, height, 1));
        call(
            "glTexImage2D",
            &[
                &target, &level, &internal, &width, &height, &border, &format, &ty, &data,
            ],
        );
    }
    pub extern "system" fn tex_image_3d(
        target: c_uint,
        level: c_int,
        internal: c_int,
        width: c_int,
        height: c_int,
        depth: c_int,
        border: c_int,
        format: c_uint,
        ty: c_uint,
        data: *const c_void,
    ) {
        let data = Bytes(data, image_bytes(format, ty, width, height, depth));
        call(
            "glTexImage3D",
            &[
                &target, &level, &internal, &width, &height, &depth, &border, &format, &ty, &data,
            ],
        );
    }
    pub extern "system" fn compressed_tex_image_2d(
        target: c_uint,
        level: c_int,
        internal: c_uint,
        width: c_int,
        height: c_int,
        border: c_int,
        size: c_int,
        data: *const c_void,
    ) {
        let data = Bytes(data, size as isize);
        call(
            "glCompressedTexImage2D",
            &[
                &target, &level, &internal, &width, &height, &border, &size, &data,
            ],
        );
    }
    pub extern "system" fn compressed_tex_image_3d(
        target: c_uint,
        level: c_int,
        internal: c_uint,
        width: c_int,
        height: c_int,
        depth: c_int,
        border: c_int,
        size: c_int,
        data: *const c_void,
    ) {
        let data = Bytes(data, size as isize);
        call(
            "glCompressedTexImage3D",
            &[
                &target, &level, &internal, &width, &height, &depth, &border, &size, &data,
            ],
        );
    }
    pub extern "system" fn sampler_parameterfv(sampler: c_uint, name: c_uint, values: *const f32) {
        // SAFETY: a border color is four floats.
        let values = unsafe { core::slice::from_raw_parts(values, 4) };
        call("glSamplerParameterfv", &[&sampler, &name, &values]);
    }
    pub extern "system" fn get_integer_v(name: c_uint, value: *mut c_int) {
        if call("glGetIntegerv", &[&name]) {
            // SAFETY: an out parameter. The largest anisotropy, or the name of
            // the bound framebuffer.
            unsafe { value.write(if name == 0x84FF { 16 } else { 77 }) };
        }
    }
    pub extern "system" fn map_buffer(target: c_uint, access: c_uint) -> *mut c_void {
        if !call("glMapBuffer", &[&target, &access]) {
            return core::ptr::null_mut();
        }
        with(|fake| {
            fake.mapped = vec![0xab; MAPPED_BYTES];
            fake.mapped.as_mut_ptr().cast()
        })
    }
    pub extern "system" fn unmap_buffer(target: c_uint) -> u8 {
        let mapped = with(|fake| std::mem::take(&mut fake.mapped));
        call("glUnmapBuffer", &[&target, &mapped]).into()
    }
    pub extern "system" fn gen_vertex_arrays(count: c_int, names: *mut c_uint) {
        generate("glGenVertexArrays", "vertex array", count, names);
    }
    pub extern "system" fn delete_vertex_arrays(count: c_int, names: *const c_uint) {
        delete("glDeleteVertexArrays", "vertex array", count, names);
    }
    pub extern "system" fn bind_vertex_array(name: c_uint) {
        call("glBindVertexArray", &[&name]);
    }
    pub extern "system" fn vertex_attrib_pointer(
        location: c_uint,
        width: c_int,
        ty: c_uint,
        normalized: u8,
        stride: c_int,
        offset: *const c_void,
    ) {
        call(
            "glVertexAttribPointer",
            &[&location, &width, &ty, &normalized, &stride, &offset],
        );
    }
    pub extern "system" fn enable_vertex_attrib_array(location: c_uint) {
        call("glEnableVertexAttribArray", &[&location]);
    }
    pub extern "system" fn gen_queries(count: c_int, names: *mut c_uint) {
        generate("glGenQueries", "query", count, names);
    }
    pub extern "system" fn delete_queries(count: c_int, names: *const c_uint) {
        delete("glDeleteQueries", "query", count, names);
    }
    pub extern "system" fn query_counter(name: c_uint, target: c_uint) {
        call("glQueryCounter", &[&name, &target]);
    }
    pub extern "system" fn begin_query(target: c_uint, name: c_uint) {
        call("glBeginQuery", &[&target, &name]);
    }
    pub extern "system" fn end_query(target: c_uint) {
        call("glEndQuery", &[&target]);
    }
    /// Not available on every third call, and each result is later.
    pub extern "system" fn get_query_object_iv(name: c_uint, what: c_uint, value: *mut c_int) {
        if call("glGetQueryObjectiv", &[&name, &what]) {
            let available = with(|fake| {
                fake.clock += 1;
                !fake.clock.is_multiple_of(3)
            });
            // SAFETY: an out parameter.
            unsafe { value.write(available.into()) };
        }
    }
    pub extern "system" fn get_query_object_ui64v(name: c_uint, what: c_uint, value: *mut u64) {
        if call("glGetQueryObjectui64v", &[&name, &what]) {
            let time = with(|fake| {
                fake.clock += 1;
                fake.clock * fake.clock
            });
            // SAFETY: an out parameter.
            unsafe { value.write(time) };
        }
    }
}

/// Puts the fake functions into glad's pointers, and [`c_log`] into the C's.
/// They keep their state per thread, so tests can run side by side.
fn install() {
    static ONCE: Once = Once::new();

    // SAFETY: the pointers have these types, and no test of this process uses
    // them before this.
    ONCE.call_once(|| unsafe {
        for set_log in [
            gl_buffers::RELEASE.set_log,
            gl_buffers::CHECKED.set_log,
            gl_textures::RELEASE.set_log,
            gl_textures::CHECKED.set_log,
            gl_shaders::RELEASE.set_log,
            gl_shaders::CHECKED.set_log,
        ] {
            set_log(Some(c_log));
        }
        for api in [gl_drawing::RELEASE, gl_drawing::CHECKED] {
            super::drawing::install_scene(&api);
        }
        glad_glGetError = Some(gl::get_error);
        install_drawing();
        glad_glActiveTexture = Some(gl::active_texture);
        glad_glBindSampler = Some(gl::bind_sampler);
        glad_glCreateShader = Some(gl::create_shader);
        glad_glDeleteShader = Some(gl::delete_shader);
        glad_glShaderSource = Some(gl::shader_source);
        glad_glCompileShader = Some(gl::compile_shader);
        glad_glGetShaderiv = Some(gl::get_shader_iv);
        glad_glGetShaderInfoLog = Some(gl::get_shader_info_log);
        glad_glCreateProgram = Some(gl::create_program);
        glad_glDeleteProgram = Some(gl::delete_program);
        glad_glAttachShader = Some(gl::attach_shader);
        glad_glDetachShader = Some(gl::detach_shader);
        glad_glLinkProgram = Some(gl::link_program);
        glad_glGetProgramiv = Some(gl::get_program_iv);
        glad_glGetProgramInfoLog = Some(gl::get_program_info_log);
        glad_glGetAttribLocation = Some(gl::get_attrib_location);
        glad_glGetUniformLocation = Some(gl::get_uniform_location);
        glad_glUseProgram = Some(gl::use_program);
        glad_glUniform1i = Some(gl::uniform_1i);
        glad_glUniform1iv = Some(gl::uniform_1iv);
        glad_glUniform1fv = Some(gl::uniform_1fv);
        glad_glUniform2iv = Some(gl::uniform_2iv);
        glad_glUniform2fv = Some(gl::uniform_2fv);
        glad_glUniform3iv = Some(gl::uniform_3iv);
        glad_glUniform3fv = Some(gl::uniform_3fv);
        glad_glUniform4iv = Some(gl::uniform_4iv);
        glad_glUniform4fv = Some(gl::uniform_4fv);
        glad_glUniformMatrix4fv = Some(gl::uniform_matrix_4fv);
        glad_glGenBuffers = Some(gl::gen_buffers);
        glad_glDeleteBuffers = Some(gl::delete_buffers);
        glad_glBindBuffer = Some(gl::bind_buffer);
        glad_glBufferData = Some(gl::buffer_data);
        glad_glMapBufferRange = Some(gl::map_buffer_range);
        glad_glTexParameteri = Some(gl::tex_parameteri);
        glad_glBindTexture = Some(gl::bind_texture);
        glad_glTexSubImage2D = Some(gl::tex_sub_image_2d);
        glad_glCompressedTexSubImage2D = Some(gl::compressed_tex_sub_image_2d);
        glad_glGetTexImage = Some(gl::get_tex_image);
        glad_glReadPixels = Some(gl::read_pixels);
        glad_glSamplerParameteri = Some(gl::sampler_parameteri);
        glad_glBindFramebuffer = Some(gl::bind_framebuffer);
        glad_glFramebufferTexture2D = Some(gl::framebuffer_texture_2d);
        glad_glReadBuffer = Some(gl::read_buffer);
        glad_glCopyTexSubImage2D = Some(gl::copy_tex_sub_image_2d);
        glad_glCopyImageSubData = Some(gl::copy_image_sub_data);
        glad_glCopyImageSubDataNV = Some(gl::copy_image_sub_data_nv);
        glad_glGenTextures = Some(gl::gen_textures);
        glad_glDeleteTextures = Some(gl::delete_textures);
        glad_glGenSamplers = Some(gl::gen_samplers);
        glad_glDeleteSamplers = Some(gl::delete_samplers);
        glad_glGenFramebuffers = Some(gl::gen_framebuffers);
        glad_glDeleteFramebuffers = Some(gl::delete_framebuffers);
        glad_glTexImage2D = Some(gl::tex_image_2d);
        glad_glTexImage3D = Some(gl::tex_image_3d);
        glad_glCompressedTexImage2D = Some(gl::compressed_tex_image_2d);
        glad_glCompressedTexImage3D = Some(gl::compressed_tex_image_3d);
        glad_glSamplerParameterfv = Some(gl::sampler_parameterfv);
        glad_glGetIntegerv = Some(gl::get_integer_v);
        glad_glMapBuffer = Some(gl::map_buffer);
        glad_glUnmapBuffer = Some(gl::unmap_buffer);
        glad_glGenVertexArrays = Some(gl::gen_vertex_arrays);
        glad_glDeleteVertexArrays = Some(gl::delete_vertex_arrays);
        glad_glBindVertexArray = Some(gl::bind_vertex_array);
        glad_glVertexAttribPointer = Some(gl::vertex_attrib_pointer);
        glad_glEnableVertexAttribArray = Some(gl::enable_vertex_attrib_array);
        glad_glGenQueries = Some(gl::gen_queries);
        glad_glDeleteQueries = Some(gl::delete_queries);
        glad_glQueryCounter = Some(gl::query_counter);
        glad_glBeginQuery = Some(gl::begin_query);
        glad_glEndQuery = Some(gl::end_query);
        glad_glGetQueryObjectiv = Some(gl::get_query_object_iv);
        glad_glGetQueryObjectui64v = Some(gl::get_query_object_ui64v);
    });
}

/// The part of [`install`] that draws.
///
/// # Safety
/// Nothing else uses the pointers at the same time.
unsafe fn install_drawing() {
    // SAFETY: as the caller promises, and the pointers have these types.
    unsafe {
        glad_glBindRenderbuffer = Some(gl::bind_renderbuffer);
        glad_glRenderbufferStorage = Some(gl::renderbuffer_storage);
        glad_glFramebufferRenderbuffer = Some(gl::framebuffer_renderbuffer);
        glad_glEnable = Some(gl::enable);
        glad_glDisable = Some(gl::disable);
        glad_glCullFace = Some(gl::cull_face);
        glad_glFrontFace = Some(gl::front_face);
        glad_glStencilMask = Some(gl::stencil_mask);
        glad_glColorMask = Some(gl::color_mask);
        glad_glBlendFunc = Some(gl::blend_func);
        glad_glBlendFuncSeparate = Some(gl::blend_func_separate);
        glad_glBlendEquation = Some(gl::blend_equation);
        glad_glDepthFunc = Some(gl::depth_func);
        glad_glStencilFuncSeparate = Some(gl::stencil_func_separate);
        glad_glStencilOpSeparate = Some(gl::stencil_op_separate);
        glad_glViewport = Some(gl::viewport);
        glad_glScissor = Some(gl::scissor);
        glad_glClearColor = Some(gl::clear_color);
        glad_glClearDepth = Some(gl::clear_depth);
        glad_glClearStencil = Some(gl::clear_stencil);
        glad_glClear = Some(gl::clear);
        glad_glDrawElements = Some(gl::draw_elements);
        glad_glDrawArrays = Some(gl::draw_arrays);
        glad_glPushDebugGroupKHR = Some(gl::push_debug_group);
        glad_glPopDebugGroupKHR = Some(gl::pop_debug_group);
        glad_glGenRenderbuffers = Some(gl::gen_renderbuffers);
        glad_glDeleteRenderbuffers = Some(gl::delete_renderbuffers);
    }
}
