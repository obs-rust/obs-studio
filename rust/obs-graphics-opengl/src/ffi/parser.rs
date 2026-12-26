//! From the text of a shader to a [`ShaderSource`]: libobs's shader parser,
//! then [`crate::shader_parser`]. `gl_shader_parse` and the part of
//! `gl_shader_init` that reads its result.
//!
//! The structs mirror `libobs/graphics/shader-parser.h`,
//! `libobs/util/cf-parser.h`, `cf-lexer.h`, `lexer.h` and `darray.h`.

use std::ffi::{CStr, CString, c_char, c_int, c_void};

use super::samplers::gs_sampler_info;
use super::shaders::{ShaderSource, Stage};

/// `DARRAY(...)`
#[repr(C)]
struct darray {
    array: *mut c_void,
    num: usize,
    capacity: usize,
}

impl darray {
    /// # Safety
    /// The array is of `T`, and lives as long as the result is used.
    unsafe fn items<'a, T>(&self) -> &'a [T] {
        if self.num == 0 {
            return &[];
        }
        // SAFETY: as the caller promises.
        unsafe { std::slice::from_raw_parts(self.array.cast(), self.num) }
    }
}

#[repr(C)]
struct strref {
    array: *const c_char,
    len: usize,
}

#[repr(C)]
struct cf_token {
    lex: *const cf_lexer,
    str: strref,
    unmerged_str: strref,
    ty: c_int,
}

#[repr(C)]
pub struct cf_lexer {
    file: *mut c_char,
    /// `struct lexer`
    base_text: *mut c_char,
    base_offset: *const c_char,
    reformatted: *mut c_char,
    write_offset: *mut c_char,
    tokens: darray,
    unexpected_eof: bool,
}

#[repr(C)]
pub struct cf_preprocessor {
    lex: *mut cf_lexer,
    ed: *mut error_data,
    defines: darray,
    sys_include_dirs: darray,
    dependencies: darray,
    tokens: darray,
    ignore_state: bool,
}

#[repr(C)]
struct error_item {
    error: *mut c_char,
    file: *const c_char,
    row: u32,
    column: u32,
    level: c_int,
}

#[repr(C)]
pub struct error_data {
    errors: darray,
}

#[repr(C)]
struct shader_var {
    ty: *mut c_char,
    name: *mut c_char,
    mapping: *mut c_char,
    var_type: c_int,
    array_count: c_int,
    gl_sampler_id: usize,
    default_val: darray,
}

#[repr(C)]
pub struct shader_sampler {
    name: *mut c_char,
    states: darray,
    values: darray,
}

#[repr(C)]
struct shader_struct {
    name: *mut c_char,
    vars: darray,
}

#[repr(C)]
struct shader_func {
    name: *mut c_char,
    return_type: *mut c_char,
    mapping: *mut c_char,
    params: darray,
    start: *const cf_token,
    end: *const cf_token,
}

/// `struct shader_parser`, which starts with a `struct cf_parser`.
#[repr(C)]
pub struct shader_parser {
    lex: cf_lexer,
    pp: cf_preprocessor,
    error_list: error_data,
    cur_token: *const cf_token,
    params: darray,
    structs: darray,
    samplers: darray,
    funcs: darray,
}

/// The sizes of the structs, for the comparison with the ones of libobs.
pub const SIZES: [usize; 6] = [
    size_of::<cf_token>(),
    size_of::<shader_var>(),
    size_of::<shader_sampler>(),
    size_of::<shader_struct>(),
    size_of::<shader_func>(),
    size_of::<shader_parser>(),
];

/// The functions of libobs that parse a shader.
pub struct Functions {
    pub shader_parse:
        unsafe extern "C" fn(*mut shader_parser, *const c_char, *const c_char) -> bool,
    pub shader_sampler_convert: unsafe extern "C" fn(*mut shader_sampler, *mut gs_sampler_info),
    pub get_shader_param_type: unsafe extern "C" fn(*const c_char) -> c_int,
    pub error_data_buildstring: unsafe extern "C" fn(*mut error_data) -> *mut c_char,
    pub cf_lexer_free: unsafe extern "C" fn(*mut cf_lexer),
    pub cf_preprocessor_free: unsafe extern "C" fn(*mut cf_preprocessor),
}

/// `gl_shader_parse`. `None`, which is logged, if the shader has an error.
///
/// # Safety
/// `file` is null or a C string.
pub unsafe fn parse(stage: Stage, text: &CStr, file: *const c_char) -> Option<ShaderSource> {
    todo!()
}

/// For the message of an error, `device_*shader_create` give the caller memory
/// that it frees with `bfree`.
///
/// # Safety
/// `out` is null or valid to write.
pub unsafe fn give_message(message: Option<CString>, out: *mut *mut c_char) {
    todo!()
}
