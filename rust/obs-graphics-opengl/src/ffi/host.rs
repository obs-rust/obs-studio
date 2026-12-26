//! The functions this module needs from the libobs that loaded it. The C
//! module links libobs for them. A lookup at run time needs no import library,
//! so the module builds without a built libobs.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::sync::LazyLock;

use super::parser;

pub const LOG_ERROR: c_int = 100;
pub const LOG_WARNING: c_int = 200;
pub const LOG_DEBUG: c_int = 400;

type Blog = unsafe extern "C" fn(c_int, *const c_char, ...);
type Bmalloc = unsafe extern "C" fn(usize) -> *mut c_void;
type Bfree = unsafe extern "C" fn(*mut c_void);

struct Functions {
    blog: Option<Blog>,
    bmalloc: Option<Bmalloc>,
    bfree: Option<Bfree>,
}

static FUNCTIONS: LazyLock<Functions> = LazyLock::new(|| {
    // SAFETY: the types are the ones of `libobs/util/base.h` and
    // `libobs/util/bmem.h`, and an address and a function pointer have the
    // same representation.
    unsafe {
        let functions = Functions {
            blog: symbol(c"blog").map(|address| std::mem::transmute::<*mut c_void, Blog>(address)),
            bmalloc: symbol(c"bmalloc")
                .map(|address| std::mem::transmute::<*mut c_void, Bmalloc>(address)),
            bfree: symbol(c"bfree")
                .map(|address| std::mem::transmute::<*mut c_void, Bfree>(address)),
        };
        if let (Some(blog), None) = (functions.blog, functions.bfree) {
            blog(
                LOG_ERROR,
                c"%s".as_ptr(),
                c"OpenGL: bfree is not available, so buffer data is leaked".as_ptr(),
            );
        }
        functions
    }
});

/// If calls made on every draw are checked: in debug builds, as in C (#6561).
pub fn check_hot_calls() -> bool {
    cfg!(debug_assertions)
}

pub fn log(level: c_int, message: &str) {
    if let Some(blog) = FUNCTIONS.blog
        && let Ok(message) = CString::new(message)
    {
        // SAFETY: the format takes one C string, valid for the call.
        unsafe { blog(level, c"%s".as_ptr(), message.as_ptr()) };
    }
}

/// `bfree`. Leaks when the host does not export it, which is logged once.
///
/// # Safety
/// `pointer` is null or owned memory from libobs's `bmalloc`.
pub unsafe fn bfree(pointer: *mut c_void) {
    if let Some(bfree) = FUNCTIONS.bfree {
        // SAFETY: as the caller promises.
        unsafe { bfree(pointer) };
    }
}

/// `bmalloc`. Null when the host does not export it.
///
/// # Safety
/// The caller frees the memory with [`bfree`], or gives it to one who does.
pub unsafe fn bmalloc(size: usize) -> *mut c_void {
    match FUNCTIONS.bmalloc {
        // SAFETY: any size may be asked for.
        Some(bmalloc) => unsafe { bmalloc(size) },
        None => std::ptr::null_mut(),
    }
}

/// The shader parser, or `None` if the host does not export all of it.
pub fn parser_functions() -> Option<&'static parser::Functions> {
    static PARSER: LazyLock<Option<parser::Functions>> = LazyLock::new(|| {
        // SAFETY: the types are the ones of `libobs/graphics/shader-parser.h`,
        // `libobs/util/lexer.h` and `libobs/util/cf-lexer.h`, and an address
        // and a function pointer have the same representation.
        unsafe {
            Some(parser::Functions {
                shader_parse: std::mem::transmute::<
                    *mut c_void,
                    unsafe extern "C" fn(
                        *mut parser::shader_parser,
                        *const c_char,
                        *const c_char,
                    ) -> bool,
                >(symbol(c"shader_parse")?),
                shader_sampler_convert: std::mem::transmute::<
                    *mut c_void,
                    unsafe extern "C" fn(
                        *mut parser::shader_sampler,
                        *mut super::samplers::gs_sampler_info,
                    ),
                >(symbol(c"shader_sampler_convert")?),
                get_shader_param_type: std::mem::transmute::<
                    *mut c_void,
                    unsafe extern "C" fn(*const c_char) -> c_int,
                >(symbol(c"get_shader_param_type")?),
                error_data_buildstring: std::mem::transmute::<
                    *mut c_void,
                    unsafe extern "C" fn(*mut parser::error_data) -> *mut c_char,
                >(symbol(c"error_data_buildstring")?),
                cf_lexer_free: std::mem::transmute::<
                    *mut c_void,
                    unsafe extern "C" fn(*mut parser::cf_lexer),
                >(symbol(c"cf_lexer_free")?),
                cf_preprocessor_free: std::mem::transmute::<
                    *mut c_void,
                    unsafe extern "C" fn(*mut parser::cf_preprocessor),
                >(symbol(c"cf_preprocessor_free")?),
            })
        }
    });
    PARSER.as_ref()
}

/// The address of a symbol of libobs, or of the program if that has libobs in
/// it.
#[cfg(unix)]
pub fn symbol(name: &CStr) -> Option<*mut c_void> {
    // SAFETY: the name is a C string.
    let address = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
    (!address.is_null()).then_some(address)
}

/// The address of a symbol of libobs, or of the program if that has libobs in
/// it.
#[cfg(windows)]
pub fn symbol(name: &CStr) -> Option<*mut c_void> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleA(name: *const c_char) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    // SAFETY: the names are C strings, and null asks for the program itself.
    unsafe {
        let mut module = GetModuleHandleA(c"obs.dll".as_ptr());
        if module.is_null() {
            module = GetModuleHandleA(std::ptr::null());
        }
        if module.is_null() {
            return None;
        }
        let address = GetProcAddress(module, name.as_ptr());
        (!address.is_null()).then_some(address)
    }
}
