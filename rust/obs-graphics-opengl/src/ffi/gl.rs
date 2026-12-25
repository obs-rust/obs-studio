//! OpenGL through the pointers of the `deps/glad` loader, with the checks of
//! `libobs-opengl/gl-helpers.h`, and types that own a GL object and delete it
//! when they are dropped.

use std::ffi::{c_int, c_uint, c_void};
use std::marker::PhantomData;
use std::ptr;

use super::host::{self, LOG_DEBUG, LOG_ERROR};

pub const GL_ARRAY_BUFFER: c_uint = 0x8892;
pub const GL_ELEMENT_ARRAY_BUFFER: c_uint = 0x8893;
pub const GL_STREAM_DRAW: c_uint = 0x88E0;
pub const GL_STATIC_DRAW: c_uint = 0x88E4;
pub const GL_DYNAMIC_DRAW: c_uint = 0x88E8;
pub const GL_UNSIGNED_BYTE: c_uint = 0x1401;
pub const GL_FLOAT: c_uint = 0x1406;
pub const GL_TIME_ELAPSED: c_uint = 0x88BF;
pub const GL_TIMESTAMP: c_uint = 0x8E28;

const GL_NO_ERROR: c_uint = 0;
const GL_TRUE: u8 = 1;
const GL_MAP_WRITE_BIT: c_uint = 0x0002;
const GL_MAP_INVALIDATE_BUFFER_BIT: c_uint = 0x0008;
const GL_QUERY_RESULT: c_uint = 0x8866;
const GL_QUERY_RESULT_AVAILABLE: c_uint = 0x8867;

/// The pointers of `deps/glad/include/glad/glad.h` in use. They are null until
/// `gladLoadGL()` ran.
pub mod glad {
    use std::ffi::{c_int, c_uint, c_void};

    pub type Names = unsafe extern "system" fn(c_int, *mut c_uint);
    pub type ConstNames = unsafe extern "system" fn(c_int, *const c_uint);

    unsafe extern "C" {
        pub static mut glad_glGetError: Option<unsafe extern "system" fn() -> c_uint>;
        pub static mut glad_glGenBuffers: Option<Names>;
        pub static mut glad_glDeleteBuffers: Option<ConstNames>;
        pub static mut glad_glBindBuffer: Option<unsafe extern "system" fn(c_uint, c_uint)>;
        pub static mut glad_glBufferData:
            Option<unsafe extern "system" fn(c_uint, isize, *const c_void, c_uint)>;
        pub static mut glad_glMapBufferRange:
            Option<unsafe extern "system" fn(c_uint, isize, isize, c_uint) -> *mut c_void>;
        pub static mut glad_glUnmapBuffer: Option<unsafe extern "system" fn(c_uint) -> u8>;
        pub static mut glad_glGenVertexArrays: Option<Names>;
        pub static mut glad_glDeleteVertexArrays: Option<ConstNames>;
        pub static mut glad_glBindVertexArray: Option<unsafe extern "system" fn(c_uint)>;
        pub static mut glad_glVertexAttribPointer:
            Option<unsafe extern "system" fn(c_uint, c_int, c_uint, u8, c_int, *const c_void)>;
        pub static mut glad_glEnableVertexAttribArray: Option<unsafe extern "system" fn(c_uint)>;
        pub static mut glad_glGenQueries: Option<Names>;
        pub static mut glad_glDeleteQueries: Option<ConstNames>;
        pub static mut glad_glQueryCounter: Option<unsafe extern "system" fn(c_uint, c_uint)>;
        pub static mut glad_glBeginQuery: Option<unsafe extern "system" fn(c_uint, c_uint)>;
        pub static mut glad_glEndQuery: Option<unsafe extern "system" fn(c_uint)>;
        pub static mut glad_glGetQueryObjectiv:
            Option<unsafe extern "system" fn(c_uint, c_uint, *mut c_int)>;
        pub static mut glad_glGetQueryObjectui64v:
            Option<unsafe extern "system" fn(c_uint, c_uint, *mut u64)>;
    }
}

/// Calls a GL function. Every use is in a method of [`Gl`] or of an object
/// made with one, which is what makes the call valid.
macro_rules! gl {
    ($name:ident($($arg:expr),* $(,)?)) => {{
        // SAFETY: `Gl::current` promises that glad is loaded and that a
        // context is current here. The pointers the caller passes are valid
        // for the call.
        unsafe { (glad::$name.expect(stringify!($name)))($($arg),*) }
    }};
}

/// Proof that GL can be called: glad is loaded and a context is current on
/// this thread. Not `Send`.
#[derive(Clone, Copy)]
pub struct Gl(PhantomData<*const ()>);

impl Gl {
    /// # Safety
    /// `gladLoadGL()` succeeded. Whenever this value, or an object made with
    /// it, is used or dropped, a context that shares objects with the one
    /// current now is current on that thread. libobs promises this by calling
    /// the graphics module only between `gs_enter_context()` and
    /// `gs_leave_context()`.
    pub unsafe fn current() -> Self {
        Self(PhantomData)
    }

    /// `gl_success`: logs the errors in GL's queue, and is false when there
    /// was one. It waits for the driver's thread.
    pub fn success(self, function: &str) -> bool {
        let mut error = gl!(glad_glGetError());
        if error == GL_NO_ERROR {
            return true;
        }
        for attempt in 1.. {
            host::log(
                LOG_ERROR,
                &format!(
                    "{function} failed, glGetError returned {}(0x{error:X})",
                    error_name(error)
                ),
            );
            error = gl!(glad_glGetError());
            // A lost context reports errors for ever.
            if attempt == 8 {
                host::log(LOG_ERROR, "Too many GL errors, moving on");
                break;
            }
            if error == GL_NO_ERROR {
                break;
            }
        }
        false
    }

    /// `gl_success_hot`, for calls made on every draw or frame. Only builds
    /// that check those ask GL for the error (#6561).
    pub fn success_hot(self, function: &str) -> bool {
        !host::check_hot_calls() || self.success(function)
    }

    /// `gl_clear_errors`: drops the errors that unchecked hot calls left, so
    /// that [`Gl::success`] reports only those of the next call.
    pub fn clear_errors(self) {
        if host::check_hot_calls() {
            return;
        }
        for _ in 0..8 {
            let error = gl!(glad_glGetError());
            if error == GL_NO_ERROR {
                break;
            }
            host::log(
                LOG_DEBUG,
                &format!(
                    "stale GL error from an earlier call: {}(0x{error:X})",
                    error_name(error)
                ),
            );
        }
    }

    pub fn bind_buffer(self, target: c_uint, name: c_uint) -> bool {
        gl!(glad_glBindBuffer(target, name));
        self.success_hot("glBindBuffer")
    }

    /// Points attribute `location` of the bound vertex array at the start of
    /// the bound array buffer, tightly packed and normalized.
    pub fn vertex_attrib_pointer(self, location: c_uint, width: c_int, ty: c_uint) -> bool {
        gl!(glad_glVertexAttribPointer(
            location,
            width,
            ty,
            GL_TRUE,
            0,
            ptr::null()
        ));
        self.success_hot("glVertexAttribPointer")
    }

    pub fn enable_vertex_attrib_array(self, location: c_uint) -> bool {
        gl!(glad_glEnableVertexAttribArray(location));
        self.success_hot("glEnableVertexAttribArray")
    }

    /// Ends the running `GL_TIME_ELAPSED` query. Not checked.
    pub fn end_elapsed(self) {
        gl!(glad_glEndQuery(GL_TIME_ELAPSED));
    }
}

fn error_name(error: c_uint) -> &'static str {
    match error {
        0x0500 => "GL_INVALID_ENUM",
        0x0501 => "GL_INVALID_VALUE",
        0x0502 => "GL_INVALID_OPERATION",
        0x0503 => "GL_STACK_OVERFLOW",
        0x0504 => "GL_STACK_UNDERFLOW",
        0x0505 => "GL_OUT_OF_MEMORY",
        0x0506 => "GL_INVALID_FRAMEBUFFER_OPERATION",
        _ => "Unknown",
    }
}

/// Buffer objects that are deleted together.
pub struct Buffers {
    gl: Gl,
    names: Vec<c_uint>,
}

impl Buffers {
    pub fn new(gl: Gl) -> Self {
        Self {
            gl,
            names: Vec::new(),
        }
    }

    pub fn get(&self, index: usize) -> Option<c_uint> {
        self.names.get(index).copied()
    }

    pub fn names(&self) -> &[c_uint] {
        &self.names
    }

    /// `gl_create_buffer`: adds a buffer with a copy of `size` bytes of `data`
    /// (undefined content if null). False if GL reports an error; the buffer
    /// is then still deleted with the others.
    ///
    /// # Safety
    /// `data` is null or valid for reads of `size` bytes.
    pub unsafe fn create(
        &mut self,
        target: c_uint,
        data: *const c_void,
        size: usize,
        usage: c_uint,
    ) -> bool {
        let gl = self.gl;
        let mut name = 0;
        gl.clear_errors();
        gl!(glad_glGenBuffers(1, &raw mut name));
        let generated = gl.success("glGenBuffers");
        if name != 0 {
            self.names.push(name);
        }
        if !generated || !gl.bind_buffer(target, name) {
            return false;
        }
        gl.clear_errors();
        gl!(glad_glBufferData(target, size as isize, data, usage));
        let success = gl.success("glBufferData");
        gl.bind_buffer(target, 0);
        success
    }
}

impl Drop for Buffers {
    fn drop(&mut self) {
        if !self.names.is_empty() {
            gl!(glad_glDeleteBuffers(
                self.names.len() as c_int,
                self.names.as_ptr()
            ));
            self.gl.success("glDeleteBuffers");
        }
    }
}

/// `update_buffer`: replaces the first `size` bytes of buffer `name`.
///
/// # Safety
/// `data` is valid for reads of `size` bytes.
pub unsafe fn update_buffer(
    gl: Gl,
    target: c_uint,
    name: c_uint,
    data: *const c_void,
    size: usize,
) -> bool {
    if !gl.bind_buffer(target, name) {
        return false;
    }
    gl.clear_errors();
    // Faster than glMapBuffer, which keeps the old content.
    let mapped = gl!(glad_glMapBufferRange(
        target,
        0,
        size as isize,
        GL_MAP_WRITE_BIT | GL_MAP_INVALIDATE_BUFFER_BIT,
    ));
    let success = gl.success("glMapBufferRange");
    if success && !mapped.is_null() {
        // SAFETY: GL mapped `size` bytes for writing, and the caller promises
        // as many to read. A mapping does not overlap other memory.
        unsafe { ptr::copy_nonoverlapping(data.cast::<u8>(), mapped.cast::<u8>(), size) };
        gl!(glad_glUnmapBuffer(target));
    }
    gl.bind_buffer(target, 0);
    success
}

/// A vertex array object, once [`VertexArray::generate`] made it.
pub struct VertexArray {
    gl: Gl,
    name: c_uint,
}

impl VertexArray {
    pub fn new(gl: Gl) -> Self {
        Self { gl, name: 0 }
    }

    /// Call it once. False if GL reports an error.
    pub fn generate(&mut self) -> bool {
        self.gl.clear_errors();
        gl!(glad_glGenVertexArrays(1, &raw mut self.name));
        self.gl.success("glGenVertexArrays")
    }

    pub fn bind(&self) -> bool {
        gl!(glad_glBindVertexArray(self.name));
        self.gl.success_hot("glBindVertexArray")
    }
}

impl Drop for VertexArray {
    fn drop(&mut self) {
        if self.name != 0 {
            gl!(glad_glDeleteVertexArrays(1, &raw const self.name));
            self.gl.success("glDeleteVertexArrays");
        }
    }
}

/// Query objects that are deleted together.
pub struct Queries {
    gl: Gl,
    names: Vec<c_uint>,
}

impl Queries {
    pub fn new(gl: Gl) -> Self {
        Self {
            gl,
            names: Vec::new(),
        }
    }

    pub fn count(&self) -> usize {
        self.names.len()
    }

    /// Adds `count` queries, or none if GL reports an error.
    pub fn generate(&mut self, count: usize) -> bool {
        let mut new = Self {
            gl: self.gl,
            names: vec![0; count],
        };
        self.gl.clear_errors();
        gl!(glad_glGenQueries(count as c_int, new.names.as_mut_ptr()));
        let success = self.gl.success("glGenQueries");
        if success {
            self.names.append(&mut new.names);
        } else {
            // An error of an earlier call does not keep GL from making them.
            new.names.retain(|&name| name != 0);
        }
        success
    }

    /// Starts measuring the time until [`Gl::end_elapsed`].
    pub fn begin_elapsed(&self, index: usize) -> bool {
        gl!(glad_glBeginQuery(GL_TIME_ELAPSED, self.names[index]));
        self.gl.success_hot("glBeginQuery")
    }

    /// Records the time at which the GPU gets here.
    pub fn record_timestamp(&self, index: usize) {
        gl!(glad_glQueryCounter(self.names[index], GL_TIMESTAMP));
        self.gl.success_hot("glQueryCounter");
    }

    /// If [`Queries::result`] would return at once.
    pub fn available(&self, index: usize) -> bool {
        let mut available: c_int = 0;
        gl!(glad_glGetQueryObjectiv(
            self.names[index],
            GL_QUERY_RESULT_AVAILABLE,
            &raw mut available
        ));
        self.gl.success("glGetQueryObjectiv");
        available != 0
    }

    /// The result in nanoseconds, and if GL reported no error. Waits for it.
    pub fn result(&self, index: usize) -> (u64, bool) {
        let mut value = 0;
        gl!(glad_glGetQueryObjectui64v(
            self.names[index],
            GL_QUERY_RESULT,
            &raw mut value
        ));
        let success = self.gl.success("glGetQueryObjectui64v");
        (value, success)
    }
}

impl Drop for Queries {
    fn drop(&mut self) {
        if !self.names.is_empty() {
            gl!(glad_glDeleteQueries(
                self.names.len() as c_int,
                self.names.as_ptr()
            ));
            self.gl.success("glDeleteQueries");
        }
    }
}
