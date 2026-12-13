//! Tier 2 layouts and Tier 3 original-C parity for the shader parser's
//! entry, parameter and function steps (`libobs/graphics/shader-parser.c.h`,
//! `obs_graphics::ffi::shader_parser::shader_parse`).
//!
//! Each side lexes and preprocesses the same text itself (the oracle with
//! the C lexer and preprocessor, the shim through libobs's, which are
//! obs-util's Rust here as in the hybrid libobs) and walks its own tokens
//! with `shader_parse()`. The tokens both sides made, where the cursor
//! stopped, the return value, and every parameter, function (with its
//! `start`/`end` positions), struct and sampler they pushed (each field,
//! strings, darray counts and capacities, value bytes) and every error
//! (text, file, row, column, level) must match. A null parser is not
//! compared: the shim returns `false` where the C dereferences it.
//! Texts hold no `#`: the preprocessor's directives are not this walk's
//! (each side gets the same tokens either way).

use core::ffi::{CStr, c_char};
use core::mem::{align_of, offset_of, size_of};
use std::ffi::CString;

use obs_c_oracle::shader_parse as c;
use obs_c_oracle::shader_parser_blocks as free;
use obs_graphics::ffi::shader_parser::{
    self as rs, shader_func, shader_parser, shader_struct, shader_var,
};
use obs_graphics::ffi::shader_sampler_convert::shader_sampler;
use obs_util::ffi::cf_tokenizer::cf_token;
use obs_util::ffi::darray::darray;
use obs_util::ffi::lexer::error_item;
use proptest::prelude::*;

#[test]
fn shader_func_layout() {
    let rust = [
        size_of::<shader_func>(),
        align_of::<shader_func>(),
        offset_of!(shader_func, name),
        offset_of!(shader_func, return_type),
        offset_of!(shader_func, mapping),
        offset_of!(shader_func, params),
        offset_of!(shader_func, start),
        offset_of!(shader_func, end),
    ];
    let mut oracle = [0usize; 16];
    // SAFETY: the oracle writes fewer than 16 values.
    let n = unsafe { c::oracle_shader_parse_layout(oracle.as_mut_ptr()) };
    assert_eq!(&rust[..], &oracle[..n]);
}

/// A `shader_parser` one side parsed `text` into.
struct Parsed {
    sp: Box<shader_parser>,
    ret: bool,
}

impl Parsed {
    /// `None` when the text has a NUL.
    fn new(text: &CStr, oracle: bool) -> Option<Self> {
        // SAFETY: every field of shader_parser permits zero, exactly what
        // shader_parser_init leaves (its inits all zero), and the box stays
        // put.
        let mut sp: Box<shader_parser> = Box::new(unsafe { core::mem::zeroed() });
        let file = c"parity";
        // SAFETY: an initialized parser and a NUL-terminated text.
        let ret = unsafe {
            if oracle {
                c::oracle_shader_parse((&raw mut *sp).cast(), text.as_ptr(), file.as_ptr())
            } else {
                rs::shader_parse(&raw mut *sp, text.as_ptr(), file.as_ptr())
            }
        };
        Some(Self { sp, ret })
    }
}

impl Drop for Parsed {
    fn drop(&mut self) {
        // SAFETY: an initialized parser; shader_parser_free frees what
        // either side pushed (all bmalloc'd).
        unsafe { free::oracle_shader_parser_blocks_free((&raw mut *self.sp).cast()) };
    }
}

fn text(p: *const c_char) -> String {
    if p.is_null() {
        "(null)".into()
    } else {
        // SAFETY: every non-null string here is NUL-terminated.
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }
}

fn shape(da: &darray) -> String {
    format!(
        "[{} of {}{}]",
        da.num,
        da.capacity,
        if da.array.is_null() { " null" } else { "" }
    )
}

/// # Safety
///
/// `da` is a darray of `T` holding `num` items.
unsafe fn items<T>(da: &darray) -> &[T] {
    if da.num == 0 {
        return &[];
    }
    // SAFETY: the caller's contract.
    unsafe { core::slice::from_raw_parts(da.array.cast::<T>(), da.num) }
}

/// A `shader_var`'s fields, its value bytes one by one.
///
/// # Safety
///
/// `var` holds strings that are null or NUL-terminated and a darray of
/// bytes.
unsafe fn var_line(prefix: &str, var: &shader_var) -> String {
    let mut out = format!(
        "{prefix}{} {} : {} kind {} count {} gl {} default {}",
        text(var.r#type),
        text(var.name),
        text(var.mapping),
        var.var_type,
        var.array_count,
        var.gl_sampler_id,
        shape(&var.default_val)
    );
    // SAFETY: the caller's contract.
    for b in unsafe { items::<u8>(&var.default_val) } {
        out += &format!(" {b:02x}");
    }
    out += "\n";
    out
}

/// Everything either side leaves in the parser, one line each.
fn snapshot(p: &Parsed) -> String {
    let sp = &*p.sp;
    // SAFETY: either side lexed this parser: its token array holds
    // `tokens.num` tokens and cur_token is inside it.
    let tokens = unsafe { items::<cf_token>(&sp.cfp.pp.tokens) };
    let base = sp.cfp.pp.tokens.array.cast::<cf_token>();
    let at = if sp.cfp.cur_token.is_null() || sp.cfp.pp.tokens.array.is_null() {
        0
    } else {
        // SAFETY: cur_token points into the token array.
        unsafe { sp.cfp.cur_token.offset_from(base) as usize }
    };
    if !p.ret {
        return format!("ret false tokens {} at {at}\n", tokens.len());
    }

    let mut out = format!(
        "ret true tokens {} at {at}\nparams {} funcs {}\nsamplers {}\nstructs {}\n",
        tokens.len(),
        shape(&sp.params),
        shape(&sp.funcs),
        shape(&sp.samplers),
        shape(&sp.structs)
    );

    // SAFETY: as in var_line; the funcs and params darrays hold their C
    // item types.
    unsafe {
        for func in items::<shader_func>(&sp.funcs) {
            let start = if func.start.is_null() {
                usize::MAX
            } else {
                func.start.offset_from(base) as usize
            };
            let end = if func.end.is_null() {
                usize::MAX
            } else {
                func.end.offset_from(base) as usize
            };
            out += &format!(
                "func {} -> {} : {} params {} start {start} end {end}\n",
                text(func.name),
                text(func.return_type),
                text(func.mapping),
                shape(&func.params),
            );
            for var in items::<shader_var>(&func.params) {
                out += &var_line("  param ", var);
            }
        }
        for var in items::<shader_var>(&sp.params) {
            out += &var_line("var ", var);
        }
        for ss in items::<shader_sampler>(&sp.samplers) {
            out += &format!(
                "sampler {} states {} values {}\n",
                text(ss.name),
                shape(&ss.states),
                shape(&ss.values)
            );
            for (state, value) in items::<*mut c_char>(&ss.states)
                .iter()
                .zip(items::<*mut c_char>(&ss.values))
            {
                out += &format!("  {} = {}\n", text(*state), text(*value));
            }
        }
        for st in items::<shader_struct>(&sp.structs) {
            out += &format!("struct {} vars {}\n", text(st.name), shape(&st.vars));
            for var in items::<shader_var>(&st.vars) {
                out += &var_line("  var ", var);
            }
        }
        for e in items::<error_item>(&sp.cfp.error_list.errors) {
            out += &format!(
                "error {}:{}:{} {} {}\n",
                text(e.file),
                e.row,
                e.column,
                e.level,
                text(e.error)
            );
        }
    }
    out
}

/// Both sides on `text`. `None` when it holds a NUL.
fn run(text: &str) -> Option<(String, String)> {
    let text = CString::new(text).ok()?;
    let oracle = Parsed::new(&text, true)?;
    let shim = Parsed::new(&text, false)?;
    Some((snapshot(&oracle), snapshot(&shim)))
}

fn check(text: &str) -> Result<(), TestCaseError> {
    if let Some((oracle, shim)) = run(text) {
        prop_assert_eq!(oracle, shim, "text {:?}", text);
    }
    Ok(())
}

/// Whole shaders: the shapes the graphics backends hand `shader_parse()`,
/// after the effect parser took them out of a shader block (the same
/// declarations `libobs/data/default.effect`'s blocks hold), then one
/// construct per case.
const FIXED: &[&str] = &[
    "uniform float4x4 ViewProj;\nuniform float multiplier;\n\nstruct VertInOut {\n\tfloat4 pos : POSITION;\n\tfloat2 uv : TEXCOORD0;\n};\n\nVertInOut VSDefault(VertInOut vert_in)\n{\n\tVertInOut vert_out;\n\tvert_out.pos = mul(vert_in.pos, ViewProj);\n\tvert_out.uv = vert_in.uv;\n\treturn vert_out;\n}\n",
    "uniform texture2d image;\nsampler_state def_sampler {\n\tFilter   = Linear;\n\tAddressU = Clamp;\n\tAddressV = Clamp;\n};\nfloat4 PSDrawBare(VertInOut vert_in) : TARGET\n{\n\treturn image.Sample(def_sampler, vert_in.uv);\n}\n",
    "uniform float4 rgba;\nfloat4 PSDrawAlphaDivide(float4 col)\n{\n\trgba.rgb *= (rgba.a > 0.) ? (1. / rgba.a) : 0.;\n\treturn rgba;\n}\n",
    "uniform float4x4 m4x4 = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16};\nuniform float3 v3 = {-1.5, 0, 2.};\nuniform float f = -1.5;\nuniform int i = -42;\nuniform int i2 = 7;\nuniform float2x3 m23 = {1,2,3,4,5,6};",
    "uniform float a[4];\nuniform float b[4] = {1, 2, 3, 4};\nuniform int c[2] = {3, 4};\nuniform float4 d[2];",
    "const float k = 1.0;\nuniform bool flag;\nstatic float s = 2.0;",
    "float4 f(in float4 a, inout float3 b, out float2 c, uniform float d, float e : TEXCOORD0) : COLOR { return a; }",
    "float4 g(float a,\n\tfloat b /* two */, // one\n\tfloat c) : TARGET { return float4(a, b, c, 1); }",
    "void h() { }",
    "float4 empty() {\n}\nfloat4 empty2() {\n}",
    "float4 main(float2 uv : TEXCOORD0) : SV_Target { { nested; } { more; } return float4(uv, 0, 1); }",
    // errors the walk reports itself
    "const uniform float f(float a) { return a; }",
    "const const float f = 1;",
    "uniform uniform float f;",
    "float5 v = {1,2,3,4,5};",
    "float1x5 m = {1,2,3,4,5};",
    "uniform float1x r = {1}; uniform float s = 2;",
    "float4 v = {1,2,3};",
    "float4 v = 1;",
    "int i = 1.5;",
    "bool b = true;",
    "texture2d t = 1;",
    "float4 v = {-1, -2, -3, -4};",
    "float4 v = {1 2};",
    "float4 v = {1,2,3,4}",
    "uniform float a[4 = {1};",
    "uniform float a[x] = {1};",
    "float4 f(float a { return a; }",
    "float4 f(float a) : T { return a; }",
    "float4 f(float a) return a; }",
    "float4 f( { return 1; }",
    "float4 f() : { return 1; }",
    "float4 f() : T { return 1; ",
    "{ unexpected; }",
    "{ unexpected; ",
    "struct S { float a; }\nuniform float b;",
    "sampler_state s { Filter = Linear; };\nuniform float b;",
    "; ; ;\nuniform float a;",
    "uniform float a;\r\nuniform float b;\r\n",
    "not a shader at all",
    "float",
    "float f",
    "float f(",
    "float f()",
    "float f() {",
    "float f() { }",
    "float f() { } float g() { }",
];

#[test]
fn fixed_texts() {
    for text in FIXED {
        check(text).unwrap();
    }
}

#[test]
fn fixed_texts_cut_short() {
    // Every prefix of every text: the end of the text at each step of the
    // walk.
    for text in FIXED {
        for end in 1..text.len() {
            if text.is_char_boundary(end) {
                check(&text[..end]).unwrap();
            }
        }
    }
}

#[test]
fn null_parser() {
    // SAFETY: a null parser returns false before reading anything.
    let ret =
        unsafe { rs::shader_parse(core::ptr::null_mut(), c"float a;".as_ptr(), c"x".as_ptr()) };
    assert!(!ret);
}

fn soup() -> impl Strategy<Value = String> {
    let word = prop::sample::select(vec![
        "struct",
        "sampler_state",
        "S",
        "s",
        "Filter",
        "Linear",
        "float",
        "float2",
        "float2x2",
        "float5",
        "int",
        "texture2d",
        "a",
        "b",
        "main",
        "POSITION",
        "TARGET",
        "in",
        "inout",
        "out",
        "uniform",
        "const",
        "1",
        "-2",
        "0.5",
        "\"x\"",
        "'y'",
        "=",
        ";",
        ":",
        "{",
        "}",
        "(",
        ")",
        "[",
        "]",
        ",",
        "-",
        " ",
        "\n",
        "\t",
        "\r\n",
        "//c\n",
        "/*c*/",
    ]);
    prop::collection::vec(word, 0..32).prop_map(|words| words.concat())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(512)))]

    #[test]
    fn random_shaders(body in soup()) {
        check(&body)?;
    }
}
