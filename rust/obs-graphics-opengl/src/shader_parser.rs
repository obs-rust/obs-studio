//! Translates a parsed libobs shader to GLSL: the port of
//! `libobs-opengl/gl-shaderparser.c.h`.
//!
//! `shader_parse()` (libobs) splits the shader text into tokens and lists its
//! parameters, structs, samplers and functions. [`translate`] walks that and
//! writes the GLSL the C writes, byte for byte, with the C's quirks:
//!
//! - a type or function it does not know is copied as it is;
//! - a call without its closing parenthesis takes tokens past the end of its
//!   function.
//!
//! # Intentional differences
//!
//! The C writes wrong GLSL for these valid shaders (#7835):
//!
//! - The C renames the attributes by text, so an attribute name that starts
//!   with an earlier one's, such as `uv2` after `uv`, is changed by that
//!   rename too. The GLSL then has a name that the attribute list does not.
//!   Here only whole names are renamed.
//! - The C declares an array parameter without its count, so
//!   `uniform float weights[4];` becomes `uniform float weights;`. Here it
//!   keeps the count.
//! - The C's GLSL `main` declares the parameters of the shader's `main` with
//!   their HLSL types, such as `float4 pos;`, and fills only the first one
//!   from the inputs. Here each has its GLSL type and is filled.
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
    /// The count of an array, or 0. Only a parameter of the shader has one.
    pub array_count: usize,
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
    /// The name the GLSL gives the attribute.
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
pub fn translate<'a>(shader: &Shader<'a>, stage: Stage) -> Result<Translation<'a>, Error> {
    let main = shader
        .funcs
        .iter()
        .find(|func| func.name == b"main")
        .ok_or(Error::NoMain)?;
    let mut writer = Writer {
        shader,
        stage,
        glsl: Vec::new(),
        attributes: Vec::new(),
        sampler_ids: vec![None; shader.params.len()],
        members: 0,
        nesting: 0,
        next_sincos: 1,
    };
    writer.shader(main)?;
    writer.rename_attributes();
    Ok(Translation {
        glsl: writer.glsl,
        attributes: writer.attributes,
        sampler_ids: writer.sampler_ids,
    })
}

/// The start of every shader: the libobs `Load()` of a texture, in GLSL.
const PREAMBLE: &str = "#version 330

const bool obs_glsl_compile = true;

vec4 obs_load_2d(sampler2D s, ivec3 p_lod)
{
\tint lod = p_lod.z;
\tvec2 size = textureSize(s, lod);
\tvec2 p = (vec2(p_lod.xy) + 0.5) / size;
\tvec4 color = textureLod(s, p, lod);
\treturn color;
}

vec4 obs_load_3d(sampler3D s, ivec4 p_lod)
{
\tint lod = p_lod.w;
\tvec3 size = textureSize(s, lod);
\tvec3 p = (vec3(p_lod.xyz) + 0.5) / size;
\tvec4 color = textureLod(s, p, lod);
\treturn color;
}

";

/// `gl_write_type_n()`: the GLSL name of an HLSL type.
fn glsl_type(name: &[u8]) -> Option<&'static str> {
    Some(match name {
        b"float2" => "vec2",
        b"float3" => "vec3",
        b"float4" => "vec4",
        b"int2" => "ivec2",
        b"int3" => "ivec3",
        b"int4" => "ivec4",
        b"uint2" => "uvec2",
        b"uint3" => "uvec3",
        b"uint4" => "uvec4",
        b"float3x3" => "mat3x3",
        b"float3x4" => "mat3x4",
        b"float4x4" => "mat4x4",
        b"texture2d" => "sampler2D",
        b"texture3d" => "sampler3D",
        b"texture_cube" => "samplerCube",
        b"texture_rect" => "sampler2DRect",
        _ => return None,
    })
}

const END: Token<'static> = Token {
    kind: TokenKind::End,
    text: b"",
};

/// `struct gl_shader_parser` while the GLSL is written.
///
/// The C keeps the position in `cfp.cur_token`, which every function saves
/// and restores. Here a function takes the index of a token and returns the
/// one it stopped at, or `None` where the C returns false. The C then writes
/// the name as it is and goes on after it, so what the function already wrote
/// stays.
struct Writer<'s, 'a> {
    shader: &'s Shader<'a>,
    stage: Stage,
    glsl: Vec<u8>,
    attributes: Vec<Attribute<'a>>,
    sampler_ids: Vec<Option<usize>>,
    /// Inputs, outputs and their structs so far, for [`MAX_MEMBERS`].
    members: usize,
    /// The open [`Writer::contents`] calls, for [`MAX_NESTING`].
    nesting: usize,
    next_sincos: usize,
}

impl<'s, 'a> Writer<'s, 'a> {
    /// `gl_shader_buildstring()`, up to the renames.
    fn shader(&mut self, main: &'s Func<'a>) -> Result<(), Error> {
        let shader = self.shader;
        self.push(PREAMBLE)?;
        for param in &shader.params {
            self.var(param)?;
            self.push(";\n")?;
        }
        self.push("\n")?;

        for param in &main.params {
            self.storage_var(param, true, b"inputval_", 0)?;
        }
        self.push("\n")?;
        self.storage_var(&output_var(main), false, b"", 0)?;
        self.push("\n")?;

        if self.stage == Stage::Vertex {
            self.push("out gl_PerVertex {\n\tvec4 gl_Position;\n};\n\n")?;
        }
        for st in &shader.structs {
            self.push("struct ")?;
            self.push(st.name)?;
            self.push(" {\n")?;
            for var in &st.vars {
                self.push("\t")?;
                self.var(var)?;
                self.push(";\n")?;
            }
            self.push("};\n\n")?;
        }
        for func in &shader.funcs {
            self.func(func)?;
        }
        self.main(main)
    }

    fn push(&mut self, text: impl AsRef<[u8]>) -> Result<(), Error> {
        let text = text.as_ref();
        if text.len() > MAX_GLSL - self.glsl.len() {
            return Err(Error::TooLarge);
        }
        self.glsl.extend_from_slice(text);
        Ok(())
    }

    fn find_struct(&self, name: &[u8]) -> Option<&'s Struct<'a>> {
        self.shader.structs.iter().find(|st| st.name == name)
    }

    /// `gl_write_type()`.
    fn type_name(&mut self, name: &[u8]) -> Result<(), Error> {
        match glsl_type(name) {
            Some(glsl) => self.push(glsl),
            None => self.push(name),
        }
    }

    /// `gl_write_var()`.
    fn var(&mut self, var: &Var<'_>) -> Result<(), Error> {
        self.push(match var.qualifier {
            Qualifier::None => "",
            Qualifier::InOut => "inout ",
            Qualifier::Out => "out ",
            Qualifier::Uniform => "uniform ",
            Qualifier::Const => "const ",
        })?;
        self.type_name(var.type_name)?;
        self.push(" ")?;
        self.push(var.name)?;
        if var.array_count > 0 {
            self.push(format!("[{}]", var.array_count))?;
        }
        Ok(())
    }

    /// `gl_write_storage_var()` with `gl_unwrap_storage_struct()`: declares an
    /// input or output, or each one in a struct. `depth` counts the structs
    /// around it.
    fn storage_var(
        &mut self,
        var: &Var<'a>,
        input: bool,
        prefix: &[u8],
        depth: usize,
    ) -> Result<(), Error> {
        if self.members == MAX_MEMBERS {
            return Err(Error::TooLarge);
        }
        self.members += 1;

        if let Some(st) = self.find_struct(var.type_name) {
            // More open structs than there are: one of them is open twice.
            if depth == self.shader.structs.len() {
                return Err(Error::RecursiveStruct(st.name.to_vec()));
            }
            let prefix = [prefix, var.name, b"_"].concat();
            for member in &st.vars {
                self.storage_var(member, input, &prefix, depth + 1)?;
            }
            return Ok(());
        }

        let mapping = var
            .mapping
            .ok_or_else(|| Error::MissingSemantic(var.name.to_vec()))?;
        // GLSL has built-in variables for these.
        let built_in = match (mapping, input) {
            (b"VERTEXID", input) => input,
            (b"POSITION", true) => self.stage == Stage::Pixel,
            (b"POSITION", false) => self.stage == Stage::Vertex,
            _ => false,
        };
        if built_in {
            return Ok(());
        }

        let name = [prefix, var.name].concat();
        self.push(if input { "in " } else { "out " })?;
        self.type_name(var.type_name)?;
        self.push(" ")?;
        self.push(&name)?;
        self.push(";\n")?;
        self.attributes.push(Attribute {
            name,
            mapping,
            input,
        });
        Ok(())
    }

    /// `gl_write_function()`.
    fn func(&mut self, func: &Func<'a>) -> Result<(), Error> {
        self.type_name(func.return_type)?;
        self.push(" ")?;
        self.push(match func.name {
            b"main" => b"_main_wrap",
            name => name,
        })?;
        self.push("(")?;
        for (i, param) in func.params.iter().enumerate() {
            if i > 0 {
                self.push(", ")?;
            }
            self.var(param)?;
        }
        self.push(")\n")?;
        self.contents(func.start, b"}")?;
        self.push("}\n\n")
    }

    fn token(&self, at: usize) -> Token<'a> {
        self.shader.tokens.get(at).copied().unwrap_or(END)
    }

    /// The next token that is not whitespace, or the end of the text.
    fn skip(&self, mut at: usize) -> usize {
        if !matches!(self.token(at).kind, TokenKind::Space | TokenKind::End) {
            at += 1;
        }
        while self.token(at).kind == TokenKind::Space {
            at += 1;
        }
        at
    }

    /// `cf_next_token()`: [`Writer::skip`], or `None` at the end of the text.
    fn next(&self, at: usize) -> Option<usize> {
        Some(self.skip(at)).filter(|&at| self.token(at).kind != TokenKind::End)
    }

    /// `cf_next_token()` and then `cf_token_is()`.
    fn next_is(&self, at: usize, text: &[u8]) -> Option<usize> {
        self.next(at).filter(|&at| self.token(at).text == text)
    }

    /// `gl_write_function_contents()`: writes the tokens from `at` up to the
    /// first `end` after it, and returns that one's index. The token at `at`
    /// is written whatever it is.
    fn contents(&mut self, mut at: usize, end: &[u8]) -> Result<usize, Error> {
        if self.nesting == MAX_NESTING {
            return Err(Error::NestedTooDeep);
        }
        self.nesting += 1;
        at = self.name_or_text(at)?;
        while self.token(at).kind != TokenKind::End {
            at += 1;
            let token = self.token(at);
            if token.text == end {
                break;
            }
            if token.kind == TokenKind::Punctuation {
                match token.text.first() {
                    Some(b'{') => at = self.contents(at, b"}")?,
                    Some(b'(') => at = self.contents(at, b")")?,
                    _ => {}
                }
                self.push(self.token(at).text)?;
            } else {
                at = self.name_or_text(at)?;
            }
        }
        self.nesting -= 1;
        Ok(at)
    }

    /// Writes one token, or the whole call when it starts one that GLSL
    /// writes in another way. Returns the last token it used.
    fn name_or_text(&mut self, at: usize) -> Result<usize, Error> {
        let token = self.token(at);
        if token.kind == TokenKind::Name {
            if let Some(glsl) = glsl_type(token.text) {
                self.push(glsl)?;
                return Ok(at);
            }
            if let Some(at) = self.intrinsic(at, token.text)? {
                return Ok(at);
            }
        }
        self.push(token.text)?;
        Ok(at)
    }

    /// `gl_write_intrinsic()`.
    ///
    /// `fmod` and `mod` differ for negative numbers. `clip`, `lit` and
    /// `log10` have no translation.
    fn intrinsic(&mut self, at: usize, name: &[u8]) -> Result<Option<usize>, Error> {
        let glsl = match name {
            b"atan2" => "atan",
            b"ddx" => "dFdx",
            b"ddy" => "dFdy",
            b"fmod" => "mod",
            b"frac" => "fract",
            b"lerp" => "mix",
            b"rsqrt" => "inversesqrt",
            // GLSL 330 has no fma().
            b"mad" => return self.operators(at, &[") * (", ") + ("]),
            b"mul" => return self.operators(at, &[") * ("]),
            b"saturate" => return self.saturate(at),
            b"sincos" => return self.sincos(at),
            _ => return self.texture(at, name),
        };
        self.push(glsl)?;
        Ok(Some(at))
    }

    /// `gl_write_mad()` and `gl_write_mul()`: the call's arguments with an
    /// operator between them. The first [`Writer::contents`] writes the call's
    /// own parenthesis.
    fn operators(&mut self, at: usize, operators: &[&str]) -> Result<Option<usize>, Error> {
        let Some(mut at) = self.next_is(at, b"(") else {
            return Ok(None);
        };
        self.push("(")?;
        for operator in operators {
            at = self.contents(at, b",")?;
            self.push(operator)?;
            at = self.skip(at);
        }
        at = self.contents(at, b")")?;
        self.push("))")?;
        Ok(Some(at))
    }

    /// `gl_write_saturate()`.
    fn saturate(&mut self, at: usize) -> Result<Option<usize>, Error> {
        let Some(at) = self.next_is(at, b"(") else {
            return Ok(None);
        };
        self.push("clamp")?;
        let at = self.contents(at, b")")?;
        self.push(", 0.0, 1.0)")?;
        Ok(Some(at))
    }

    /// `gl_write_sincos()`: a variable for the angle, then one assignment for
    /// each result.
    fn sincos(&mut self, at: usize) -> Result<Option<usize>, Error> {
        let Some(at) = self.next_is(at, b"(") else {
            return Ok(None);
        };
        let var = format!("sincos_var_internal_{}", self.next_sincos);
        self.next_sincos += 1;

        self.push(format!("float {var} = "))?;
        let at = self.contents(at, b",")?;
        self.push("); ")?;
        let Some(at) = self.next(at) else {
            return Ok(None);
        };
        let at = self.contents(at, b",")?;
        self.push(format!(" = sin({var}); "))?;
        let Some(at) = self.next(at) else {
            return Ok(None);
        };
        let at = self.contents(at, b")")?;
        self.push(format!(" = cos({var})"))?;
        Ok(Some(at))
    }

    /// `gl_write_texture_code()` with `gl_write_texture_call()`:
    /// `texture.Sample(sampler, texcoord)` and the like.
    fn texture(&mut self, at: usize, name: &[u8]) -> Result<Option<usize>, Error> {
        // The C looks only at the first parameter with this name.
        let Some(param) = self.shader.params.iter().position(|var| var.name == name) else {
            return Ok(None);
        };
        let var = self.shader.params[param];
        if !var.type_name.starts_with(b"texture") {
            return Ok(None);
        }
        let Some(method) = self.next_is(at, b".").and_then(|at| self.next(at)) else {
            return Ok(None);
        };
        let (function, sampled) = match self.token(method).text {
            b"Sample" | b"SampleBias" => ("texture", true),
            b"SampleGrad" => ("textureGrad", true),
            b"SampleLevel" => ("textureLod", true),
            b"Load" if var.type_name == b"texture3d" => ("obs_load_3d", false),
            b"Load" => ("obs_load_2d", false),
            _ => return Ok(None),
        };
        let Some(mut at) = self.next_is(method, b"(") else {
            return Ok(None);
        };
        if sampled {
            let Some((sampler, comma)) = self.sampler_argument(at) else {
                return Ok(None);
            };
            self.sampler_ids[param] = Some(sampler);
            at = comma;
        }

        self.push(function)?;
        self.push("(")?;
        self.push(var.name)?;
        self.push(", ")?;
        let Some(at) = self.next(at) else {
            return Ok(None);
        };
        let at = self.contents(at, b")")?;
        self.push(")")?;
        Ok(Some(at))
    }

    /// The sampler after the token at `at`, and the index of the comma after
    /// it.
    fn sampler_argument(&self, at: usize) -> Option<(usize, usize)> {
        let at = self.next(at)?;
        let name = self.token(at).text;
        let sampler = self.shader.samplers.iter().position(|s| *s == name)?;
        Some((sampler, self.next_is(at, b",")?))
    }

    /// `gl_write_main()`: the GLSL entry point, which copies the inputs into
    /// the parameter of the shader's own `main` and its result into the
    /// outputs.
    fn main(&mut self, main: &Func<'a>) -> Result<(), Error> {
        self.push("void main(void)\n{\n")?;
        for param in &main.params {
            self.push("\t")?;
            self.type_name(param.type_name)?;
            self.push(" ")?;
            self.push(param.name)?;
            self.push(";\n")?;
        }
        if main.mapping.is_none() {
            self.push("\t")?;
            self.push(main.return_type)?;
            self.push(" outputval;\n\n")?;
        }
        for param in &main.params {
            self.main_input(param, b"\t", b"inputval_")?;
        }

        self.push("\n\toutputval = _main_wrap(")?;
        for (i, param) in main.params.iter().enumerate() {
            if i > 0 {
                self.push(", ")?;
            }
            self.push(param.name)?;
        }
        self.push(");\n")?;

        // With a semantic, the call above already assigns the output.
        if main.mapping.is_none() {
            self.push("\n")?;
            self.main_output(&output_var(main), b"\t", b"")?;
        }
        self.push("}\n")
    }

    /// `gl_write_main_storage_assign()` for an input. `storage_var()` already
    /// refused a struct that contains itself.
    fn main_input(&mut self, var: &Var<'a>, dst: &[u8], src: &[u8]) -> Result<(), Error> {
        let dst = [dst, var.name].concat();
        if let Some(st) = self.find_struct(var.type_name) {
            let (dst, src) = ([&dst, &b"."[..]].concat(), [src, var.name, b"_"].concat());
            for member in &st.vars {
                self.main_input(member, &dst, &src)?;
            }
            return Ok(());
        }
        self.push(&dst)?;
        self.push(" = ")?;
        match var.mapping {
            Some(b"VERTEXID") => self.push("uint(gl_VertexID)")?,
            Some(b"POSITION") if self.stage == Stage::Pixel => self.push("gl_FragCoord")?,
            _ => {
                self.push(src)?;
                self.push(var.name)?;
            }
        }
        self.push(";\n")
    }

    /// `gl_write_main_storage_assign()` for an output, with
    /// `gl_write_main_interface_assign()`.
    fn main_output(&mut self, var: &Var<'a>, dst: &[u8], src: &[u8]) -> Result<(), Error> {
        let dst = [dst, var.name].concat();
        if let Some(st) = self.find_struct(var.type_name) {
            let (dst, src) = ([&dst, &b"_"[..]].concat(), [src, var.name, b"."].concat());
            for member in &st.vars {
                self.main_output(member, &dst, &src)?;
            }
            return Ok(());
        }
        if self.stage == Stage::Vertex && var.mapping == Some(b"POSITION") {
            self.push("\tgl_Position")?;
        } else {
            self.push(&dst)?;
        }
        self.push(" = ")?;
        self.push(src)?;
        self.push(var.name)?;
        self.push(";\n")
    }

    /// `gl_rename_attributes()`: numbers the attributes, so that the outputs
    /// of a vertex shader and the inputs of a pixel shader get the same names.
    fn rename_attributes(&mut self) {
        let (input_prefix, output_prefix) = match self.stage {
            Stage::Vertex => ("_input_attrib", "_vertex_shader_attrib"),
            Stage::Pixel => ("_vertex_shader_attrib", "_pixel_shader_attrib"),
        };
        let (mut inputs, mut outputs) = (0, 0);
        for attribute in &mut self.attributes {
            let (prefix, count) = if attribute.input {
                (input_prefix, &mut inputs)
            } else {
                (output_prefix, &mut outputs)
            };
            let name = format!("{prefix}{count}").into_bytes();
            *count += 1;
            self.glsl = replace_name(&self.glsl, &attribute.name, &name);
            attribute.name = name;
        }
    }
}

/// The variable that holds the result of `main`.
fn output_var<'a>(main: &Func<'a>) -> Var<'a> {
    Var {
        type_name: main.return_type,
        name: b"outputval",
        mapping: main.mapping,
        qualifier: Qualifier::None,
        array_count: 0,
    }
}

/// `dstr_replace()` for whole names: `text` with every `find` that is not
/// part of a longer name replaced, from left to right.
fn replace_name(text: &[u8], find: &[u8], with: &[u8]) -> Vec<u8> {
    let is_name = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
    let mut out = Vec::with_capacity(text.len());
    let (mut from, mut at) = (0, 0);
    while let Some(found) = text[at..]
        .windows(find.len())
        .position(|window| window == find)
    {
        let start = at + found;
        let end = start + find.len();
        let whole = !start
            .checked_sub(1)
            .and_then(|before| text.get(before))
            .is_some_and(is_name)
            && !text.get(end).is_some_and(is_name);
        if whole {
            out.extend_from_slice(&text[from..start]);
            out.extend_from_slice(with);
            from = end;
        }
        at = end;
    }
    out.extend_from_slice(&text[from..]);
    out
}
