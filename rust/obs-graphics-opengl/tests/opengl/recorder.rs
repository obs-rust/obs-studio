//! A fake OpenGL that writes down every call, for comparing the port with the
//! C: the same steps must make the same calls with the same data, in the same
//! order, and log the same. Any one call can be made to fail.
//!
//! The functions go into the pointers of the glad loader, which both sides
//! call GL through. To record another function, add it to [`install`].

use core::ffi::{CStr, c_char, c_int, c_uint, c_void};
use core::fmt::Debug;
use std::cell::RefCell;
use std::collections::{BTreeSet, VecDeque};
use std::sync::Once;

use obs_c_oracle::{gl_buffers, gl_textures};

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
    FAKE.with_borrow_mut(run)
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
    let args: Vec<_> = args.iter().map(|arg| format!("{arg:?}")).collect();
    with(|fake| {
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
    })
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

/// Takes the objects that the C forgets to delete out of the port's trace.
/// `create_buffers()` loses the name of a texture coordinate buffer when GL
/// has no memory for its content. `timer_chain_next()` loses a query when a
/// checked build finds an error of the `glEndQuery` before it. `get_fbo()`
/// loses the framebuffer for the size before.
fn without(mut trace: Vec<String>, leaked: &BTreeSet<(&'static str, u32)>) -> Vec<String> {
    for (kind, name) in leaked {
        let function = match *kind {
            "buffer" => "glDeleteBuffers",
            "query" => "glDeleteQueries",
            "framebuffer" => "glDeleteFramebuffers",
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

    use super::{Bytes, c_int, c_uint, c_void, call, delete, generate, image_bytes, with};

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
        ] {
            set_log(Some(c_log));
        }
        glad_glGetError = Some(gl::get_error);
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
