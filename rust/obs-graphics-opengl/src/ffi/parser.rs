//! From the text of a shader to a [`ShaderSource`]: libobs's shader parser,
//! then [`crate::shader_parser`]. `gl_shader_parse` and the part of
//! `gl_shader_init` that reads its result.
//!
//! The structs mirror `libobs/graphics/shader-parser.h`,
//! `libobs/util/cf-parser.h`, `cf-lexer.h`, `lexer.h` and `darray.h`.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr;

use super::buffers::{Attrib, AttribType};
use super::host::{self, LOG_ERROR, LOG_WARNING};
use super::params::{Declaration, ParamType};
use super::samplers::gs_sampler_info;
use super::shader_parser::{
    self as glsl, Attribute, Func, Qualifier, Shader, Struct, Token, TokenKind, Var,
};
use super::shaders::{Input, ShaderSource, Stage};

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

/// # Safety
/// `text` is null or a C string that lives as long as the result is used.
unsafe fn optional_bytes<'a>(text: *const c_char) -> Option<&'a [u8]> {
    // SAFETY: as the caller promises.
    (!text.is_null()).then(|| unsafe { CStr::from_ptr(text) }.to_bytes())
}

/// # Safety
/// See [`optional_bytes`].
unsafe fn bytes<'a>(text: *const c_char) -> &'a [u8] {
    // SAFETY: as the caller promises.
    unsafe { optional_bytes(text) }.unwrap_or_default()
}

/// The result of `shader_parse`.
struct Parsed {
    parser: Box<shader_parser>,
    functions: &'static Functions,
}

impl Parsed {
    /// `None`, which is logged, if the text has an error.
    ///
    /// # Safety
    /// `file` is null or a C string.
    unsafe fn new(functions: &'static Functions, text: &CStr, file: *const c_char) -> Option<Self> {
        let mut parsed = Self {
            // SAFETY: all fields may be zero, which is what
            // `shader_parser_init` writes.
            parser: Box::new(unsafe { std::mem::zeroed() }),
            functions,
        };
        // SAFETY: a new parser, and C strings. The parser does not move.
        let (success, errors) = unsafe {
            let parser = &raw mut *parsed.parser;
            let success = (functions.shader_parse)(parser, text.as_ptr(), file);
            let errors = (functions.error_data_buildstring)(&raw mut (*parser).error_list);
            (success, errors)
        };
        if !errors.is_null() {
            // SAFETY: a C string from `bmalloc`.
            unsafe {
                host::log(
                    LOG_WARNING,
                    &format!(
                        "Shader parser errors/warnings:\n{}\n",
                        CStr::from_ptr(errors).to_string_lossy()
                    ),
                );
                host::bfree(errors.cast());
            }
        }
        success.then_some(parsed)
    }

    fn params(&self) -> &[shader_var] {
        // SAFETY: filled by `shader_parse`.
        unsafe { self.parser.params.items() }
    }

    fn samplers(&self) -> &[shader_sampler] {
        // SAFETY: filled by `shader_parse`.
        unsafe { self.parser.samplers.items() }
    }

    /// What the translation reads.
    fn shader(&self) -> Shader<'_> {
        // SAFETY: `shader_parse` filled the arrays with these types. Their
        // strings are C strings and live as long as the parser.
        unsafe {
            let tokens = self.parser.pp.tokens.items::<cf_token>();
            Shader {
                tokens: tokens.iter().map(|it| token(it)).collect(),
                params: vars(&self.parser.params),
                structs: self
                    .parser
                    .structs
                    .items::<shader_struct>()
                    .iter()
                    .map(|it| Struct {
                        name: bytes(it.name),
                        vars: vars(&it.vars),
                    })
                    .collect(),
                samplers: self.samplers().iter().map(|it| bytes(it.name)).collect(),
                funcs: self
                    .parser
                    .funcs
                    .items::<shader_func>()
                    .iter()
                    .map(|it| Func {
                        name: bytes(it.name),
                        return_type: bytes(it.return_type),
                        mapping: optional_bytes(it.mapping),
                        params: vars(&it.params),
                        // It points into the tokens.
                        start: (it.start.addr() - tokens.as_ptr().addr()) / size_of::<cf_token>(),
                    })
                    .collect(),
            }
        }
    }
}

/// # Safety
/// A token of a parser that lives as long as the result is used.
unsafe fn token<'a>(token: &cf_token) -> Token<'a> {
    Token {
        kind: match token.ty {
            0 => TokenKind::End,
            1 => TokenKind::Name,
            3 | 4 => TokenKind::Space,
            6 => TokenKind::Punctuation,
            // `CFTOKEN_NUM` and `CFTOKEN_STRING`
            _ => TokenKind::Literal,
        },
        text: if token.str.array.is_null() {
            &[]
        } else {
            // SAFETY: the text of the token, in the text of the lexer.
            unsafe { std::slice::from_raw_parts(token.str.array.cast(), token.str.len) }
        },
    }
}

/// # Safety
/// An array of `struct shader_var` of a parser that lives as long as the
/// result is used.
unsafe fn vars<'a>(array: &darray) -> Vec<Var<'a>> {
    // SAFETY: as the caller promises.
    unsafe { array.items::<shader_var>() }
        .iter()
        // SAFETY: C strings of the parser.
        .map(|var| unsafe {
            Var {
                type_name: bytes(var.ty),
                name: bytes(var.name),
                mapping: optional_bytes(var.mapping),
                qualifier: match var.var_type {
                    1 => Qualifier::InOut,
                    2 => Qualifier::Out,
                    3 => Qualifier::Uniform,
                    4 => Qualifier::Const,
                    _ => Qualifier::None,
                },
                array_count: usize::try_from(var.array_count).unwrap_or(0),
            }
        })
        .collect()
}

impl Drop for Parsed {
    /// `shader_parser_free`
    fn drop(&mut self) {
        // SAFETY: all of it is from `bmalloc`, and freed once.
        unsafe {
            let free = |text: *mut c_char| host::bfree(text.cast());
            let free_vars = |vars: &darray| {
                for var in vars.items::<shader_var>() {
                    free(var.ty);
                    free(var.name);
                    free(var.mapping);
                    host::bfree(var.default_val.array);
                }
                host::bfree(vars.array);
            };
            let parser = &mut *self.parser;
            free_vars(&parser.params);
            for it in parser.structs.items::<shader_struct>() {
                free_vars(&it.vars);
                free(it.name);
            }
            for it in parser.samplers.items::<shader_sampler>() {
                for strings in [&it.states, &it.values] {
                    for &text in strings.items::<*mut c_char>() {
                        free(text);
                    }
                    host::bfree(strings.array);
                }
                free(it.name);
            }
            for it in parser.funcs.items::<shader_func>() {
                free_vars(&it.params);
                free(it.name);
                free(it.return_type);
                free(it.mapping);
            }
            (self.functions.cf_lexer_free)(&raw mut parser.lex);
            (self.functions.cf_preprocessor_free)(&raw mut parser.pp);
            for it in parser.error_list.errors.items::<error_item>() {
                free(it.error);
            }
            for array in [
                &parser.error_list.errors,
                &parser.structs,
                &parser.samplers,
                &parser.funcs,
            ] {
                host::bfree(array.array);
            }
        }
    }
}

/// `get_attrib_type`. An unknown semantic counts as a position, as in C.
fn attrib(mapping: &[u8]) -> Attrib {
    let (ty, index) = match mapping {
        b"NORMAL" => (AttribType::Normal, 0),
        b"TANGENT" => (AttribType::Tangent, 0),
        b"COLOR" => (AttribType::Color, 0),
        b"TARGET" => (AttribType::Target, 0),
        _ => match mapping.strip_prefix(b"TEXCOORD") {
            // Without a digit the number is huge, and matches no coordinates.
            Some(number) => (
                AttribType::Texcoord,
                usize::from(number.first().copied().unwrap_or(0)).wrapping_sub(b'0'.into()),
            ),
            None => (AttribType::Position, 0),
        },
    };
    Attrib {
        ty,
        index,
        location: -1,
    }
}

/// `gl_shader_parse`. `None`, which is logged, if the shader has an error.
///
/// # Safety
/// `file` is null or a C string.
pub unsafe fn parse(stage: Stage, text: &CStr, file: *const c_char) -> Option<ShaderSource> {
    let Some(functions) = host::parser_functions() else {
        host::log(LOG_ERROR, "OpenGL: libobs has no shader parser");
        return None;
    };
    // SAFETY: as the caller promises.
    let mut parsed = unsafe { Parsed::new(functions, text, file) }?;
    let mut samplers = Vec::with_capacity(parsed.samplers().len());
    for sampler in 0..parsed.samplers().len() {
        // SAFETY: one of the samplers, and all fields may be zero.
        unsafe {
            let mut info = std::mem::zeroed();
            let array = parsed.parser.samplers.array.cast::<shader_sampler>();
            (functions.shader_sampler_convert)(array.add(sampler), &raw mut info);
            samplers.push(info);
        }
    }
    let shader = parsed.shader();
    let translation = match glsl::translate(
        &shader,
        match stage {
            Stage::Vertex => glsl::Stage::Vertex,
            Stage::Pixel => glsl::Stage::Pixel,
        },
    ) {
        Ok(translation) => translation,
        Err(error) => {
            host::log(LOG_ERROR, &error.to_string());
            return None;
        }
    };
    let params = parsed
        .params()
        .iter()
        .zip(&translation.sampler_ids)
        // SAFETY: C strings and bytes of the parser.
        .map(|(var, &sampler)| unsafe {
            Declaration {
                ty: ParamType::from_raw((functions.get_shader_param_type)(var.ty)),
                name: CString::from_vec_unchecked(bytes(var.name).to_vec()),
                array_count: var.array_count,
                default: var.default_val.items::<u8>().to_vec(),
                sampler,
            }
        })
        .collect();
    let inputs = translation
        .attributes
        .into_iter()
        // Only a vertex shader reads from buffers.
        .filter(|attribute: &Attribute<'_>| attribute.input && stage == Stage::Vertex)
        .filter_map(|attribute| {
            Some(Input {
                attrib: attrib(attribute.mapping),
                name: CString::new(attribute.name).ok()?,
            })
        })
        .collect();
    let glsl = CString::new(translation.glsl).ok()?;
    Some(ShaderSource {
        glsl,
        params,
        inputs,
        samplers,
    })
}

/// For the message of an error, `device_*shader_create` give the caller memory
/// that it frees with `bfree`.
///
/// # Safety
/// `out` is null or valid to write.
pub unsafe fn give_message(message: Option<CString>, out: *mut *mut c_char) {
    let Some(message) = message.filter(|_| !out.is_null()) else {
        return;
    };
    let bytes = message.as_bytes_with_nul();
    // SAFETY: room for the bytes, and an out parameter.
    unsafe {
        let copy = host::bmalloc(bytes.len()).cast::<c_char>();
        if !copy.is_null() {
            ptr::copy_nonoverlapping(bytes.as_ptr().cast(), copy, bytes.len());
        }
        out.write(copy);
    }
}
