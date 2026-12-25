//! Translates a shader with the original C and with the port, for the parity
//! tests and for the fuzz target `gl_shader_diff` (`rust/obs-codec/fuzz`),
//! which includes this file with `#[path]`.
//!
//! The C side is `gl_shader_parse()` on the C shader parser, lexer and
//! preprocessor. The Rust side is the port on the ones hybrid libobs has.

use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr;

use obs_c_oracle::gl_shaderparser as c;
use obs_c_oracle::shader_parser_blocks::oracle_shader_parser_blocks_free;
use obs_graphics::ffi::shader_parser::{
    self as parser, shader_func, shader_parser, shader_struct, shader_var,
};
use obs_graphics::ffi::shader_sampler_convert::shader_sampler;
use obs_util::ffi::cf_tokenizer::cf_token;
use obs_util::ffi::darray::darray;

#[path = "../../src/shader_parser.rs"]
pub mod port;

use port::{Error, Func, Qualifier, Shader, Stage, Struct, Token, TokenKind, Var};

pub const STAGES: [Stage; 2] = [Stage::Vertex, Stage::Pixel];

/// What a translation leaves for `gl_shader_init()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub glsl: String,
    /// Name, semantic, and whether it is an input.
    pub attributes: Vec<(String, String, bool)>,
    pub sampler_ids: Vec<Option<usize>>,
}

/// Why the Rust side has no translation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// `shader_parse()` found an error.
    Parse,
    Translate(Error),
}

/// One character per byte: unlike a UTF-8 conversion, this keeps every
/// difference and never fails.
fn string(bytes: &[u8]) -> String {
    bytes.iter().map(|&byte| char::from(byte)).collect()
}

/// # Safety
///
/// `p` is null or NUL-terminated, and lives as long as the result is used.
unsafe fn bytes<'a>(p: *const c_char) -> Option<&'a [u8]> {
    // SAFETY: the caller's contract.
    (!p.is_null()).then(|| unsafe { CStr::from_ptr(p) }.to_bytes())
}

/// # Safety
///
/// `da` holds `num` items of `T`, and lives as long as the result is used.
unsafe fn items<'a, T>(da: &darray) -> &'a [T] {
    if da.num == 0 {
        return &[];
    }
    // SAFETY: the caller's contract.
    unsafe { core::slice::from_raw_parts(da.array.cast::<T>(), da.num) }
}

/// The `shader_parser` that `shader_parse()` filled.
pub struct Parsed {
    sp: Box<shader_parser>,
    success: bool,
}

impl Parsed {
    pub fn new(text: &CStr) -> Self {
        // SAFETY: every field of shader_parser permits zero, which is what
        // shader_parser_init() leaves; the box does not move the parser.
        let mut sp: Box<shader_parser> = Box::new(unsafe { core::mem::zeroed() });
        // SAFETY: an initialized parser and NUL-terminated strings.
        let success =
            unsafe { parser::shader_parse(&raw mut *sp, text.as_ptr(), c"parity.effect".as_ptr()) };
        Self { sp, success }
    }

    /// The parsed shader, or `None` when the text has an error.
    pub fn shader(&self) -> Option<Shader<'_>> {
        if !self.success {
            return None;
        }
        // SAFETY: shader_parse() filled the arrays with items of these types.
        // Their strings are NUL-terminated and live as long as the parser.
        unsafe {
            let tokens = items::<cf_token>(&self.sp.cfp.pp.tokens);
            Some(Shader {
                tokens: tokens.iter().map(|token| Self::token(token)).collect(),
                params: Self::vars(&self.sp.params),
                structs: items::<shader_struct>(&self.sp.structs)
                    .iter()
                    .map(|st| Struct {
                        name: bytes(st.name).unwrap(),
                        vars: Self::vars(&st.vars),
                    })
                    .collect(),
                samplers: items::<shader_sampler>(&self.sp.samplers)
                    .iter()
                    .map(|sampler| bytes(sampler.name).unwrap())
                    .collect(),
                funcs: items::<shader_func>(&self.sp.funcs)
                    .iter()
                    .map(|func| Func {
                        name: bytes(func.name).unwrap(),
                        return_type: bytes(func.return_type).unwrap(),
                        mapping: bytes(func.mapping),
                        params: Self::vars(&func.params),
                        start: usize::try_from(
                            func.start.cast_const().offset_from(tokens.as_ptr()),
                        )
                        .unwrap(),
                    })
                    .collect(),
            })
        }
    }

    /// # Safety
    ///
    /// `token` is one of this parser's.
    unsafe fn token<'a>(token: &cf_token) -> Token<'a> {
        Token {
            kind: match token.r#type {
                0 => TokenKind::End,
                1 => TokenKind::Name,
                3 | 4 => TokenKind::Space,
                6 => TokenKind::Punctuation,
                2 | 5 => TokenKind::Literal,
                other => panic!("unknown token type {other}"),
            },
            text: if token.str.array.is_null() {
                &[]
            } else {
                // SAFETY: a token's text is len bytes of the lexer's text.
                unsafe { core::slice::from_raw_parts(token.str.array.cast(), token.str.len) }
            },
        }
    }

    /// # Safety
    ///
    /// `da` holds `struct shader_var` items of this parser.
    unsafe fn vars<'a>(da: &darray) -> Vec<Var<'a>> {
        // SAFETY: the caller's contract.
        unsafe { items::<shader_var>(da) }
            .iter()
            .map(|var| {
                // SAFETY: as above.
                let (type_name, name, mapping) =
                    unsafe { (bytes(var.r#type), bytes(var.name), bytes(var.mapping)) };
                let array_count = usize::try_from(var.array_count).unwrap();
                Var {
                    type_name: type_name.unwrap(),
                    name: name.unwrap(),
                    mapping,
                    qualifier: match var.var_type {
                        0 => Qualifier::None,
                        1 => Qualifier::InOut,
                        2 => Qualifier::Out,
                        3 => Qualifier::Uniform,
                        4 => Qualifier::Const,
                        other => panic!("unknown variable type {other}"),
                    },
                    array_count,
                }
            })
            .collect()
    }
}

impl Drop for Parsed {
    fn drop(&mut self) {
        // SAFETY: an initialized parser; everything in it came from bmalloc.
        unsafe { oracle_shader_parser_blocks_free((&raw mut *self.sp).cast()) };
    }
}

pub fn rust_translate(text: &CStr, stage: Stage) -> Result<Output, Failure> {
    let parsed = Parsed::new(text);
    let shader = parsed.shader().ok_or(Failure::Parse)?;
    let translation = port::translate(&shader, stage).map_err(Failure::Translate)?;
    Ok(Output {
        glsl: string(&translation.glsl),
        attributes: translation
            .attributes
            .iter()
            .map(|attr| (string(&attr.name), string(attr.mapping), attr.input))
            .collect(),
        sampler_ids: translation.sampler_ids,
    })
}

/// The C's result, or `None` where `gl_shader_parse()` returns false. Do not
/// call it when [`c_crashes`].
pub fn c_translate(text: &CStr, stage: Stage) -> Option<Output> {
    let ty: c_int = match stage {
        Stage::Vertex => 0,
        Stage::Pixel => 1,
    };
    // SAFETY: the parser is used on this thread only and freed once, after
    // its strings were copied.
    unsafe {
        let glsp: *mut c_void = c::oracle_gl_shaderparser_new(ty);
        let output = c::oracle_gl_shader_parse(glsp, text.as_ptr(), c"parity.effect".as_ptr())
            .then(|| c_output(glsp));
        c::oracle_gl_shaderparser_free(glsp);
        output
    }
}

/// # Safety
///
/// `glsp` holds a finished translation.
unsafe fn c_output(glsp: *const c_void) -> Output {
    // SAFETY: the getters write only through these pointers, and the strings
    // they give belong to glsp.
    unsafe {
        let mut len = 0;
        let glsl = c::oracle_gl_shaderparser_string(glsp, &raw mut len);
        let glsl = bytes(glsl).unwrap();
        assert_eq!(glsl.len(), len, "gl_string.len");

        let mut attributes = Vec::new();
        let (mut name, mut mapping, mut input) = (ptr::null(), ptr::null(), false);
        while c::oracle_gl_shaderparser_attrib(
            glsp,
            attributes.len(),
            &raw mut name,
            &raw mut mapping,
            &raw mut input,
        ) {
            attributes.push((
                string(bytes(name).unwrap()),
                string(bytes(mapping).unwrap()),
                input,
            ));
        }
        let mut sampler_ids = Vec::new();
        let mut id = 0;
        while c::oracle_gl_shaderparser_sampler_id(glsp, sampler_ids.len(), &raw mut id) {
            sampler_ids.push((id != usize::MAX).then_some(id));
        }
        Output {
            glsl: string(glsl),
            attributes,
            sampler_ids,
        }
    }
}

/// How the C fails on a shader. Worked out here from the parsed shader and
/// not from the port's answer, so that a port that refuses too much fails the
/// tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Crash {
    /// `strcmp(var->mapping, ...)` on a null string.
    NullSemantic,
    /// `gl_unwrap_storage_struct()` never ends.
    EndlessStruct,
    /// `main->params.array` is null.
    NoParameter,
}

pub fn c_crashes(shader: &Shader<'_>) -> Option<Crash> {
    fn declare(
        shader: &Shader<'_>,
        type_name: &[u8],
        mapping: Option<&[u8]>,
        open: &mut Vec<Vec<u8>>,
    ) -> Option<Crash> {
        let Some(st) = shader.structs.iter().find(|st| st.name == type_name) else {
            return mapping.is_none().then_some(Crash::NullSemantic);
        };
        if open.iter().any(|name| name == type_name) {
            return Some(Crash::EndlessStruct);
        }
        open.push(type_name.to_vec());
        let crash = st
            .vars
            .iter()
            .find_map(|var| declare(shader, var.type_name, var.mapping, open));
        open.pop();
        crash
    }

    let main = shader.funcs.iter().find(|func| func.name == b"main")?;
    main.params
        .iter()
        .find_map(|var| declare(shader, var.type_name, var.mapping, &mut Vec::new()))
        .or_else(|| declare(shader, main.return_type, main.mapping, &mut Vec::new()))
        .or_else(|| main.params.is_empty().then_some(Crash::NoParameter))
}

/// Where the port writes other GLSL than the C on purpose (#7835).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fixes {
    /// An attribute's name is part of a longer name, which the C's rename
    /// changes too.
    pub names: bool,
    /// An array parameter, which the C declares without its count.
    pub arrays: bool,
    /// A parameter of `main` that the C declares with its HLSL type, or does
    /// not fill from the inputs because it is not the first one.
    pub main_params: bool,
}

/// What [`check`] compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    /// Both sides translated it.
    Translated,
    /// Both sides translated it, and the port's GLSL is the C's once the C's
    /// faults are put back in.
    Fixed(Fixes),
    /// Both sides refused it.
    Refused,
    /// The C would crash, and the port gave the result it documents.
    Crash(Crash),
    /// The shader is over one of the port's limits. The C was not run.
    OverLimit,
}

fn is_name(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// `text` with every whole name `find` replaced.
fn replace_name(text: &str, find: &str, with: &str) -> String {
    let (bytes, mut out, mut from) = (text.as_bytes(), String::new(), 0);
    let mut at = 0;
    while let Some(found) = text[at..].find(find) {
        let start = at + found;
        let end = start + find.len();
        let whole = (start == 0 || !is_name(bytes[start - 1]))
            && bytes.get(end).is_none_or(|&byte| !is_name(byte));
        if whole {
            out.push_str(&text[from..start]);
            out.push_str(with);
            from = end;
        }
        at = end;
    }
    out + &text[from..]
}

/// The names the attributes have before the rename: what
/// `gl_write_storage_var()` declares, in its order.
fn given_names(shader: &Shader<'_>, stage: Stage) -> Vec<String> {
    fn walk(
        shader: &Shader<'_>,
        stage: Stage,
        var: &Var<'_>,
        input: bool,
        prefix: &str,
        names: &mut Vec<String>,
    ) {
        let name = format!("{prefix}{}", string(var.name));
        if let Some(st) = shader.structs.iter().find(|st| st.name == var.type_name) {
            for member in &st.vars {
                walk(shader, stage, member, input, &format!("{name}_"), names);
            }
            return;
        }
        let built_in = match (var.mapping, input) {
            (Some(b"VERTEXID"), input) => input,
            (Some(b"POSITION"), true) => stage == Stage::Pixel,
            (Some(b"POSITION"), false) => stage == Stage::Vertex,
            _ => false,
        };
        if !built_in {
            names.push(name);
        }
    }

    let main = shader
        .funcs
        .iter()
        .find(|func| func.name == b"main")
        .unwrap();
    let mut names = Vec::new();
    for param in &main.params {
        walk(shader, stage, param, true, "inputval_", &mut names);
    }
    let output = Var {
        type_name: main.return_type,
        name: b"outputval",
        mapping: main.mapping,
        qualifier: Qualifier::None,
        array_count: 0,
    };
    walk(shader, stage, &output, false, "", &mut names);
    names
}

/// How many inputs a parameter of this type is: one, or those of its struct.
fn leaves(shader: &Shader<'_>, type_name: &[u8]) -> usize {
    shader
        .structs
        .iter()
        .find(|st| st.name == type_name)
        .map_or(1, |st| {
            st.vars
                .iter()
                .map(|var| leaves(shader, var.type_name))
                .sum()
        })
}

/// The port's result with the C's faults put back in, and which ones that
/// changed. Only for a shader the C does not crash on.
fn as_c(rust: &Output, shader: &Shader<'_>, stage: Stage) -> (Output, Fixes) {
    let mut c = rust.clone();
    let mut fixes = Fixes::default();

    // `main` is written last. The C declares its parameters with their HLSL
    // types, then the output, then fills only the first parameter, one line
    // for each input.
    let main = shader
        .funcs
        .iter()
        .find(|func| func.name == b"main")
        .unwrap();
    let at = c.glsl.rfind("void main(void)\n{\n").unwrap() + "void main(void)\n{\n".len();
    let lines = c.glsl[at..].split_inclusive('\n').collect::<Vec<_>>();
    let mut written = Vec::new();
    for (param, line) in main.params.iter().zip(&lines) {
        written.push(format!(
            "\t{} {};\n",
            string(param.type_name),
            string(param.name)
        ));
        fixes.main_params |= *line != written.last().unwrap();
    }
    let mut next = main.params.len();
    if main.mapping.is_none() {
        written.extend(lines[next..next + 2].iter().map(|line| (*line).to_owned()));
        next += 2;
    }
    let mut filled = main
        .params
        .iter()
        .map(|param| leaves(shader, param.type_name));
    let first = filled.next().unwrap_or(0);
    written.extend(
        lines[next..next + first]
            .iter()
            .map(|line| (*line).to_owned()),
    );
    let others = filled.sum::<usize>();
    fixes.main_params |= others > 0;
    written.extend(
        lines[next + first + others..]
            .iter()
            .map(|line| (*line).to_owned()),
    );
    c.glsl.truncate(at);
    c.glsl.extend(written);

    // The C renames by text, so an earlier attribute's rename also changes
    // a longer name that starts with it. Back to the given names, then the
    // C's renames. This assumes that the shader's own text has none of the
    // final names.
    let given = given_names(shader, stage);
    assert_eq!(given.len(), c.attributes.len(), "{given:?}");
    let before = c.glsl.clone();
    for (name, (attribute, ..)) in given.iter().zip(&rust.attributes) {
        c.glsl = replace_name(&c.glsl, attribute, name);
    }
    for (name, (attribute, ..)) in given.iter().zip(&rust.attributes) {
        c.glsl = c.glsl.replace(name.as_str(), attribute);
    }
    fixes.names = c.glsl != before;

    // The parameters come first, each on its own line.
    for param in shader.params.iter().filter(|param| param.array_count > 0) {
        let name = string(param.name);
        let array = format!(" {name}[{}];\n", param.array_count);
        let at = c.glsl.find(&array).unwrap();
        c.glsl
            .replace_range(at..at + array.len(), &format!(" {name};\n"));
        fixes.arrays = true;
    }

    (c, fixes)
}

/// Compares both sides on `text`. `Err` says how they differ.
pub fn check(text: &CStr, stage: Stage) -> Result<Case, String> {
    let rust = rust_translate(text, stage);
    let parsed = Parsed::new(text);
    let shader = parsed.shader();
    let crash = shader.as_ref().and_then(|shader| c_crashes(shader));
    let differ = |c: &dyn core::fmt::Debug| {
        Err(format!(
            "{stage:?}\n--- shader\n{}\n--- C\n{c:#?}\n--- Rust\n{rust:#?}",
            string(text.to_bytes())
        ))
    };
    match (&rust, crash) {
        (Err(Failure::Translate(Error::NestedTooDeep | Error::TooLarge)), _) => {
            return Ok(Case::OverLimit);
        }
        (Err(Failure::Translate(Error::MissingSemantic(_))), Some(Crash::NullSemantic))
        | (Err(Failure::Translate(Error::RecursiveStruct(_))), Some(Crash::EndlessStruct))
        | (Ok(_), Some(Crash::NoParameter)) => return Ok(Case::Crash(crash.unwrap())),
        (_, Some(crash)) => return differ(&crash),
        _ => {}
    }
    let c = c_translate(text, stage);
    match (&rust, &c, &shader) {
        (Ok(rust), Some(c), _) if rust == c => Ok(Case::Translated),
        (Ok(rust), Some(c), Some(shader)) => match as_c(rust, shader, stage) {
            (as_c, fixes) if as_c == *c && fixes != Fixes::default() => Ok(Case::Fixed(fixes)),
            _ => differ(&c),
        },
        (Err(Failure::Parse | Failure::Translate(Error::NoMain)), None, _) => Ok(Case::Refused),
        _ => differ(&c),
    }
}
