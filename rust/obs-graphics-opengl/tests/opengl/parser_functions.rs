//! The shader parser of the hybrid libobs, for the port's `host`.

use core::ffi::{c_char, c_int};

use obs_graphics::ffi::{shader_param_names, shader_parser, shader_sampler_convert};
use obs_util::ffi::{cf_preprocessor, cf_tokenizer, lexer};

use super::gl_port::parser::{self, Functions, SIZES};
use super::gl_port::samplers::gs_sampler_info;

unsafe extern "C" fn shader_parse(
    sp: *mut parser::shader_parser,
    text: *const c_char,
    file: *const c_char,
) -> bool {
    // SAFETY: both types mirror `struct shader_parser`; see the test below.
    unsafe { shader_parser::shader_parse(sp.cast(), text, file) }
}

unsafe extern "C" fn convert(sampler: *mut parser::shader_sampler, info: *mut gs_sampler_info) {
    // SAFETY: as above, for `struct shader_sampler` and `gs_sampler_info`.
    unsafe { shader_sampler_convert::shader_sampler_convert(sampler.cast(), info.cast()) };
}

unsafe extern "C" fn param_type(name: *const c_char) -> c_int {
    // SAFETY: a C string.
    unsafe { shader_param_names::get_shader_param_type(name) }
}

unsafe extern "C" fn errors(errors: *mut parser::error_data) -> *mut c_char {
    // SAFETY: as above, for `struct error_data`.
    unsafe { lexer::error_data_buildstring(errors.cast()) }
}

unsafe extern "C" fn free_lexer(it: *mut parser::cf_lexer) {
    // SAFETY: as above, for `struct cf_lexer`.
    unsafe { cf_tokenizer::cf_lexer_free(it.cast()) };
}

unsafe extern "C" fn free_preprocessor(it: *mut parser::cf_preprocessor) {
    // SAFETY: as above, for `struct cf_preprocessor`.
    unsafe { cf_preprocessor::cf_preprocessor_free(it.cast()) };
}

pub fn get() -> Option<&'static Functions> {
    static FUNCTIONS: Functions = Functions {
        shader_parse,
        shader_sampler_convert: convert,
        get_shader_param_type: param_type,
        error_data_buildstring: errors,
        cf_lexer_free: free_lexer,
        cf_preprocessor_free: free_preprocessor,
    };
    Some(&FUNCTIONS)
}

/// `obs-graphics` compares its structs with the C ones.
#[test]
fn structs_have_the_sizes_of_libobs() {
    assert_eq!(
        SIZES,
        [
            size_of::<cf_tokenizer::cf_token>(),
            size_of::<shader_parser::shader_var>(),
            size_of::<shader_sampler_convert::shader_sampler>(),
            size_of::<shader_parser::shader_struct>(),
            size_of::<shader_parser::shader_func>(),
            size_of::<shader_parser::shader_parser>(),
        ]
    );
}
