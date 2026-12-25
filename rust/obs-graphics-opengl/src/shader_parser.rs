//! Translates a parsed libobs shader to GLSL: the port of
//! `libobs-opengl/gl-shaderparser.c.h`.
//!
//! `shader_parse()` (libobs) splits the shader text into tokens and lists its
//! parameters, structs, samplers and functions. [`translate`] walks that and
//! writes the GLSL the C writes, byte for byte, with the C's quirks:
//!
//! - an array parameter loses its count, and a type or function it does not
//!   know is copied as it is;
//! - `main` declares its parameters with their HLSL types, and fills only the
//!   first one from the inputs;
//! - the attributes are renamed by text, so a name that starts with another
//!   attribute's name is changed by that rename too ([`Attribute::name`]);
//! - a call without its closing parenthesis takes tokens past the end of its
//!   function.
//!
//! # Intentional differences
//!
//! The C crashes on these shaders, and an effect file can contain any of them:
//!
//! - An input or output without a semantic ([`Error::MissingSemantic`]): the C
//!   reads a null string.
//! - A struct that contains itself ([`Error::RecursiveStruct`]): the C
//!   overflows the stack.
//! - A `main` without parameters: the C reads the first one anyway. Here it
//!   has no inputs, and the shader is translated.
//!
//! The C has no limits, and goes on until the stack or the memory is used up.
//! The port has these:
//!
//! - [`MAX_NESTING`] ([`Error::NestedTooDeep`]);
//! - [`MAX_MEMBERS`] and [`MAX_GLSL`] ([`Error::TooLarge`]). The size limit
//!   also stops nested `sincos` calls without their arguments. Both versions
//!   translate the rest of the text twice at each level of those, so each
//!   level doubles the output.
//!
//! The module makes no GL call, and nothing calls it until the shader slice.
//! The tests include this file with `#[path]`, so it must stay free of crate
//! imports.

use std::fmt;

/// How deep parentheses, braces and translated calls may nest.
pub const MAX_NESTING: usize = 256;
/// How many inputs and outputs a shader may have, counting the structs that
/// hold them.
pub const MAX_MEMBERS: usize = 1024;
/// How many bytes of GLSL a shader may become, before the attributes get
/// their final names.
pub const MAX_GLSL: usize = 4 << 20;

/// `enum gs_shader_type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Vertex,
    Pixel,
}

/// What the translation needs of `enum cf_token_type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    /// `CFTOKEN_NONE`: the end of the text.
    End,
    /// `CFTOKEN_NAME`.
    Name,
    /// `CFTOKEN_SPACETAB` and `CFTOKEN_NEWLINE`.
    Space,
    /// `CFTOKEN_OTHER`.
    Punctuation,
    /// `CFTOKEN_NUM` and `CFTOKEN_STRING`.
    Literal,
}

/// `struct cf_token`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token<'a> {
    pub kind: TokenKind,
    pub text: &'a [u8],
}

/// `enum shader_var_type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Qualifier {
    /// `SHADER_VAR_NONE` and `SHADER_VAR_IN`, which are the same value.
    None,
    InOut,
    Out,
    Uniform,
    Const,
}

/// `struct shader_var`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Var<'a> {
    pub type_name: &'a [u8],
    pub name: &'a [u8],
    /// The semantic, such as `POSITION`.
    pub mapping: Option<&'a [u8]>,
    pub qualifier: Qualifier,
}

/// `struct shader_struct`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Struct<'a> {
    pub name: &'a [u8],
    pub vars: Vec<Var<'a>>,
}

/// `struct shader_func`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Func<'a> {
    pub name: &'a [u8],
    pub return_type: &'a [u8],
    pub mapping: Option<&'a [u8]>,
    pub params: Vec<Var<'a>>,
    /// The index of the token that opens the body (`shader_func.start`).
    pub start: usize,
}

/// What `shader_parse()` leaves in `struct shader_parser`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shader<'a> {
    pub tokens: Vec<Token<'a>>,
    pub params: Vec<Var<'a>>,
    pub structs: Vec<Struct<'a>>,
    /// The names of the sampler states.
    pub samplers: Vec<&'a [u8]>,
    pub funcs: Vec<Func<'a>>,
}

/// `struct gl_parser_attrib`: an input or output of the shader.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attribute<'a> {
    /// The name the attribute was given. The GLSL has a different one when an
    /// earlier attribute's name is the start of this one's: that attribute's
    /// rename already changed it.
    pub name: Vec<u8>,
    pub mapping: &'a [u8],
    pub input: bool,
}

/// What `struct gl_shader_parser` holds after `gl_shader_parse()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Translation<'a> {
    pub glsl: Vec<u8>,
    pub attributes: Vec<Attribute<'a>>,
    /// For each of [`Shader::params`], the index in [`Shader::samplers`] of
    /// the sampler it was last sampled with (`shader_var.gl_sampler_id`).
    pub sampler_ids: Vec<Option<usize>>,
}

/// Why a shader has no translation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The one failure the C has too.
    NoMain,
    /// The input or output with this name has no semantic.
    MissingSemantic(Vec<u8>),
    /// The struct with this name contains itself.
    RecursiveStruct(Vec<u8>),
    /// Over [`MAX_NESTING`].
    NestedTooDeep,
    /// Over [`MAX_MEMBERS`] or [`MAX_GLSL`].
    TooLarge,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // The C's log line.
            Self::NoMain => f.write_str("function 'main' not found"),
            Self::MissingSemantic(name) => write!(
                f,
                "shader input or output '{}' has no semantic",
                String::from_utf8_lossy(name)
            ),
            Self::RecursiveStruct(name) => write!(
                f,
                "struct '{}' contains itself",
                String::from_utf8_lossy(name)
            ),
            Self::NestedTooDeep => f.write_str("the shader is nested too deep"),
            Self::TooLarge => f.write_str("the shader is too large"),
        }
    }
}

impl std::error::Error for Error {}

/// `gl_shader_parse()` after a successful `shader_parse()`: the GLSL of
/// `shader`, with its attributes and the sampler of each texture.
pub fn translate<'a>(_shader: &Shader<'a>, _stage: Stage) -> Result<Translation<'a>, Error> {
    todo!()
}
