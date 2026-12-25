//! `oracle_*` build of `libobs-opengl/gl-shaderparser.c.h`
//! (oracle/gl_shaderparser.c): the original translation of shaders to GLSL,
//! on the original C shader parser, lexer and preprocessor.

use core::ffi::{c_char, c_int, c_void};

unsafe extern "C" {
    /// A `struct gl_shader_parser` for an `enum gs_shader_type`.
    pub fn oracle_gl_shaderparser_new(ty: c_int) -> *mut c_void;
    pub fn oracle_gl_shaderparser_free(glsp: *mut c_void);
    /// `gl_shader_parse`. It crashes on some malformed shaders:
    /// `obs-graphics-opengl/src/shader_parser.rs` lists them.
    pub fn oracle_gl_shader_parse(
        glsp: *mut c_void,
        shader: *const c_char,
        file: *const c_char,
    ) -> bool;
    /// `gl_string`, owned by `glsp`; null when nothing was written.
    pub fn oracle_gl_shaderparser_string(glsp: *const c_void, len: *mut usize) -> *const c_char;
    /// An item of `attribs`; false past the last one.
    pub fn oracle_gl_shaderparser_attrib(
        glsp: *const c_void,
        idx: usize,
        name: *mut *const c_char,
        mapping: *mut *const c_char,
        input: *mut bool,
    ) -> bool;
    /// `gl_sampler_id` of an item of `parser.params`; false past the last one.
    pub fn oracle_gl_shaderparser_sampler_id(
        glsp: *const c_void,
        idx: usize,
        id: *mut usize,
    ) -> bool;
}
