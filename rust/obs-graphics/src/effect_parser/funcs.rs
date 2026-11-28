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

use crate::effect_parser::writer::VarType;
use crate::shader_parser::Tokens;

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
pub fn get_struct(_p: &(impl FuncNames + ?Sized), _name: &[u8]) -> Option<usize> {
    todo!("ep_getstruct")
}

/// `ep_getsampler`: the first sampler named `name`.
#[must_use]
pub fn get_sampler(_p: &(impl FuncNames + ?Sized), _name: &[u8]) -> Option<usize> {
    todo!("ep_getsampler")
}

/// `ep_getfunc_strref`: the first function whose name the token's text is.
#[must_use]
pub fn get_func_token(_p: &(impl FuncNames + ?Sized), _text: &[u8]) -> Option<usize> {
    todo!("ep_getfunc_strref")
}

/// `ep_getstruct_strref`: the first struct whose name the token's text is.
#[must_use]
pub fn get_struct_token(_p: &(impl FuncNames + ?Sized), _text: &[u8]) -> Option<usize> {
    todo!("ep_getstruct_strref")
}

/// `ep_getsampler_strref`: the first sampler whose name the token's text
/// is.
#[must_use]
pub fn get_sampler_token(_p: &(impl FuncNames + ?Sized), _text: &[u8]) -> Option<usize> {
    todo!("ep_getsampler_strref")
}

/// `ep_getparam_strref`: the first param whose name the token's text is.
#[must_use]
pub fn get_param_token(_p: &(impl FuncNames + ?Sized), _text: &[u8]) -> Option<usize> {
    todo!("ep_getparam_strref")
}

/// `ep_check_for_keyword`: on `keyword`, steps to the next valid token,
/// warns when `*val` was already set, sets it and returns
/// `PARSE_CONTINUE`; on another token `PARSE_SUCCESS`; at the end of the
/// text `PARSE_EOF`.
pub fn check_for_keyword(_t: &mut impl Tokens, _keyword: &'static CStr, _val: &mut bool) -> i32 {
    todo!("ep_check_for_keyword")
}

/// `ep_parse_function`, from the `(` token, with the return type and name
/// the caller allocated: the function `ep_parse()` pushes into
/// `ep->funcs`, or `None` where the C frees it (`goto error`).
pub fn parse_function<P: Tokens + FuncNames>(
    _p: &mut P,
    _type_name: Vec<u8>,
    _name: Vec<u8>,
) -> Option<Func> {
    todo!("ep_parse_function")
}
