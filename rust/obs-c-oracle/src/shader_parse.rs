//! `oracle_*` build of `libobs/graphics/shader-parser.c.h`
//! (oracle/shader_parse.c): the shader parser's entry, parameter and
//! function steps, renamed, on the C cf-parser inlines with the C
//! `cf_adderror`, `cf_pass_pair`, lexer, preprocessor and number reads, and
//! the original blocks in the same translation unit.

use core::ffi::{c_char, c_void};

unsafe extern "C" {
    /// `shader_parse` on a `struct shader_parser *`.
    pub fn oracle_shader_parse(sp: *mut c_void, shader: *const c_char, file: *const c_char)
    -> bool;
    /// The index of `cur_token` in the preprocessed token array.
    pub fn oracle_shader_parse_position(sp: *mut c_void) -> usize;
    /// Size, alignment and field offsets of `struct shader_func`,
    /// written to `out`; returns how many.
    pub fn oracle_shader_parse_layout(out: *mut usize) -> usize;
}
