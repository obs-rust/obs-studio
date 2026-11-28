//! Safe core of `libobs/graphics/effect-parser-funcs.c.h`: the effect
//! parser's function parser and the lookups it shares with the rest.
//!
//! - [`parse_function`] (`ep_parse_function`, with `ep_parse_func_params`,
//!   `ep_parse_func_param`, `ep_parse_func_contents` and the four
//!   `ep_process_*_dep`): after a declaration's type and name, from the `(`
//!   token, `( [in|inout|out|uniform] type name [: mapping], ... )`, an
//!   optional `: mapping` and the body from `{` to its matching `}`, copied
//!   token by token into the function's contents;
//! - [`check_for_keyword`] (`ep_check_for_keyword`): a specifier keyword,
//!   with the "'$1' keyword already specified" warning;
//! - [`get_struct`], [`get_sampler`], [`get_func_token`],
//!   [`get_struct_token`], [`get_sampler_token`] and [`get_param_token`]
//!   (`ep_getstruct`, `ep_getsampler`, `ep_getfunc_strref`,
//!   `ep_getstruct_strref`, `ep_getsampler_strref` and
//!   `ep_getparam_strref`): the first struct, sampler, function or param of
//!   that name, by a C string or by a token's text.
//!
//! `ep_parse()` calls [`check_for_keyword`] for a declaration's specifiers
//! and [`parse_function`] on the `(` after its name, and goes on from the
//! token where it stopped. Both walk the parser's tokens in place through
//! [`Tokens`], with the same `util/cf-parser.h` steps as the blocks
//! ([`crate::shader_parser`]), each called where the C calls it, and every
//! error added at the token the C adds it at, in the same order. The body
//! walks the cursor directly, token by token, as the C does.
//!
//! The names a function's dependency lists hold are not copies: the C
//! pushes the `char *` of the string it found, which is the function's own
//! return type, one of its params' types, or the name of a struct,
//! function, sampler or param already in the parser. A [`DepName`] says
//! which, so a shim can push the same pointer.
//!
//! A function that parses is returned whole; one that fails is `None`, as
//! the C frees it and pushes nothing. Characterized, not endorsed, and kept
//! (`test_effect_parser_funcs`): each param takes at most one of the four
//! keywords, so a second is read as its type; a `,` before the `)` starts a
//! param that fails on the `)`, whose skip to a `)` starts past it; an error
//! before the `)` skips to it and keeps the function without that param; a
//! token that is neither `,` nor `)` after a param is a syntax error and
//! the next param starts after it; a missing mapping name on the `{` skips
//! past it; without its `{` the function is dropped and `ep_parse()` goes
//! on from that token; a `}` right after the `{` ends the body; two
//! functions of the same name are both kept; a function is not its own dep;
//! a struct is looked up before a function, a function before a sampler and
//! a sampler before a param, and a param type that names a struct is never
//! a sampler dep.
//!
//! One intentional difference: when the text ends inside a body, the C
//! steps `cur_token` past the terminator (`(ep->cfp.cur_token++)->type ==
//! CFTOKEN_NONE`) and `ep_parse()` then reads beyond the token array. The
//! port stops on the terminator, so `ep_parse()` ends there.

use core::ffi::CStr;

use crate::effect_parser::writer::{VarType, same_name, token_names};
use crate::shader_parser::{
    BlockError, CFTOKEN_NEWLINE, CFTOKEN_NONE, CFTOKEN_SPACETAB, PARSE_CONTINUE, PARSE_EOF,
    PARSE_SUCCESS, Tokens, first_byte, get_name, next_name, next_token, next_valid_token, token_is,
};

/// The parser's structs, samplers, functions and params, by name: what the
/// lookups read of `struct effect_parser`.
pub trait FuncNames {
    /// `ep->structs.num`.
    fn struct_count(&self) -> usize;
    fn struct_name(&self, i: usize) -> &[u8];
    /// `ep->samplers.num`.
    fn sampler_count(&self) -> usize;
    fn sampler_name(&self, i: usize) -> &[u8];
    /// `ep->funcs.num`.
    fn func_count(&self) -> usize;
    fn func_name(&self, i: usize) -> &[u8];
    /// `ep->params.num`.
    fn param_count(&self) -> usize;
    fn param_name(&self, i: usize) -> &[u8];
}

/// The string a dependency list entry points at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DepName {
    /// The function's own `ret_type`.
    RetType,
    /// The `type` of the function's param var `i`.
    VarType(usize),
    /// The name of `ep->structs.array[i]`.
    Struct(usize),
    /// The name of `ep->funcs.array[i]`.
    Func(usize),
    /// The name of `ep->samplers.array[i]`.
    Sampler(usize),
    /// The name of `ep->params.array[i]`.
    Param(usize),
}

/// A function param: `struct ep_var` as `ep_var_init()` (all zero) and
/// the param parser fill it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FuncVar {
    pub type_name: Vec<u8>,
    pub name: Vec<u8>,
    /// `NULL` is `None`.
    pub mapping: Option<Vec<u8>>,
    pub var_type: VarType,
}

/// `struct ep_func` as `ep_func_init()` and the parser fill it; not
/// `written`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Func {
    pub name: Vec<u8>,
    pub ret_type: Vec<u8>,
    /// `NULL` is `None`.
    pub mapping: Option<Vec<u8>>,
    /// The body, from `{` to its `}`.
    pub contents: Vec<u8>,
    pub param_vars: Vec<FuncVar>,
    pub func_deps: Vec<DepName>,
    pub struct_deps: Vec<DepName>,
    pub param_deps: Vec<DepName>,
    pub sampler_deps: Vec<DepName>,
}

/// `ep_getstruct`: the first struct named `name`.
#[must_use]
pub fn get_struct(p: &(impl FuncNames + ?Sized), name: &[u8]) -> Option<usize> {
    (0..p.struct_count()).find(|&i| same_name(name, p.struct_name(i)))
}

/// `ep_getsampler`: the first sampler named `name`.
#[must_use]
pub fn get_sampler(p: &(impl FuncNames + ?Sized), name: &[u8]) -> Option<usize> {
    (0..p.sampler_count()).find(|&i| same_name(name, p.sampler_name(i)))
}

/// `ep_getfunc_strref`: the first function whose name the token's text is.
#[must_use]
pub fn get_func_token(p: &(impl FuncNames + ?Sized), text: &[u8]) -> Option<usize> {
    (0..p.func_count()).find(|&i| token_names(text, p.func_name(i)))
}

/// `ep_getstruct_strref`: the first struct whose name the token's text is.
#[must_use]
pub fn get_struct_token(p: &(impl FuncNames + ?Sized), text: &[u8]) -> Option<usize> {
    (0..p.struct_count()).find(|&i| token_names(text, p.struct_name(i)))
}

/// `ep_getsampler_strref`: the first sampler whose name the token's text
/// is.
#[must_use]
pub fn get_sampler_token(p: &(impl FuncNames + ?Sized), text: &[u8]) -> Option<usize> {
    (0..p.sampler_count()).find(|&i| token_names(text, p.sampler_name(i)))
}

/// `ep_getparam_strref`: the first param whose name the token's text is.
#[must_use]
pub fn get_param_token(p: &(impl FuncNames + ?Sized), text: &[u8]) -> Option<usize> {
    (0..p.param_count()).find(|&i| token_names(text, p.param_name(i)))
}

/// `ep_check_for_keyword`: on `keyword`, steps to the next valid token,
/// warns when `*val` was already set, sets it and returns
/// `PARSE_CONTINUE`; on another token `PARSE_SUCCESS`; at the end of the
/// text `PARSE_EOF`.
pub fn check_for_keyword(t: &mut impl Tokens, keyword: &'static CStr, val: &mut bool) -> i32 {
    if token_is(t, keyword) {
        if !next_valid_token(t) {
            return PARSE_EOF;
        }

        if *val {
            t.add_error(BlockError::KeywordAlreadySpecified(keyword));
        }
        *val = true;

        return PARSE_CONTINUE;
    }

    PARSE_SUCCESS
}

/// The four keywords a param may start with, in the order the C checks
/// them.
const VAR_TYPE_KEYWORDS: [(&CStr, VarType); 4] = [
    (c"in", VarType::In),
    (c"inout", VarType::InOut),
    (c"out", VarType::Out),
    (c"uniform", VarType::Uniform),
];

/// `ep_parse_func_param`: one param, from the `(` or `,` before it, into
/// `var`, with its type's struct or sampler dependency pushed into `func`
/// once the whole param parsed.
fn parse_func_param<P: Tokens + FuncNames>(p: &mut P, func: &mut Func, var: &mut FuncVar) -> i32 {
    let mut var_type_keyword = false;

    if !next_valid_token(p) {
        return PARSE_EOF;
    }

    for (keyword, var_type) in VAR_TYPE_KEYWORDS {
        if var_type_keyword {
            break;
        }
        let code = check_for_keyword(p, keyword, &mut var_type_keyword);
        if code == PARSE_EOF {
            return PARSE_EOF;
        } else if var_type_keyword {
            var.var_type = var_type;
        }
    }

    match get_name(p, c"type", Some(c")")) {
        Ok(type_name) => var.type_name = type_name,
        Err(code) => return code,
    }

    match next_name(p, c"name", Some(c")")) {
        Ok(name) => var.name = name,
        Err(code) => return code,
    }

    if !next_valid_token(p) {
        return PARSE_EOF;
    }

    if token_is(p, c":") {
        match next_name(p, c"mapping specifier", Some(c")")) {
            Ok(mapping) => var.mapping = Some(mapping),
            Err(code) => return code,
        }

        if !next_valid_token(p) {
            return PARSE_EOF;
        }
    }

    // The var is pushed next, so this is its index.
    let dep = DepName::VarType(func.param_vars.len());
    if get_struct(p, &var.type_name).is_some() {
        func.struct_deps.push(dep);
    } else if get_sampler(p, &var.type_name).is_some() {
        func.sampler_deps.push(dep);
    }

    PARSE_SUCCESS
}

/// `cf_peek_valid_token` for `*peek.str.array`: the first byte of the next
/// token (0 for the terminator), or `None` at the end of the text, with the
/// error at the token the cursor is put back on.
fn peek_valid_first_byte(t: &mut impl Tokens) -> Option<u8> {
    let saved = t.mark();
    let success = next_token(t);
    let first = first_byte(t);
    t.reset(saved);
    if !success {
        t.add_error(BlockError::UnexpectedEof);
        return None;
    }
    Some(first)
}

/// `ep_parse_func_params`: the params from the `(` to the `)`; `false` at
/// the end of the text.
fn parse_func_params<P: Tokens + FuncNames>(p: &mut P, func: &mut Func) -> bool {
    let Some(first) = peek_valid_first_byte(p) else {
        return false;
    };

    if first == b')' {
        next_token(p);
        return true;
    }

    loop {
        let mut var = FuncVar::default();

        if !token_is(p, c"(") && !token_is(p, c",") {
            p.add_error(BlockError::SyntaxError);
        }

        let code = parse_func_param(p, func, &mut var);
        if code == PARSE_CONTINUE {
            return true;
        } else if code == PARSE_EOF {
            return false;
        }
        // The C pushes the var on any other code too, but the param parser
        // returns only PARSE_SUCCESS, PARSE_CONTINUE and PARSE_EOF.

        func.param_vars.push(var);

        if token_is(p, c")") {
            return true;
        }
    }
}

/// `ep_process_struct_dep`, `ep_process_func_dep`,
/// `ep_process_sampler_dep` and `ep_process_param_dep`, in the order the
/// body tries them: the first that names the token pushes its dependency.
fn process_dep<P: Tokens + FuncNames>(p: &P, func: &mut Func) {
    let text = p.text();
    if let Some(i) = get_struct_token(p, text) {
        func.struct_deps.push(DepName::Struct(i));
    } else if let Some(i) = get_func_token(p, text) {
        func.func_deps.push(DepName::Func(i));
    } else if let Some(i) = get_sampler_token(p, text) {
        func.sampler_deps.push(DepName::Sampler(i));
    } else if let Some(i) = get_param_token(p, text) {
        func.param_deps.push(DepName::Param(i));
    }
}

/// `ep_parse_func_contents`, from the `{`: every token to its matching `}`
/// copied into the contents; `false` at the end of the text, where the
/// port stops on the terminator (the C steps past it).
fn parse_func_contents<P: Tokens + FuncNames>(p: &mut P, func: &mut Func) -> bool {
    let mut braces = 1;

    func.contents.extend_from_slice(p.text());

    while braces > 0 {
        if p.kind() == CFTOKEN_NONE {
            return false;
        }
        p.advance();

        let kind = p.kind();
        if kind == CFTOKEN_SPACETAB || kind == CFTOKEN_NEWLINE {
        } else if token_is(p, c"{") {
            braces += 1;
        } else if token_is(p, c"}") {
            braces -= 1;
        } else {
            process_dep(p, func);
        }

        func.contents.extend_from_slice(p.text());
    }

    true
}

/// `ep_parse_function`, from the `(` token, with the return type and name
/// the caller allocated: the function `ep_parse()` pushes into
/// `ep->funcs`, or `None` where the C frees it (`goto error`).
pub fn parse_function<P: Tokens + FuncNames>(
    p: &mut P,
    type_name: Vec<u8>,
    name: Vec<u8>,
) -> Option<Func> {
    let mut func = Func {
        name,
        ret_type: type_name,
        ..Func::default()
    };
    if get_struct(p, &func.ret_type).is_some() {
        func.struct_deps.push(DepName::RetType);
    }

    if !parse_func_params(p, &mut func) {
        return None;
    }

    if !next_valid_token(p) {
        return None;
    }

    /* if function is mapped to something, for example COLOR */
    if token_is(p, c":") {
        match next_name(p, c"mapping specifier", Some(c"{")) {
            Err(PARSE_EOF) => return None,
            Err(PARSE_CONTINUE) => {}
            result => {
                if let Ok(mapping) = result {
                    func.mapping = Some(mapping);
                }
                if !next_valid_token(p) {
                    return None;
                }
            }
        }
    }

    if !token_is(p, c"{") {
        p.add_error(BlockError::Expecting(c"{"));
        return None;
    }

    if !parse_func_contents(p, &mut func) {
        return None;
    }

    /* it is established that the current token is '}' if we reach this */
    next_token(p);

    Some(func)
}
