//! Tier 1: the effect parser's function parser and its lookups of
//! `libobs/graphics/effect-parser-funcs.c.h`, in
//! `obs_graphics::effect_parser::funcs`.
//!
//! `signatures`, `bodies`, `deps`, `eof`, `keywords` and `mixed` port
//! `test/cmocka/test_effect_parser_funcs.c` one to one: the same texts, in
//! the same groups, with its comments, behind the same `{}` guard line, and
//! the same expectations, written as its `dump_parser()` writes them. That
//! test runs the C `ep_parse()`; [`Ep`] runs the ported entry point
//! ([`parse`]) over the shader parser's Tier 1 tokens
//! (`super::shader_parser`: obs-util's port of the C lexer, and
//! `cf_adderror`'s text at the token's place), with the ported struct,
//! sampler-state, technique and param parsers, and the function parser and
//! specifier check under test. The C test's last line, the allocations
//! still held after `ep_free()` (`leaked 0` in every case), has no
//! counterpart here and is left out of each expectation.
//!
//! `edge_*` add what the C test leaves out: the text ending inside a body
//! (the one intentional difference: the C steps past the terminator, the
//! port stops on it), the codes of the specifier check, and the lookups'
//! first-match rules.

use core::ffi::CStr;

use obs_graphics::effect_parser::entry::{EntryModel, Specifiers, parse};
use obs_graphics::effect_parser::funcs::{
    DepName, Func, FuncNames, check_for_keyword, get_func_token, get_param_token, get_sampler,
    get_sampler_token, get_struct, get_struct_token, parse_function,
};
use obs_graphics::effect_parser::writer::VarType;
use obs_graphics::effect_parser::{
    BlockError, Param, Sampler, Struct, parse_param, parse_sampler_state, parse_struct,
    parse_technique,
};
use obs_graphics::shader_parser::Tokens;

use super::shader_parser::{LexTokens, check};

const PARSE_SUCCESS: i32 = 0;
const PARSE_CONTINUE: i32 = -1;
const PARSE_EOF: i32 = -5;

/// The parser `ep_parse()` fills: the tokens and errors, and what the
/// child parsers kept.
struct Ep {
    t: LexTokens,
    structs: Vec<Struct>,
    samplers: Vec<Sampler>,
    params: Vec<Param>,
    funcs: Vec<Func>,
}

impl Ep {
    fn new(text: &str) -> Self {
        Self {
            t: LexTokens::new(text),
            structs: Vec::new(),
            samplers: Vec::new(),
            params: Vec::new(),
            funcs: Vec::new(),
        }
    }
}

impl Tokens for Ep {
    type Mark = usize;

    fn kind(&self) -> i32 {
        self.t.kind()
    }

    fn text(&self) -> &[u8] {
        self.t.text()
    }

    fn advance(&mut self) {
        self.t.advance();
    }

    fn mark(&self) -> usize {
        self.t.mark()
    }

    fn reset(&mut self, mark: usize) {
        self.t.reset(mark);
    }

    fn add_error(&mut self, error: BlockError) {
        self.t.add_error(error);
    }

    fn pass_pair(&mut self) -> bool {
        self.t.pass_pair()
    }
}

impl FuncNames for Ep {
    fn struct_count(&self) -> usize {
        self.structs.len()
    }

    fn struct_name(&self, i: usize) -> &[u8] {
        &self.structs[i].name
    }

    fn sampler_count(&self) -> usize {
        self.samplers.len()
    }

    fn sampler_name(&self, i: usize) -> &[u8] {
        &self.samplers[i].name
    }

    fn func_count(&self) -> usize {
        self.funcs.len()
    }

    fn func_name(&self, i: usize) -> &[u8] {
        &self.funcs[i].name
    }

    fn param_count(&self) -> usize {
        self.params.len()
    }

    fn param_name(&self, i: usize) -> &[u8] {
        &self.params[i].name
    }
}

impl EntryModel for Ep {
    type Name = ();

    /// The C test's `gs_preprocessor_name()`: `NULL`.
    fn preprocessor_name(&mut self) -> Option<()> {
        None
    }

    fn add_def(&mut self, (): ()) {
        unreachable!("no preprocessor name");
    }

    fn set_effect(&mut self) {}

    /// The text was lexed by [`LexTokens::new`].
    fn parse_text(&mut self) -> bool {
        true
    }

    fn has_token(&self) -> bool {
        true
    }

    fn parse_struct(&mut self) {
        if let Some(s) = parse_struct(&mut self.t) {
            self.structs.push(s);
        }
    }

    fn parse_technique(&mut self) {
        let _ = parse_technique(&mut self.t);
    }

    fn parse_sampler_state(&mut self) {
        if let Some(s) = parse_sampler_state(&mut self.t) {
            self.samplers.push(s);
        }
    }

    fn check_for_keyword(&mut self, keyword: &'static CStr, val: &mut bool) -> i32 {
        check_for_keyword(&mut self.t, keyword, val)
    }

    fn parse_function(&mut self, type_name: Vec<u8>, name: Vec<u8>) {
        if let Some(func) = parse_function(self, type_name, name) {
            self.funcs.push(func);
        }
    }

    fn parse_param(&mut self, type_name: Vec<u8>, name: Vec<u8>, specifiers: Specifiers) {
        if let Some(param) = parse_param(
            &mut self.t,
            type_name,
            name,
            specifiers.is_property,
            specifiers.is_const,
            specifiers.is_uniform,
        ) {
            self.params.push(param);
        }
    }

    /// An error at level 0 (`LEX_ERROR`) in the list.
    fn has_errors(&self) -> bool {
        self.t
            .errors
            .iter()
            .any(|e| e.split(' ').nth(2) == Some("0"))
    }

    fn compile(&mut self) -> bool {
        unreachable!("the guard line's error keeps ep_compile() from running")
    }
}

fn s(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// `var_type_name`.
fn var_type_name(var_type: VarType) -> &'static str {
    match var_type {
        VarType::In => "in",
        VarType::InOut => "inout",
        VarType::Out => "out",
        VarType::Uniform => "uniform",
    }
}

/// The string a dependency entry points at.
fn dep_text(ep: &Ep, func: &Func, dep: DepName) -> String {
    s(match dep {
        DepName::RetType => &func.ret_type,
        DepName::VarType(i) => &func.param_vars[i].type_name,
        DepName::Struct(i) => &ep.structs[i].name,
        DepName::Func(i) => &ep.funcs[i].name,
        DepName::Sampler(i) => &ep.samplers[i].name,
        DepName::Param(i) => &ep.params[i].name,
    })
}

/// `dump_names`.
fn names(ep: &Ep, func: &Func, label: &str, deps: &[DepName]) -> String {
    let list: Vec<String> = deps.iter().map(|&d| dep_text(ep, func, d)).collect();
    format!(" {label}={}", list.join(","))
}

/// `dump_contents`.
fn contents(body: &[u8]) -> String {
    let mut out = String::new();
    for &c in body {
        match c {
            b'\n' => out += "\\n",
            b'\t' => out += "\\t",
            c => out.push(char::from(c)),
        }
    }
    out
}

/// `dump_func`.
fn func_text(ep: &Ep, func: &Func) -> String {
    let mut out = format!("func {} {}", s(&func.ret_type), s(&func.name));
    if let Some(mapping) = &func.mapping {
        out += &format!(" : {}", s(mapping));
    }
    out += "\n";
    for var in &func.param_vars {
        out += &format!(
            "  var {} {} {}",
            var_type_name(var.var_type),
            s(&var.type_name),
            s(&var.name)
        );
        if let Some(mapping) = &var.mapping {
            out += &format!(" : {}", s(mapping));
        }
        out += "\n";
    }
    out += &format!("  body {}\n", contents(&func.contents));
    out += "  deps";
    out += &names(ep, func, "struct", &func.struct_deps);
    out += &names(ep, func, "func", &func.func_deps);
    out += &names(ep, func, "sampler", &func.sampler_deps);
    out += &names(ep, func, "param", &func.param_deps);
    out + "\n"
}

/// `dump_parser`.
fn dump(ep: &Ep) -> String {
    let mut out = String::new();
    for st in &ep.structs {
        out += &format!("struct {}\n", s(&st.name));
    }
    for sampler in &ep.samplers {
        out += &format!("sampler {}\n", s(&sampler.name));
    }
    for param in &ep.params {
        out += &format!("param {} {}\n", s(&param.type_name), s(&param.name));
    }
    for func in &ep.funcs {
        out += &func_text(ep, func);
    }
    for error in &ep.t.errors {
        out += error;
        out += "\n";
    }
    out
}

/// `check_cases()` for one text: parse it behind the guard line, then
/// write out what the parser kept.
fn run(text: &str) -> String {
    let mut ep = Ep::new(&format!("{{}}\n{text}"));
    let mut out = String::new();
    if parse(&mut ep) {
        out += "ok 1 (the guard error is missing)\n";
    }
    out + &dump(&ep)
}

pub(super) const SIGNATURES: &[(&str, &str)] = &[
    (
        "float4 f() { return 1; }",
        "func float4 f\n  body { return 1; }\n  deps struct= func= sampler= param=\nerror 1:1 0 Unexpected code segment\n",
    ),
    // Whitespace before the ')' is skipped by the peek.
    (
        "float4 f( ) { }",
        "func float4 f\n  body { }\n  deps struct= func= sampler= param=\nerror 1:1 0 Unexpected code segment\n",
    ),
    (
        "void f(float a) {}",
        "func void f\n  var in float a\n  body {}\n  deps struct= func= sampler= param=\nerror 1:1 0 Unexpected code segment\n",
    ),
    (
        "float4 f(in float a, inout float b, out float c, uniform float d) {}",
        "func float4 f\n  var in float a\n  var inout float b\n  var out float c\n  var uniform float d\n  body {}\n  deps struct= func= sampler= param=\nerror 1:1 0 Unexpected code segment\n",
    ),
    (
        "float4 f(float4 pos : POSITION, float2 uv : TEXCOORD0) : TARGET { return pos; }",
        "func float4 f : TARGET\n  var in float4 pos : POSITION\n  var in float2 uv : TEXCOORD0\n  body { return pos; }\n  deps struct= func= sampler= param=\nerror 1:1 0 Unexpected code segment\n",
    ),
    // Each param takes at most one of the four keywords: the second is read
    // as its type, the type as its name, and the name is a syntax error. The
    // next param then fails on the ')', whose skip to a ')' starts after it,
    // so the function and the rest of the text are dropped (characterized,
    // not endorsed).
    (
        "float4 f(in out float a) {}",
        "error 1:1 0 Unexpected code segment\nerror 2:23 0 Syntax error\nerror 2:24 0 Expected 'type'\nerror 2:28 0 Unexpected EOF\n",
    ),
    (
        "float4 f(in in float a) {}",
        "error 1:1 0 Unexpected code segment\nerror 2:22 0 Syntax error\nerror 2:23 0 Expected 'type'\nerror 2:27 0 Unexpected EOF\n",
    ),
    (
        "float4 f(uniform inout float a) {}",
        "error 1:1 0 Unexpected code segment\nerror 2:30 0 Syntax error\nerror 2:31 0 Expected 'type'\nerror 2:35 0 Unexpected EOF\n",
    ),
    // A ',' before the ')' starts a param that fails on the ')', with the
    // same skip past it (characterized, not endorsed).
    (
        "float4 f(float a,) {}",
        "error 1:1 0 Unexpected code segment\nerror 2:18 0 Expected 'type'\nerror 2:22 0 Unexpected EOF\n",
    ),
    // An error before the ')' skips to it, and the function is kept without
    // that param.
    (
        "float4 f(,float a) {}",
        "func float4 f\n  body {}\n  deps struct= func= sampler= param=\nerror 1:1 0 Unexpected code segment\nerror 2:10 0 Expected 'type'\n",
    ),
    // A token that is neither ',' nor ')' after a param is reported, and the
    // next param starts after it (here failing on the ')' as above).
    (
        "float4 f(float a b) {}",
        "error 1:1 0 Unexpected code segment\nerror 2:18 0 Syntax error\nerror 2:19 0 Expected 'type'\nerror 2:23 0 Unexpected EOF\n",
    ),
    (
        "float4 f(float a b c) {}",
        "error 1:1 0 Unexpected code segment\nerror 2:18 0 Syntax error\nerror 2:21 0 Expected 'name'\nerror 2:25 0 Unexpected EOF\n",
    ),
    (
        "float4 f(uniform) {}",
        "error 1:1 0 Unexpected code segment\nerror 2:17 0 Expected 'type'\nerror 2:21 0 Unexpected EOF\n",
    ),
    (
        "float4 f(float) {}",
        "error 1:1 0 Unexpected code segment\nerror 2:15 0 Expected 'name'\nerror 2:19 0 Unexpected EOF\n",
    ),
    (
        "float4 f(float 1) {}",
        "func float4 f\n  body {}\n  deps struct= func= sampler= param=\nerror 1:1 0 Unexpected code segment\nerror 2:16 0 Expected 'name'\n",
    ),
    (
        "float4 f(1 a) {}",
        "func float4 f\n  body {}\n  deps struct= func= sampler= param=\nerror 1:1 0 Unexpected code segment\nerror 2:10 0 Expected 'type'\n",
    ),
    (
        "float4 f(float a, 1 b, float c) {}",
        "func float4 f\n  var in float a\n  body {}\n  deps struct= func= sampler= param=\nerror 1:1 0 Unexpected code segment\nerror 2:19 0 Expected 'type'\n",
    ),
    (
        "float4 f(float a :) {}",
        "error 1:1 0 Unexpected code segment\nerror 2:19 0 Expected 'mapping specifier'\nerror 2:23 0 Unexpected EOF\n",
    ),
    (
        "float4 f(float a : 1) {}",
        "func float4 f\n  body {}\n  deps struct= func= sampler= param=\nerror 1:1 0 Unexpected code segment\nerror 2:20 0 Expected 'mapping specifier'\n",
    ),
    (
        "float4 f(float a : M N) {}",
        "error 1:1 0 Unexpected code segment\nerror 2:22 0 Syntax error\nerror 2:23 0 Expected 'type'\nerror 2:27 0 Unexpected EOF\n",
    ),
    (
        "float4 f(float a) : COLOR {}",
        "func float4 f : COLOR\n  var in float a\n  body {}\n  deps struct= func= sampler= param=\nerror 1:1 0 Unexpected code segment\n",
    ),
    // A missing mapping name on the '{' skips past it, to the end of the
    // text (characterized, not endorsed).
    (
        "float4 f(float a) : {}",
        "error 1:1 0 Unexpected code segment\nerror 2:21 0 Expected 'mapping specifier'\nerror 2:23 0 Unexpected EOF\n",
    ),
    (
        "float4 f(float a) : 1 {}",
        "func float4 f\n  var in float a\n  body {}\n  deps struct= func= sampler= param=\nerror 1:1 0 Unexpected code segment\nerror 2:21 0 Expected 'mapping specifier'\n",
    ),
    (
        "float4 f(float a) : COLOR DEPTH {}",
        "error 1:1 0 Unexpected code segment\nerror 2:27 0 Expected '{'\nerror 2:33 0 Expected 'name'\nerror 2:35 0 Unexpected EOF\n",
    ),
    // Without its '{' the function is dropped, and the parser goes on from
    // that token, here as a param declaration (characterized, not endorsed).
    (
        "float4 f(float a) return a; }\nuniform float g;",
        "param return a\nerror 1:1 0 Unexpected code segment\nerror 2:19 0 Expected '{'\nerror 2:29 0 Expected 'type'\n",
    ),
    (
        "float4 f(float a); uniform float g;",
        "param float g\nerror 1:1 0 Unexpected code segment\nerror 2:18 0 Expected '{'\n",
    ),
    // Two functions of the same name are both kept.
    (
        "float4 f() {}\nfloat4 f() {}",
        "func float4 f\n  body {}\n  deps struct= func= sampler= param=\nfunc float4 f\n  body {}\n  deps struct= func= sampler= param=\nerror 1:1 0 Unexpected code segment\n",
    ),
];

pub(super) const BODIES: &[(&str, &str)] = &[
    (
        "float4 f() { if (a) { b; } { } return c; }",
        "func float4 f\n  body { if (a) { b; } { } return c; }\n  deps struct= func= sampler= param=\nerror 1:1 0 Unexpected code segment\n",
    ),
    (
        "float4 f()\n{\n\treturn 1;\n}\n",
        "func float4 f\n  body {\\n\\treturn 1;\\n}\n  deps struct= func= sampler= param=\nerror 1:1 0 Unexpected code segment\n",
    ),
    (
        "float4 f() { /* c */ return 1; // d\n}",
        "func float4 f\n  body {   return 1;  \\n}\n  deps struct= func= sampler= param=\nerror 1:1 0 Unexpected code segment\n",
    ),
    (
        "float4 f() { return 1; } uniform float g;",
        "param float g\nfunc float4 f\n  body { return 1; }\n  deps struct= func= sampler= param=\nerror 1:1 0 Unexpected code segment\n",
    ),
    (
        "float4 f() { return \"}\"; }",
        "func float4 f\n  body { return \"}\"; }\n  deps struct= func= sampler= param=\nerror 1:1 0 Unexpected code segment\n",
    ),
    // A '}' right after the '{' ends the body.
    (
        "float4 f() {}}",
        "func float4 f\n  body {}\n  deps struct= func= sampler= param=\nerror 1:1 0 Unexpected code segment\nerror 2:14 0 Expected 'type'\nerror 2:15 0 Unexpected EOF\n",
    ),
];

pub(super) const DEPS: &[(&str, &str)] = &[
    // A struct return type, param type and body name are struct deps, each
    // time it appears.
    (
        "struct S { float4 a : POSITION; };\nS f(S s) { S t; t.a = s.a; return t; }",
        "struct S\nfunc S f\n  var in S s\n  body { S t; t.a = s.a; return t; }\n  deps struct=S,S,S func= sampler= param=\nerror 1:1 0 Unexpected code segment\n",
    ),
    (
        "sampler_state def { Filter = Linear; };\nfloat4 f(texture2d t, float2 uv) { return t.Sample(def, uv); }",
        "sampler def\nfunc float4 f\n  var in texture2d t\n  var in float2 uv\n  body { return t.Sample(def, uv); }\n  deps struct= func= sampler=def param=\nerror 1:1 0 Unexpected code segment\n",
    ),
    (
        "sampler_state def { Filter = Linear; };\nfloat4 f(def s) { return s; }",
        "sampler def\nfunc float4 f\n  var in def s\n  body { return s; }\n  deps struct= func= sampler=def param=\nerror 1:1 0 Unexpected code segment\n",
    ),
    (
        "uniform float4 color;\nfloat4 f() { return color * color; }",
        "param float4 color\nfunc float4 f\n  body { return color * color; }\n  deps struct= func= sampler= param=color,color\nerror 1:1 0 Unexpected code segment\n",
    ),
    // A field named like a param is a param dep too.
    (
        "uniform float4 color;\nstruct S { float4 color; };\nfloat4 f(S s) { return s.color; }",
        "struct S\nparam float4 color\nfunc float4 f\n  var in S s\n  body { return s.color; }\n  deps struct=S func= sampler= param=color\nerror 1:1 0 Unexpected code segment\n",
    ),
    (
        "float4 g() { return 1; }\nfloat4 f() { return g() + g(); }",
        "func float4 g\n  body { return 1; }\n  deps struct= func= sampler= param=\nfunc float4 f\n  body { return g() + g(); }\n  deps struct= func=g,g sampler= param=\nerror 1:1 0 Unexpected code segment\n",
    ),
    // A function is not its own dep: it is pushed only after its body.
    (
        "float4 f() { return f(); }",
        "func float4 f\n  body { return f(); }\n  deps struct= func= sampler= param=\nerror 1:1 0 Unexpected code segment\n",
    ),
    (
        "float4 f() { return later; }\nuniform float later;",
        "param float later\nfunc float4 f\n  body { return later; }\n  deps struct= func= sampler= param=\nerror 1:1 0 Unexpected code segment\n",
    ),
    // A struct is looked up before a param of the same name.
    (
        "struct A { float4 a; };\nuniform float A;\nfloat4 f() { return A; }",
        "struct A\nparam float A\nfunc float4 f\n  body { return A; }\n  deps struct=A func= sampler= param=\nerror 1:1 0 Unexpected code segment\n",
    ),
    // A function is looked up before a sampler of the same name.
    (
        "float4 def() { return 1; }\nsampler_state def { Filter = Linear; };\nfloat4 f() { return def; }",
        "sampler def\nfunc float4 def\n  body { return 1; }\n  deps struct= func= sampler= param=\nfunc float4 f\n  body { return def; }\n  deps struct= func=def sampler= param=\nerror 1:1 0 Unexpected code segment\n",
    ),
    // A sampler is looked up before a param of the same name.
    (
        "sampler_state s { Filter = Linear; };\nuniform float s;\nfloat4 f() { return s; }",
        "sampler s\nparam float s\nfunc float4 f\n  body { return s; }\n  deps struct= func= sampler=s param=\nerror 1:1 0 Unexpected code segment\n",
    ),
    // A param type that is a struct and a sampler is a struct dep only.
    (
        "struct T { float a; };\nsampler_state T { Filter = Linear; };\nfloat4 f(T t) { return 1; }",
        "struct T\nsampler T\nfunc float4 f\n  var in T t\n  body { return 1; }\n  deps struct=T func= sampler= param=\nerror 1:1 0 Unexpected code segment\n",
    ),
    (
        "struct S { float4 a; };\nsampler_state def { Filter = Linear; };\nuniform float4 c;\nfloat4 g(S s) { return s.a; }\nS h(S s, def d) : TARGET { S r; r.a = g(s) * c + t.Sample(def, s.a); return r; }",
        "struct S\nsampler def\nparam float4 c\nfunc float4 g\n  var in S s\n  body { return s.a; }\n  deps struct=S func= sampler= param=\nfunc S h : TARGET\n  var in S s\n  var in def d\n  body { S r; r.a = g(s) * c + t.Sample(def, s.a); return r; }\n  deps struct=S,S,S func=g sampler=def,def param=c\nerror 1:1 0 Unexpected code segment\n",
    ),
];

pub(super) const EOF: &[(&str, &str)] = &[
    (
        "float4 f(",
        "error 1:1 0 Unexpected code segment\nerror 2:9 0 Unexpected EOF\nerror 2:9 0 Expected 'type'\nerror 2:10 0 Unexpected EOF\n",
    ),
    (
        "float4 f( ",
        "error 1:1 0 Unexpected code segment\nerror 2:9 0 Unexpected EOF\nerror 2:9 0 Expected 'type'\nerror 2:11 0 Unexpected EOF\n",
    ),
    (
        "float4 f(in",
        "error 1:1 0 Unexpected code segment\nerror 2:12 0 Unexpected EOF\n",
    ),
    (
        "float4 f(in float",
        "error 1:1 0 Unexpected code segment\nerror 2:18 0 Unexpected EOF\n",
    ),
    (
        "float4 f(in float a",
        "error 1:1 0 Unexpected code segment\nerror 2:20 0 Unexpected EOF\n",
    ),
    (
        "float4 f(in float a :",
        "error 1:1 0 Unexpected code segment\nerror 2:22 0 Unexpected EOF\n",
    ),
    (
        "float4 f(in float a : M",
        "error 1:1 0 Unexpected code segment\nerror 2:24 0 Unexpected EOF\n",
    ),
    (
        "float4 f(in float a : M,",
        "error 1:1 0 Unexpected code segment\nerror 2:25 0 Unexpected EOF\n",
    ),
    (
        "float4 f(float a, float b",
        "error 1:1 0 Unexpected code segment\nerror 2:26 0 Unexpected EOF\n",
    ),
    (
        "float4 f(1",
        "error 1:1 0 Unexpected code segment\nerror 2:10 0 Expected 'type'\nerror 2:11 0 Unexpected EOF\n",
    ),
    (
        "float4 f(float 1",
        "error 1:1 0 Unexpected code segment\nerror 2:16 0 Expected 'name'\nerror 2:17 0 Unexpected EOF\n",
    ),
    (
        "float4 f()",
        "error 1:1 0 Unexpected code segment\nerror 2:11 0 Unexpected EOF\n",
    ),
    (
        "float4 f(in float a)",
        "error 1:1 0 Unexpected code segment\nerror 2:21 0 Unexpected EOF\n",
    ),
    (
        "float4 f(in float a) :",
        "error 1:1 0 Unexpected code segment\nerror 2:23 0 Unexpected EOF\n",
    ),
    (
        "float4 f(in float a) : 1",
        "error 1:1 0 Unexpected code segment\nerror 2:24 0 Expected 'mapping specifier'\nerror 2:25 0 Unexpected EOF\n",
    ),
    (
        "float4 f(in float a) : C",
        "error 1:1 0 Unexpected code segment\nerror 2:25 0 Unexpected EOF\n",
    ),
    (
        "float4 f(in float a) : C { x }",
        "func float4 f : C\n  var in float a\n  body { x }\n  deps struct= func= sampler= param=\nerror 1:1 0 Unexpected code segment\n",
    ),
];

pub(super) const KEYWORDS: &[(&str, &str)] = &[
    (
        "uniform uniform float x;",
        "param float x\nerror 1:1 0 Unexpected code segment\nerror 2:17 1 'uniform' keyword already specified\n",
    ),
    (
        "const const property property float x;",
        "param float x\nerror 1:1 0 Unexpected code segment\nerror 2:13 1 'const' keyword already specified\nerror 2:31 1 'property' keyword already specified\n",
    ),
    (
        "uniform const uniform float x;",
        "param float x\nerror 1:1 0 Unexpected code segment\nerror 2:23 1 'uniform' keyword already specified\n",
    ),
    (
        "uniform float4 f() {}",
        "func float4 f\n  body {}\n  deps struct= func= sampler= param=\nerror 1:1 0 Unexpected code segment\nerror 2:17 0 'uniform' keyword cannot be used with a function\n",
    ),
    (
        "const property uniform float4 f(in float a) {}",
        "func float4 f\n  var in float a\n  body {}\n  deps struct= func= sampler= param=\nerror 1:1 0 Unexpected code segment\nerror 2:32 0 'property' keyword cannot be used with a function\nerror 2:32 0 'const' keyword cannot be used with a function\nerror 2:32 0 'uniform' keyword cannot be used with a function\n",
    ),
    (
        "property const property float4 f() {}",
        "func float4 f\n  body {}\n  deps struct= func= sampler= param=\nerror 1:1 0 Unexpected code segment\nerror 2:25 1 'property' keyword already specified\nerror 2:33 0 'property' keyword cannot be used with a function\nerror 2:33 0 'const' keyword cannot be used with a function\n",
    ),
    (
        "uniform",
        "error 1:1 0 Unexpected code segment\nerror 2:8 0 Unexpected EOF\n",
    ),
    (
        "uniform const",
        "error 1:1 0 Unexpected code segment\nerror 2:14 0 Unexpected EOF\n",
    ),
    (
        "uniform uniform",
        "error 1:1 0 Unexpected code segment\nerror 2:16 0 Unexpected EOF\n",
    ),
];

pub(super) const MIXED: &[(&str, &str)] = &[(
    "uniform float4x4 ViewProj;\nuniform texture2d image;\nsampler_state def_sampler { Filter = Linear; AddressU = Clamp; AddressV = Clamp; };\nstruct VertInOut { float4 pos : POSITION; float2 uv : TEXCOORD0; };\nVertInOut VSDefault(VertInOut vert_in)\n{\n\tVertInOut vert_out;\n\tvert_out.pos = mul(float4(vert_in.pos.xyz, 1.0), ViewProj);\n\tvert_out.uv = vert_in.uv;\n\treturn vert_out;\n}\nfloat4 PSDrawBare(VertInOut vert_in) : TARGET\n{\n\treturn image.Sample(def_sampler, vert_in.uv);\n}\ntechnique Draw { pass { vertex_shader = VSDefault(vert_in); pixel_shader = PSDrawBare(vert_in); } }",
    "struct VertInOut\nsampler def_sampler\nparam float4x4 ViewProj\nparam texture2d image\nfunc VertInOut VSDefault\n  var in VertInOut vert_in\n  body {\\n\\tVertInOut vert_out;\\n\\tvert_out.pos = mul(float4(vert_in.pos.xyz, 1.0), ViewProj);\\n\\tvert_out.uv = vert_in.uv;\\n\\treturn vert_out;\\n}\n  deps struct=VertInOut,VertInOut,VertInOut func= sampler= param=ViewProj\nfunc float4 PSDrawBare : TARGET\n  var in VertInOut vert_in\n  body {\\n\\treturn image.Sample(def_sampler, vert_in.uv);\\n}\n  deps struct=VertInOut func= sampler=def_sampler param=image\nerror 1:1 0 Unexpected code segment\n",
)];

#[test]
fn signatures() {
    check(run, SIGNATURES);
}

#[test]
fn bodies() {
    check(run, BODIES);
}

#[test]
fn deps() {
    check(run, DEPS);
}

#[test]
fn eof() {
    check(run, EOF);
}

#[test]
fn keywords() {
    check(run, KEYWORDS);
}

#[test]
fn mixed() {
    check(run, MIXED);
}

/// The one intentional difference: the text ends inside a body. The C
/// steps `cur_token` past the terminator and `ep_parse()` reads beyond the
/// token array; the port stops on it, adds no error and drops the
/// function, and `ep_parse()` ends there.
#[test]
fn edge_text_ends_inside_a_body() {
    check(
        run,
        &[
            ("float4 f() {", "error 1:1 0 Unexpected code segment\n"),
            ("float4 f() { x", "error 1:1 0 Unexpected code segment\n"),
            (
                "float4 f() { { x; }",
                "error 1:1 0 Unexpected code segment\n",
            ),
            (
                "uniform float g;\nfloat4 f() { return g;\n",
                "param float g\nerror 1:1 0 Unexpected code segment\n",
            ),
        ],
    );
    let mut ep = Ep::new("float4 f() { x");
    for _ in 0..3 {
        ep.advance();
    }
    assert_eq!(ep.text(), b"(");
    assert_eq!(
        parse_function(&mut ep, b"float4".to_vec(), b"f".to_vec()),
        None
    );
    assert_eq!(ep.t.at(), "EOF", "stopped on the terminator");
    assert!(ep.t.errors.is_empty());
}

/// `ep_check_for_keyword`'s codes, where it leaves the cursor, and its
/// warning, which `val` decides.
#[test]
fn edge_check_for_keyword() {
    fn run_keyword(text: &str, val: bool) -> String {
        let mut t = LexTokens::new(text);
        let mut val = val;
        let code = check_for_keyword(&mut t, c"uniform", &mut val);
        let mut out = format!("code {code} val {val} at {}\n", t.at());
        for error in &t.errors {
            out += error;
            out += "\n";
        }
        out
    }

    assert_eq!(
        run_keyword("uniform float x;", false),
        format!("code {PARSE_CONTINUE} val true at float\n")
    );
    assert_eq!(
        run_keyword("uniform  \n float x;", false),
        format!("code {PARSE_CONTINUE} val true at float\n")
    );
    assert_eq!(
        run_keyword("uniform float x;", true),
        format!(
            "code {PARSE_CONTINUE} val true at float\nerror 1:9 1 'uniform' keyword already specified\n"
        )
    );
    assert_eq!(
        run_keyword("float x;", true),
        format!("code {PARSE_SUCCESS} val true at float\n")
    );
    assert_eq!(
        run_keyword("uniformx x;", false),
        format!("code {PARSE_SUCCESS} val false at uniformx\n")
    );
    // At the end of the text: the EOF error, and val is left as it was,
    // with no warning.
    assert_eq!(
        run_keyword("uniform", true),
        format!("code {PARSE_EOF} val true at EOF\nerror 1:8 0 Unexpected EOF\n")
    );
    assert_eq!(
        run_keyword("uniform ", false),
        format!("code {PARSE_EOF} val false at EOF\nerror 1:9 0 Unexpected EOF\n")
    );
}

/// The lookups: the first item of the name, by a C string (`strcmp`) or by
/// a token's text (`strref_cmp`), whose empty text matches only an empty
/// name.
#[test]
fn edge_lookups() {
    let mut ep = Ep::new("");
    for name in ["a", "b", "a"] {
        ep.structs.push(Struct {
            name: name.into(),
            vars: Vec::new(),
        });
        ep.samplers.push(Sampler {
            name: name.into(),
            ..Sampler::default()
        });
        ep.funcs.push(Func {
            name: name.into(),
            ..Func::default()
        });
        ep.params.push(Param::new(
            b"float".to_vec(),
            name.into(),
            false,
            false,
            false,
        ));
    }
    ep.params.push(Param::new(
        b"float".to_vec(),
        Vec::new(),
        false,
        false,
        false,
    ));

    assert_eq!(get_struct(&ep, b"a"), Some(0));
    assert_eq!(get_struct(&ep, b"b"), Some(1));
    assert_eq!(get_struct(&ep, b"c"), None);
    assert_eq!(get_struct(&ep, b"ab"), None);
    assert_eq!(get_sampler(&ep, b"a"), Some(0));
    assert_eq!(get_sampler(&ep, b"b"), Some(1));
    assert_eq!(get_sampler(&ep, b""), None);

    assert_eq!(get_struct_token(&ep, b"b"), Some(1));
    assert_eq!(get_sampler_token(&ep, b"a"), Some(0));
    assert_eq!(get_func_token(&ep, b"a"), Some(0));
    assert_eq!(get_func_token(&ep, b"b"), Some(1));
    assert_eq!(get_func_token(&ep, b"ba"), None);
    assert_eq!(get_func_token(&ep, b""), None);
    assert_eq!(get_param_token(&ep, b"b"), Some(1));
    // Only the unnamed param matches the empty text.
    assert_eq!(get_param_token(&ep, b""), Some(3));
    // strref_cmp stops at the name's NUL, so a NUL after the name in the
    // text still matches.
    assert_eq!(get_struct_token(&ep, b"a\0"), Some(0));
    assert_eq!(get_struct_token(&ep, b"a\0b"), Some(0));
}

/// Which string each dependency entry points at, for a shim to push the
/// same `char *`.
#[test]
fn edge_dep_names() {
    let mut ep = Ep::new(
        "{}\nstruct S { float a; };\nsampler_state d { Filter = Linear; };\nuniform float c;\nfloat g() { return 1; }\nS f(S s, d t) { return g() + c; }",
    );
    assert!(!parse(&mut ep), "the guard line fails the parse");
    let f = &ep.funcs[1];
    assert_eq!(f.struct_deps, [DepName::RetType, DepName::VarType(0)]);
    assert_eq!(f.sampler_deps, [DepName::VarType(1)]);
    assert_eq!(f.func_deps, [DepName::Func(0)]);
    assert_eq!(f.param_deps, [DepName::Param(0)]);
    let g = &ep.funcs[0];
    assert!(g.struct_deps.is_empty() && g.func_deps.is_empty());
}
