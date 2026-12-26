//! OpenGL through the pointers of the `deps/glad` loader, with the checks of
//! `libobs-opengl/gl-helpers.h`, and types that own a GL object and delete it
//! when they are dropped.

use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::marker::PhantomData;
use std::ptr;

use super::host::{self, LOG_DEBUG, LOG_ERROR};

pub const GL_ARRAY_BUFFER: c_uint = 0x8892;
pub const GL_ELEMENT_ARRAY_BUFFER: c_uint = 0x8893;
pub const GL_PIXEL_PACK_BUFFER: c_uint = 0x88EB;
pub const GL_PIXEL_UNPACK_BUFFER: c_uint = 0x88EC;
pub const GL_TEXTURE_2D: c_uint = 0x0DE1;
pub const GL_TEXTURE_3D: c_uint = 0x806F;
pub const GL_TEXTURE_CUBE_MAP: c_uint = 0x8513;
pub const GL_CLAMP_TO_BORDER: c_int = 0x812D;
pub const GL_READ_ONLY: c_uint = 0x88B8;
pub const GL_WRITE_ONLY: c_uint = 0x88B9;
pub const GL_DYNAMIC_READ: c_uint = 0x88E9;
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
const GL_READ_FRAMEBUFFER: c_uint = 0x8CA8;
const GL_READ_FRAMEBUFFER_BINDING: c_uint = 0x8CAA;
const GL_COLOR_ATTACHMENT0: c_uint = 0x8CE0;
const GL_TEXTURE_MAX_LEVEL: c_uint = 0x813D;
const GL_TEXTURE_BORDER_COLOR: c_uint = 0x1004;
const GL_TEXTURE_MAX_ANISOTROPY_EXT: c_uint = 0x84FE;
const GL_MAX_TEXTURE_MAX_ANISOTROPY_EXT: c_uint = 0x84FF;
const GL_QUERY_RESULT: c_uint = 0x8866;
const GL_QUERY_RESULT_AVAILABLE: c_uint = 0x8867;

/// The pointers of `deps/glad/include/glad/glad.h` in use. They are null until
/// `gladLoadGL()` ran.
pub mod glad {
    use std::ffi::{c_char, c_int, c_uint, c_void};

    pub type Names = unsafe extern "system" fn(c_int, *mut c_uint);
    pub type CopyImage = unsafe extern "system" fn(
        c_uint,
        c_uint,
        c_int,
        c_int,
        c_int,
        c_int,
        c_uint,
        c_uint,
        c_int,
        c_int,
        c_int,
        c_int,
        c_int,
        c_int,
        c_int,
    );
    pub type GetParameter = unsafe extern "system" fn(c_uint, c_uint, *mut c_int);
    pub type GetInfoLog = unsafe extern "system" fn(c_uint, c_int, *mut c_int, *mut c_char);
    pub type GetLocation = unsafe extern "system" fn(c_uint, *const c_char) -> c_int;
    pub type SetUniform = unsafe extern "system" fn(c_int, c_int, *const c_void);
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
        pub static mut GLAD_GL_EXT_texture_filter_anisotropic: c_int;
        pub static mut glad_glGetIntegerv: Option<unsafe extern "system" fn(c_uint, *mut c_int)>;
        pub static mut glad_glMapBuffer:
            Option<unsafe extern "system" fn(c_uint, c_uint) -> *mut c_void>;
        pub static mut glad_glGenTextures: Option<Names>;
        pub static mut glad_glDeleteTextures: Option<ConstNames>;
        pub static mut glad_glBindTexture: Option<unsafe extern "system" fn(c_uint, c_uint)>;
        pub static mut glad_glTexParameteri:
            Option<unsafe extern "system" fn(c_uint, c_uint, c_int)>;
        pub static mut glad_glTexImage2D: Option<
            unsafe extern "system" fn(
                c_uint,
                c_int,
                c_int,
                c_int,
                c_int,
                c_int,
                c_uint,
                c_uint,
                *const c_void,
            ),
        >;
        pub static mut glad_glCompressedTexImage2D: Option<
            unsafe extern "system" fn(
                c_uint,
                c_int,
                c_uint,
                c_int,
                c_int,
                c_int,
                c_int,
                *const c_void,
            ),
        >;
        pub static mut glad_glTexSubImage2D: Option<
            unsafe extern "system" fn(
                c_uint,
                c_int,
                c_int,
                c_int,
                c_int,
                c_int,
                c_uint,
                c_uint,
                *const c_void,
            ),
        >;
        pub static mut glad_glCompressedTexSubImage2D: Option<
            unsafe extern "system" fn(
                c_uint,
                c_int,
                c_int,
                c_int,
                c_int,
                c_int,
                c_uint,
                c_int,
                *const c_void,
            ),
        >;
        pub static mut glad_glTexImage3D: Option<
            unsafe extern "system" fn(
                c_uint,
                c_int,
                c_int,
                c_int,
                c_int,
                c_int,
                c_int,
                c_uint,
                c_uint,
                *const c_void,
            ),
        >;
        pub static mut glad_glCompressedTexImage3D: Option<
            unsafe extern "system" fn(
                c_uint,
                c_int,
                c_uint,
                c_int,
                c_int,
                c_int,
                c_int,
                c_int,
                *const c_void,
            ),
        >;
        pub static mut glad_glGetTexImage:
            Option<unsafe extern "system" fn(c_uint, c_int, c_uint, c_uint, *mut c_void)>;
        pub static mut glad_glReadPixels: Option<
            unsafe extern "system" fn(c_int, c_int, c_int, c_int, c_uint, c_uint, *mut c_void),
        >;
        pub static mut glad_glActiveTexture: Option<unsafe extern "system" fn(c_uint)>;
        pub static mut glad_glBindSampler: Option<unsafe extern "system" fn(c_uint, c_uint)>;
        pub static mut glad_glGenSamplers: Option<Names>;
        pub static mut glad_glDeleteSamplers: Option<ConstNames>;
        pub static mut glad_glSamplerParameteri:
            Option<unsafe extern "system" fn(c_uint, c_uint, c_int)>;
        pub static mut glad_glSamplerParameterfv:
            Option<unsafe extern "system" fn(c_uint, c_uint, *const f32)>;
        pub static mut glad_glCopyImageSubData: Option<CopyImage>;
        pub static mut glad_glCopyImageSubDataNV: Option<CopyImage>;
        pub static mut glad_glGenFramebuffers: Option<Names>;
        pub static mut glad_glDeleteFramebuffers: Option<ConstNames>;
        pub static mut glad_glBindFramebuffer: Option<unsafe extern "system" fn(c_uint, c_uint)>;
        pub static mut glad_glFramebufferTexture2D:
            Option<unsafe extern "system" fn(c_uint, c_uint, c_uint, c_uint, c_int)>;
        pub static mut glad_glReadBuffer: Option<unsafe extern "system" fn(c_uint)>;
        pub static mut glad_glCopyTexSubImage2D: Option<
            unsafe extern "system" fn(c_uint, c_int, c_int, c_int, c_int, c_int, c_int, c_int),
        >;
        pub static mut glad_glCreateShader: Option<unsafe extern "system" fn(c_uint) -> c_uint>;
        pub static mut glad_glDeleteShader: Option<unsafe extern "system" fn(c_uint)>;
        pub static mut glad_glShaderSource:
            Option<unsafe extern "system" fn(c_uint, c_int, *const *const c_char, *const c_int)>;
        pub static mut glad_glCompileShader: Option<unsafe extern "system" fn(c_uint)>;
        pub static mut glad_glGetShaderiv: Option<GetParameter>;
        pub static mut glad_glGetShaderInfoLog: Option<GetInfoLog>;
        pub static mut glad_glCreateProgram: Option<unsafe extern "system" fn() -> c_uint>;
        pub static mut glad_glDeleteProgram: Option<unsafe extern "system" fn(c_uint)>;
        pub static mut glad_glAttachShader: Option<unsafe extern "system" fn(c_uint, c_uint)>;
        pub static mut glad_glDetachShader: Option<unsafe extern "system" fn(c_uint, c_uint)>;
        pub static mut glad_glLinkProgram: Option<unsafe extern "system" fn(c_uint)>;
        pub static mut glad_glGetProgramiv: Option<GetParameter>;
        pub static mut glad_glGetProgramInfoLog: Option<GetInfoLog>;
        pub static mut glad_glGetAttribLocation: Option<GetLocation>;
        pub static mut glad_glGetUniformLocation: Option<GetLocation>;
        pub static mut glad_glUseProgram: Option<unsafe extern "system" fn(c_uint)>;
        pub static mut glad_glUniform1i: Option<unsafe extern "system" fn(c_int, c_int)>;
        // `const GLint *` or `const GLfloat *`.
        pub static mut glad_glUniform1iv: Option<SetUniform>;
        pub static mut glad_glUniform2iv: Option<SetUniform>;
        pub static mut glad_glUniform3iv: Option<SetUniform>;
        pub static mut glad_glUniform4iv: Option<SetUniform>;
        pub static mut glad_glUniform1fv: Option<SetUniform>;
        pub static mut glad_glUniform2fv: Option<SetUniform>;
        pub static mut glad_glUniform3fv: Option<SetUniform>;
        pub static mut glad_glUniform4fv: Option<SetUniform>;
        pub static mut glad_glUniformMatrix4fv:
            Option<unsafe extern "system" fn(c_int, c_int, u8, *const c_void)>;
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
        pub static mut glad_glGenRenderbuffers: Option<Names>;
        pub static mut glad_glDeleteRenderbuffers: Option<ConstNames>;
        pub static mut glad_glBindRenderbuffer: Option<unsafe extern "system" fn(c_uint, c_uint)>;
        pub static mut glad_glRenderbufferStorage:
            Option<unsafe extern "system" fn(c_uint, c_uint, c_int, c_int)>;
        pub static mut glad_glFramebufferRenderbuffer:
            Option<unsafe extern "system" fn(c_uint, c_uint, c_uint, c_uint)>;
        pub static mut glad_glEnable: Option<unsafe extern "system" fn(c_uint)>;
        pub static mut glad_glDisable: Option<unsafe extern "system" fn(c_uint)>;
        pub static mut glad_glCullFace: Option<unsafe extern "system" fn(c_uint)>;
        pub static mut glad_glFrontFace: Option<unsafe extern "system" fn(c_uint)>;
        pub static mut glad_glStencilMask: Option<unsafe extern "system" fn(c_uint)>;
        pub static mut glad_glColorMask: Option<unsafe extern "system" fn(u8, u8, u8, u8)>;
        pub static mut glad_glBlendFunc: Option<unsafe extern "system" fn(c_uint, c_uint)>;
        pub static mut glad_glBlendFuncSeparate:
            Option<unsafe extern "system" fn(c_uint, c_uint, c_uint, c_uint)>;
        pub static mut glad_glBlendEquation: Option<unsafe extern "system" fn(c_uint)>;
        pub static mut glad_glDepthFunc: Option<unsafe extern "system" fn(c_uint)>;
        pub static mut glad_glStencilFuncSeparate:
            Option<unsafe extern "system" fn(c_uint, c_uint, c_int, c_uint)>;
        pub static mut glad_glStencilOpSeparate:
            Option<unsafe extern "system" fn(c_uint, c_uint, c_uint, c_uint)>;
        pub static mut glad_glViewport:
            Option<unsafe extern "system" fn(c_int, c_int, c_int, c_int)>;
        pub static mut glad_glScissor:
            Option<unsafe extern "system" fn(c_int, c_int, c_int, c_int)>;
        pub static mut glad_glClearColor: Option<unsafe extern "system" fn(f32, f32, f32, f32)>;
        pub static mut glad_glClearDepth: Option<unsafe extern "system" fn(f64)>;
        pub static mut glad_glClearStencil: Option<unsafe extern "system" fn(c_int)>;
        pub static mut glad_glClear: Option<unsafe extern "system" fn(c_uint)>;
        pub static mut glad_glDrawElements:
            Option<unsafe extern "system" fn(c_uint, c_int, c_uint, *const c_void)>;
        pub static mut glad_glDrawArrays: Option<unsafe extern "system" fn(c_uint, c_int, c_int)>;
        pub static mut glad_glPushDebugGroupKHR:
            Option<unsafe extern "system" fn(c_uint, c_uint, c_int, *const c_char)>;
        pub static mut glad_glPopDebugGroupKHR: Option<unsafe extern "system" fn()>;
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

/// What a uniform holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Uniform {
    /// 1 to 4 of them.
    Ints(usize),
    Floats(usize),
    /// 4 rows of 4 floats.
    Matrix,
}

impl Uniform {
    pub fn size(self) -> usize {
        match self {
            Self::Ints(count) | Self::Floats(count) => count * 4,
            Self::Matrix => 64,
        }
    }
}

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

    /// `glMapBuffer`. `None` if it fails, which is logged.
    pub fn map_buffer(self, target: c_uint, access: c_uint) -> Option<*mut c_void> {
        self.clear_errors();
        let mapped = gl!(glad_glMapBuffer(target, access));
        (self.success("glMapBuffer") && !mapped.is_null()).then_some(mapped)
    }

    /// Maps the first `size` bytes for writing and drops their old content,
    /// which is faster than to keep it.
    pub fn map_buffer_to_replace(self, target: c_uint, size: usize) -> Option<*mut c_void> {
        self.clear_errors();
        let mapped = gl!(glad_glMapBufferRange(
            target,
            0,
            size as isize,
            GL_MAP_WRITE_BIT | GL_MAP_INVALIDATE_BUFFER_BIT,
        ));
        (self.success("glMapBufferRange") && !mapped.is_null()).then_some(mapped)
    }

    pub fn unmap_buffer(self, target: c_uint) -> bool {
        gl!(glad_glUnmapBuffer(target));
        self.success_hot("glUnmapBuffer")
    }

    pub fn bind_texture(self, target: c_uint, name: c_uint) -> bool {
        gl!(glad_glBindTexture(target, name));
        self.success_hot("glBindTexture")
    }

    /// The unit that [`Gl::bind_texture`] works on.
    pub fn active_texture(self, unit: usize) -> bool {
        const GL_TEXTURE0: c_uint = 0x84C0;
        gl!(glad_glActiveTexture(GL_TEXTURE0 + unit as c_uint));
        self.success_hot("glActiveTexture")
    }

    pub fn bind_sampler(self, unit: usize, name: c_uint) -> bool {
        gl!(glad_glBindSampler(unit as c_uint, name));
        self.success_hot("glBindSampler")
    }

    /// `gl_tex_param_i`, of the bound texture.
    pub fn set_texture_parameter(self, target: c_uint, parameter: c_uint, value: c_int) -> bool {
        gl!(glad_glTexParameteri(target, parameter, value));
        self.success_hot("glTexParameteri")
    }

    /// Of the bound texture: the last level it has.
    pub fn set_texture_max_level(self, target: c_uint, level: c_int) -> bool {
        gl!(glad_glTexParameteri(target, GL_TEXTURE_MAX_LEVEL, level));
        self.success_hot("glTexParameteri")
    }

    /// Makes one level of the bound texture, with a copy of `data`, or with
    /// undefined content if that is null.
    ///
    /// # Safety
    /// `data` is null or as large as the image.
    pub unsafe fn define_image(self, image: &Image, data: *const c_void) -> bool {
        let &Image {
            target,
            level,
            internal_format,
            format,
            ty,
            width,
            height,
            ..
        } = image;
        let internal = internal_format as c_int;
        self.clear_errors();
        let function = match (image.depth, image.compressed_size) {
            (None, None) => {
                gl!(glad_glTexImage2D(
                    target, level, internal, width, height, 0, format, ty, data
                ));
                "glTexImage2D"
            }
            (None, Some(size)) => {
                gl!(glad_glCompressedTexImage2D(
                    target,
                    level,
                    internal_format,
                    width,
                    height,
                    0,
                    size,
                    data
                ));
                "glCompressedTexImage2D"
            }
            (Some(depth), None) => {
                gl!(glad_glTexImage3D(
                    target, level, internal, width, height, depth, 0, format, ty, data
                ));
                "glTexImage3D"
            }
            (Some(depth), Some(size)) => {
                gl!(glad_glCompressedTexImage3D(
                    target,
                    level,
                    internal_format,
                    width,
                    height,
                    depth,
                    0,
                    size,
                    data
                ));
                "glCompressedTexImage3D"
            }
        };
        self.success(function)
    }

    /// Replaces the content of a 2D image from the bound unpack buffer.
    pub fn replace_image_from_buffer(self, image: &Image) -> bool {
        let &Image {
            target,
            level,
            internal_format,
            format,
            ty,
            width,
            height,
            ..
        } = image;
        let start = ptr::null();
        if let Some(size) = image.compressed_size {
            // glTexSubImage2D cannot fill compressed storage.
            gl!(glad_glCompressedTexSubImage2D(
                target,
                level,
                0,
                0,
                width,
                height,
                internal_format,
                size,
                start
            ));
            self.success_hot("glCompressedTexSubImage2D")
        } else {
            gl!(glad_glTexSubImage2D(
                target, level, 0, 0, width, height, format, ty, start
            ));
            self.success_hot("glTexSubImage2D")
        }
    }

    /// Copies the bound 2D texture to the start of the bound pack buffer.
    pub fn read_texture_to_buffer(self, format: c_uint, ty: c_uint) -> bool {
        gl!(glad_glGetTexImage(
            GL_TEXTURE_2D,
            0,
            format,
            ty,
            ptr::null_mut()
        ));
        self.success("glGetTexImage")
    }

    /// Copies from the read framebuffer to the start of the bound pack buffer.
    pub fn read_pixels_to_buffer(
        self,
        width: u32,
        height: u32,
        format: c_uint,
        ty: c_uint,
    ) -> bool {
        self.clear_errors();
        gl!(glad_glReadPixels(
            0,
            0,
            width as c_int,
            height as c_int,
            format,
            ty,
            ptr::null_mut()
        ));
        self.success("glReadPixels")
    }

    pub fn has_anisotropy(self) -> bool {
        // SAFETY: glad writes it once, before `Gl::current` can be called.
        unsafe { glad::GLAD_GL_EXT_texture_filter_anisotropic != 0 }
    }

    /// `None` without the extension.
    pub fn max_anisotropy(self) -> Option<c_int> {
        self.has_anisotropy().then(|| {
            let mut most = 1;
            gl!(glad_glGetIntegerv(
                GL_MAX_TEXTURE_MAX_ANISOTROPY_EXT,
                &raw mut most
            ));
            self.success("glGetIntegerv(GL_MAX_TEXTURE_MAX_ANISOTROPY_EXT)");
            most
        })
    }

    /// Copies between textures, given as target and name, with
    /// `glCopyImageSubData`.
    pub fn copy_image(
        self,
        source: (c_uint, c_uint),
        from: (u32, u32),
        destination: (c_uint, c_uint),
        to: (u32, u32),
        size: (u32, u32),
    ) -> bool {
        self.clear_errors();
        gl!(glad_glCopyImageSubData(
            source.1,
            source.0,
            0,
            from.0 as c_int,
            from.1 as c_int,
            0,
            destination.1,
            destination.0,
            0,
            to.0 as c_int,
            to.1 as c_int,
            0,
            size.0 as c_int,
            size.1 as c_int,
            1,
        ));
        self.success("glCopyImageSubData")
    }

    /// [`Gl::copy_image`] with `glCopyImageSubDataNV`.
    pub fn copy_image_nv(
        self,
        source: (c_uint, c_uint),
        from: (u32, u32),
        destination: (c_uint, c_uint),
        to: (u32, u32),
        size: (u32, u32),
    ) -> bool {
        self.clear_errors();
        gl!(glad_glCopyImageSubDataNV(
            source.1,
            source.0,
            0,
            from.0 as c_int,
            from.1 as c_int,
            0,
            destination.1,
            destination.0,
            0,
            to.0 as c_int,
            to.1 as c_int,
            0,
            size.0 as c_int,
            size.1 as c_int,
            1,
        ));
        self.success("glCopyImageSubDataNV")
    }

    pub fn read_framebuffer_binding(self) -> Option<c_uint> {
        let mut name = 0;
        gl!(glad_glGetIntegerv(
            GL_READ_FRAMEBUFFER_BINDING,
            &raw mut name
        ));
        self.success("glGetIntegerv").then_some(name as c_uint)
    }

    pub fn bind_read_framebuffer(self, name: c_uint) -> bool {
        gl!(glad_glBindFramebuffer(GL_READ_FRAMEBUFFER, name));
        self.success_hot("glBindFramebuffer")
    }

    /// Makes the texture the color image of the bound read framebuffer.
    pub fn attach_to_read_framebuffer(self, target: c_uint, name: c_uint) -> bool {
        self.clear_errors();
        gl!(glad_glFramebufferTexture2D(
            GL_READ_FRAMEBUFFER,
            GL_COLOR_ATTACHMENT0,
            target,
            name,
            0
        ));
        self.success("glFrameBufferTexture2D")
    }

    pub fn read_first_attachment(self) -> bool {
        self.clear_errors();
        gl!(glad_glReadBuffer(GL_COLOR_ATTACHMENT0));
        self.success("glReadBuffer")
    }

    /// Copies from the read framebuffer into the bound texture.
    pub fn copy_to_texture(
        self,
        target: c_uint,
        to: (u32, u32),
        from: (u32, u32),
        size: (u32, u32),
    ) -> bool {
        self.clear_errors();
        gl!(glad_glCopyTexSubImage2D(
            target,
            0,
            to.0 as c_int,
            to.1 as c_int,
            from.0 as c_int,
            from.1 as c_int,
            size.0 as c_int,
            size.1 as c_int,
        ));
        self.success("glCopyTexSubImage2D")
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

    /// Of the program in use.
    pub fn set_uniform_int(self, location: c_int, value: c_int) -> bool {
        gl!(glad_glUniform1i(location, value));
        self.success_hot("glUniform1i")
    }

    /// Of the program in use. `value` has the size of the uniform.
    pub fn set_uniform(self, location: c_int, uniform: Uniform, value: &[u8]) -> bool {
        assert_eq!(value.len(), uniform.size());
        // The C passes its byte array too. GL copies the value.
        let data = value.as_ptr().cast::<c_void>();
        macro_rules! set {
            ($name:ident, $label:literal) => {{
                gl!($name(location, 1, data));
                $label
            }};
        }
        let label = match uniform {
            Uniform::Ints(1) => set!(glad_glUniform1iv, "glUniform1iv"),
            Uniform::Ints(2) => set!(glad_glUniform2iv, "glUniform2iv"),
            Uniform::Ints(3) => set!(glad_glUniform3iv, "glUniform3iv"),
            Uniform::Ints(_) => set!(glad_glUniform4iv, "glUniform4iv"),
            Uniform::Floats(1) => set!(glad_glUniform1fv, "glUniform1fv"),
            Uniform::Floats(2) => set!(glad_glUniform2fv, "glUniform2fv"),
            Uniform::Floats(3) => set!(glad_glUniform3fv, "glUniform3fv"),
            Uniform::Floats(_) => set!(glad_glUniform4fv, "glUniform4fv"),
            Uniform::Matrix => {
                gl!(glad_glUniformMatrix4fv(location, 1, 0, data));
                "glUniformMatrix4fv"
            }
        };
        self.success_hot(label)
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

/// One level of a texture, or of a face of a cube.
pub struct Image {
    pub target: c_uint,
    pub level: c_int,
    pub internal_format: c_uint,
    pub format: c_uint,
    pub ty: c_uint,
    pub width: c_int,
    pub height: c_int,
    /// `None` for a 2D image.
    pub depth: Option<c_int>,
    /// The bytes of the image, if the format is compressed.
    pub compressed_size: Option<c_int>,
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
        // SAFETY: as the caller promises.
        unsafe { self.create_checked(target, data, size, usage, false) }
    }

    /// `check_unbind`: also false if the buffer cannot be unbound.
    ///
    /// # Safety
    /// See [`Buffers::create`].
    unsafe fn create_checked(
        &mut self,
        target: c_uint,
        data: *const c_void,
        size: usize,
        usage: c_uint,
        check_unbind: bool,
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
        let unbound = gl.bind_buffer(target, 0);
        success && (unbound || !check_unbind)
    }
}

impl Buffers {
    /// Adds a buffer of `size` bytes with undefined content. False if GL
    /// reports an error; the buffer is then still deleted with the others.
    pub fn reserve(&mut self, target: c_uint, size: usize, usage: c_uint) -> bool {
        // SAFETY: null is allowed.
        unsafe { self.create_checked(target, ptr::null(), size, usage, true) }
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

/// A texture object, once [`TextureName::generate`] made it.
pub struct TextureName {
    gl: Gl,
    name: c_uint,
}

impl TextureName {
    pub fn new(gl: Gl) -> Self {
        Self { gl, name: 0 }
    }

    /// Call it once. False if GL reports an error.
    pub fn generate(&mut self) -> bool {
        self.gl.clear_errors();
        gl!(glad_glGenTextures(1, &raw mut self.name));
        self.gl.success("glGenTextures")
    }

    pub fn get(&self) -> c_uint {
        self.name
    }

    pub fn address(&self) -> *const c_uint {
        &raw const self.name
    }
}

impl Drop for TextureName {
    fn drop(&mut self) {
        if self.name != 0 {
            gl!(glad_glDeleteTextures(1, &raw const self.name));
            self.gl.success("glDeleteTextures");
        }
    }
}

/// A sampler object.
pub struct SamplerName {
    gl: Gl,
    name: c_uint,
}

impl SamplerName {
    pub fn generate(gl: Gl) -> Option<Self> {
        let mut sampler = Self { gl, name: 0 };
        gl.clear_errors();
        gl!(glad_glGenSamplers(1, &raw mut sampler.name));
        (gl.success("glGenSamplers") && sampler.name != 0).then_some(sampler)
    }

    pub fn name(&self) -> c_uint {
        self.name
    }

    /// An error is logged with the label.
    pub fn set(&self, parameter: c_uint, value: c_int, label: &str) {
        gl!(glad_glSamplerParameteri(self.name, parameter, value));
        self.gl.success(&format!("glSamplerParameteri ({label})"));
    }

    pub fn set_border_color(&self, color: &[f32; 4]) {
        gl!(glad_glSamplerParameterfv(
            self.name,
            GL_TEXTURE_BORDER_COLOR,
            color.as_ptr()
        ));
        self.gl.success("glSamplerParameterfv (BORDER_COLOR)");
    }

    pub fn set_anisotropy(&self, value: c_int) {
        self.set(GL_TEXTURE_MAX_ANISOTROPY_EXT, value, "MAX_ANISOTROPY");
    }
}

impl Drop for SamplerName {
    fn drop(&mut self) {
        if self.name != 0 {
            gl!(glad_glDeleteSamplers(1, &raw const self.name));
            self.gl.success("glDeleteSamplers");
        }
    }
}

/// A framebuffer object.
pub struct Framebuffer {
    gl: Gl,
    name: c_uint,
}

impl Framebuffer {
    pub fn generate(gl: Gl) -> Option<Self> {
        let mut framebuffer = Self { gl, name: 0 };
        gl.clear_errors();
        gl!(glad_glGenFramebuffers(1, &raw mut framebuffer.name));
        gl.success("glGenFramebuffers").then_some(framebuffer)
    }

    pub fn name(&self) -> c_uint {
        self.name
    }
}

impl Drop for Framebuffer {
    fn drop(&mut self) {
        if self.name != 0 {
            gl!(glad_glDeleteFramebuffers(1, &raw const self.name));
            self.gl.success("glDeleteFramebuffers");
        }
    }
}

const GL_COMPILE_STATUS: c_uint = 0x8B81;
const GL_LINK_STATUS: c_uint = 0x8B82;
const GL_INFO_LOG_LENGTH: c_uint = 0x8B84;

/// The text that `read` puts into a buffer of `length` bytes.
fn info_log(length: c_int, read: impl FnOnce(*mut c_char, *mut c_int)) -> CString {
    // One more than GL asks for, so that there is always a NUL at the end.
    let mut text = vec![0_u8; usize::try_from(length).unwrap_or(0) + 1];
    let mut written = 0;
    read(text.as_mut_ptr().cast(), &raw mut written);
    let end = text.iter().position(|&byte| byte == 0).unwrap_or(0);
    text.truncate(end);
    CString::new(text).unwrap_or_default()
}

/// A shader object.
pub struct ShaderName {
    gl: Gl,
    name: c_uint,
}

impl ShaderName {
    /// `gl_shader_init`. `None`, which is logged, if GL does not compile it.
    /// `messages` gets what the compiler said, if anything.
    pub fn compile(
        gl: Gl,
        pixel: bool,
        glsl: &CStr,
        messages: impl FnOnce(CString),
    ) -> Option<Self> {
        const GL_FRAGMENT_SHADER: c_uint = 0x8B30;
        const GL_VERTEX_SHADER: c_uint = 0x8B31;
        gl.clear_errors();
        let shader = Self {
            gl,
            name: gl!(glad_glCreateShader(if pixel {
                GL_FRAGMENT_SHADER
            } else {
                GL_VERTEX_SHADER
            })),
        };
        if !gl.success("glCreateShader") || shader.name == 0 {
            return None;
        }
        gl.clear_errors();
        let text = glsl.as_ptr();
        gl!(glad_glShaderSource(
            shader.name,
            1,
            &raw const text,
            ptr::null()
        ));
        if !gl.success("glShaderSource") {
            return None;
        }
        gl.clear_errors();
        gl!(glad_glCompileShader(shader.name));
        if !gl.success("glCompileShader") {
            return None;
        }
        let compiled = shader.parameter(GL_COMPILE_STATUS) != 0;
        if !gl.success("glGetShaderiv") {
            return None;
        }
        if !compiled {
            let length = shader.parameter(GL_INFO_LOG_LENGTH);
            let log = shader.info_log(length);
            host::log(
                LOG_ERROR,
                &format!("Error compiling shader:\n{}\n", log.to_string_lossy()),
            );
        }
        // `gl_get_shader_info`, with the name of another function, as in C.
        let length = shader.parameter(GL_INFO_LOG_LENGTH);
        if gl.success("glGetProgramiv") && length != 0 {
            let log = shader.info_log(length);
            gl.success("glGetShaderInfoLog");
            messages(log);
        }
        compiled.then_some(shader)
    }

    fn parameter(&self, parameter: c_uint) -> c_int {
        let mut value = 0;
        gl!(glad_glGetShaderiv(self.name, parameter, &raw mut value));
        value
    }

    fn info_log(&self, length: c_int) -> CString {
        info_log(length, |text, written| {
            gl!(glad_glGetShaderInfoLog(self.name, length, written, text));
        })
    }
}

impl Drop for ShaderName {
    fn drop(&mut self) {
        if self.name != 0 {
            gl!(glad_glDeleteShader(self.name));
            self.gl.success("glDeleteShader");
        }
    }
}

/// A program object.
pub struct ProgramName {
    gl: Gl,
    name: c_uint,
}

impl ProgramName {
    /// The first part of `gs_program_create`. `None` if GL reports an error,
    /// or does not link the shaders, for which `messages` gets the reason. The
    /// shaders stay attached until [`ProgramName::detach`].
    pub fn link(
        gl: Gl,
        vertex: &ShaderName,
        pixel: &ShaderName,
        messages: impl FnOnce(CString),
    ) -> Option<Self> {
        gl.clear_errors();
        let program = Self {
            gl,
            name: gl!(glad_glCreateProgram()),
        };
        if !gl.success("glCreateProgram") {
            return None;
        }
        gl.clear_errors();
        gl!(glad_glAttachShader(program.name, vertex.name));
        if !gl.success("glAttachShader (vertex)") {
            return None;
        }
        gl.clear_errors();
        gl!(glad_glAttachShader(program.name, pixel.name));
        if !gl.success("glAttachShader (pixel)") {
            program.detach_one(vertex, "glDetachShader (vertex)");
            return None;
        }
        gl.clear_errors();
        gl!(glad_glLinkProgram(program.name));
        if !(gl.success("glLinkProgram") && program.linked(messages)) {
            program.detach(vertex, pixel, false);
            return None;
        }
        Some(program)
    }

    fn linked(&self, messages: impl FnOnce(CString)) -> bool {
        let linked = self.parameter(GL_LINK_STATUS) != 0;
        if !self.gl.success("glGetProgramiv") {
            return false;
        }
        if !linked {
            // `print_link_errors`
            let length = self.parameter(GL_INFO_LOG_LENGTH);
            if self.gl.success("glGetProgramiv") && length != 0 {
                let log = info_log(length, |text, written| {
                    gl!(glad_glGetProgramInfoLog(self.name, length, written, text));
                });
                self.gl.success("glGetShaderInfoLog");
                messages(log);
            }
        }
        linked
    }

    fn parameter(&self, parameter: c_uint) -> c_int {
        let mut value = 0;
        gl!(glad_glGetProgramiv(self.name, parameter, &raw mut value));
        value
    }

    fn detach_one(&self, shader: &ShaderName, label: &str) {
        gl!(glad_glDetachShader(self.name, shader.name));
        self.gl.success(label);
    }

    pub fn detach(&self, vertex: &ShaderName, pixel: &ShaderName, vertex_first: bool) {
        if vertex_first {
            self.detach_one(vertex, "glDetachShader (vertex)");
        }
        self.detach_one(pixel, "glDetachShader (pixel)");
        if !vertex_first {
            self.detach_one(vertex, "glDetachShader (vertex)");
        }
    }

    /// `None` if GL reports an error, -1 if the program has no such input.
    pub fn attrib_location(&self, name: &CStr) -> Option<c_int> {
        let location = gl!(glad_glGetAttribLocation(self.name, name.as_ptr()));
        self.gl.success("glGetAttribLocation").then_some(location)
    }

    /// As [`ProgramName::attrib_location`].
    pub fn uniform_location(&self, name: &CStr) -> Option<c_int> {
        let location = gl!(glad_glGetUniformLocation(self.name, name.as_ptr()));
        self.gl.success("glGetUniformLocation").then_some(location)
    }

    pub fn start_using(&self) -> bool {
        gl!(glad_glUseProgram(self.name));
        self.gl.success_hot("glUseProgram")
    }

    /// GL then uses no program.
    pub fn stop_using(&self) {
        gl!(glad_glUseProgram(0));
        self.gl.success_hot("glUseProgram (zero)");
    }
}

impl Drop for ProgramName {
    fn drop(&mut self) {
        // Also 0, which GL ignores, as in C.
        gl!(glad_glDeleteProgram(self.name));
        self.gl.success("glDeleteProgram");
    }
}
