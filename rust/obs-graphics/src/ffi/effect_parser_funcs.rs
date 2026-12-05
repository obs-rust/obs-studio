//! C ABI for `libobs/graphics/effect-parser-funcs.c.h`: the effect
//! parser's function parser and the lookups it shares with the rest.
//!
//! The six functions are declared in `graphics/effect-parser-funcs.h`
//! without `EXPORT`, so the shims stay hidden in libobs
//! (`libobs/cmake/rust-hidden.d`). The ported entry point (`ep_parse()`,
//! [`crate::ffi::effect_parser_entry`]) calls [`ep_check_for_keyword`]'s
//! core and [`ep_parse_function`] directly; the writer shim has its own
//! port of the four lookups.
//!
//! The core ([`crate::effect_parser::funcs`]) walks `ep->cfp.cur_token` in
//! place (the shader parser shim's [`RawTokens`]), so `ep_parse()` goes on
//! from the token where it stopped, as before. Its errors go to the
//! exported `cf_adderror()`, the calls the C makes, each at the same token.
//! It reads the names of `ep->structs`, `samplers`, `funcs` and `params` in
//! place, one item at a time.
//!
//! A kept function is `ep_func_init()` with the return type and name the
//! caller allocated (the shim keeps those two strings, as the C does), its
//! mapping a `bmalloc` copy (`NULL` when it has none), its contents a
//! `struct dstr` on libobs's allocator holding the body, and its param
//! vars `ep_var_init()` (all zero) with `bmalloc` copies of their type,
//! name and mapping. Each dependency list entry is the `char *` the C
//! pushes: the function's own `ret_type`, a param var's `type`, or the name
//! of the struct, function, sampler or param in the parser, never a copy,
//! so `ep_func_free()` frees none of them twice. Every darray is grown as
//! `util/darray.h` grows it. The body is appended in one piece, so the
//! contents' capacity is its length plus one, where the C's doubles as it
//! appends token by token; its bytes, length and NUL are the C's. A
//! dropped function frees the caller's type and name, as `ep_func_free()`
//! does.
//!
//! A null `ep` returns `NULL` or `PARSE_EOF`, or does nothing (the C
//! dereferences it), and a null name, keyword or strref finds nothing.

use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr;

use obs_util::ffi::cf_tokenizer::cf_token;
use obs_util::ffi::darray::darray;
use obs_util::ffi::dstr::dstr;
use obs_util::ffi::lexer::strref;

use crate::effect_parser::funcs::{self, DepName, Func, FuncNames};
use crate::effect_parser::writer::VarType;
use crate::ffi::effect_parser::{dstr_append, ep_func, ep_param, ep_sampler, ep_struct, ep_var};
use crate::ffi::effect_parser_lifecycle::effect_parser;
use crate::ffi::shader_parser::{RawTokens, dup, empty_darray, push};
use crate::shader_parser::{BlockError, PARSE_EOF, Tokens};

unsafe extern "C" {
    // libobs's bfree, through the private C adapter
    // (libobs/graphics/obs-graphics-adapter.c.h).
    #[link_name = "obs_graphics_bfree"]
    fn bfree(ptr: *mut c_void);
}

/// The bytes of a C string, empty for `NULL`.
///
/// # Safety
///
/// `s` is null or a NUL-terminated string that outlives `'a`.
unsafe fn c_text<'a>(s: *const c_char) -> &'a [u8] {
    if s.is_null() {
        return &[];
    }
    // SAFETY: the caller's contract.
    unsafe { CStr::from_ptr(s) }.to_bytes()
}

/// The parser's arrays, read in place.
struct CNames(*mut effect_parser);

impl CNames {
    fn ep(&self) -> &effect_parser {
        // SAFETY: the shim's contract: a valid parser.
        unsafe { &*self.0 }
    }

    /// The `name` of item `i` of one of the parser's arrays of `T`.
    ///
    /// # Safety
    ///
    /// `da` is one of the parser's arrays of `T`, holding more than `i`
    /// items, and `name` reads a field of `T`.
    unsafe fn name_of<T>(&self, da: &darray, i: usize, name: fn(&T) -> *mut c_char) -> &[u8] {
        // SAFETY: the caller's contract; each name is null or a C string
        // the parser owns.
        unsafe { c_text(name(&*da.array.cast::<T>().add(i))) }
    }
}

impl FuncNames for CNames {
    fn struct_count(&self) -> usize {
        self.ep().structs.num
    }

    fn struct_name(&self, i: usize) -> &[u8] {
        // SAFETY: the core asks only for i < struct_count().
        unsafe { self.name_of::<ep_struct>(&self.ep().structs, i, |s| s.name) }
    }

    fn sampler_count(&self) -> usize {
        self.ep().samplers.num
    }

    fn sampler_name(&self, i: usize) -> &[u8] {
        // SAFETY: the core asks only for i < sampler_count().
        unsafe { self.name_of::<ep_sampler>(&self.ep().samplers, i, |s| s.name) }
    }

    fn func_count(&self) -> usize {
        self.ep().funcs.num
    }

    fn func_name(&self, i: usize) -> &[u8] {
        // SAFETY: the core asks only for i < func_count().
        unsafe { self.name_of::<ep_func>(&self.ep().funcs, i, |f| f.name) }
    }

    fn param_count(&self) -> usize {
        self.ep().params.num
    }

    fn param_name(&self, i: usize) -> &[u8] {
        // SAFETY: the core asks only for i < param_count().
        unsafe { self.name_of::<ep_param>(&self.ep().params, i, |p| p.name) }
    }
}

/// The parser `ep_parse_function()` walks: its tokens and its arrays.
struct FuncParser {
    tokens: RawTokens,
    names: CNames,
}

impl Tokens for FuncParser {
    type Mark = *mut cf_token;

    fn kind(&self) -> i32 {
        self.tokens.kind()
    }

    fn text(&self) -> &[u8] {
        self.tokens.text()
    }

    fn advance(&mut self) {
        self.tokens.advance();
    }

    fn mark(&self) -> Self::Mark {
        self.tokens.mark()
    }

    fn reset(&mut self, mark: Self::Mark) {
        self.tokens.reset(mark);
    }

    fn add_error(&mut self, error: BlockError) {
        self.tokens.add_error(error);
    }

    fn pass_pair(&mut self) -> bool {
        self.tokens.pass_pair()
    }
}

impl FuncNames for FuncParser {
    fn struct_count(&self) -> usize {
        self.names.struct_count()
    }

    fn struct_name(&self, i: usize) -> &[u8] {
        self.names.struct_name(i)
    }

    fn sampler_count(&self) -> usize {
        self.names.sampler_count()
    }

    fn sampler_name(&self, i: usize) -> &[u8] {
        self.names.sampler_name(i)
    }

    fn func_count(&self) -> usize {
        self.names.func_count()
    }

    fn func_name(&self, i: usize) -> &[u8] {
        self.names.func_name(i)
    }

    fn param_count(&self) -> usize {
        self.names.param_count()
    }

    fn param_name(&self, i: usize) -> &[u8] {
        self.names.param_name(i)
    }
}

/// Item `i` of one of the parser's arrays of `T`, or `NULL` for `None`.
///
/// # Safety
///
/// `da` is an array of `T`; `i`, when given, is below its `num`.
unsafe fn item_or_null<T>(da: &darray, i: Option<usize>) -> *mut T {
    // SAFETY: the caller's contract.
    i.map_or(ptr::null_mut(), |i| unsafe { da.array.cast::<T>().add(i) })
}

/// The text of a `struct strref`, empty for a null one or a null array.
///
/// # Safety
///
/// `r` is null or a valid strref whose `len` bytes are readable.
unsafe fn strref_text<'a>(r: *const strref) -> &'a [u8] {
    // SAFETY: the caller's contract.
    match unsafe { r.as_ref() } {
        Some(r) if !r.array.is_null() => {
            // SAFETY: the caller's contract.
            unsafe { core::slice::from_raw_parts(r.array.cast::<u8>(), r.len) }
        }
        _ => &[],
    }
}

/// `struct ep_struct *ep_getstruct(struct effect_parser *ep, const char
/// *name)`: the first struct named `name`, or `NULL`.
///
/// # Safety
///
/// `ep` is null or a valid parser whose `structs` is a darray of `struct
/// ep_struct`; `name` is null or a C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ep_getstruct(
    ep: *mut effect_parser,
    name: *const c_char,
) -> *mut ep_struct {
    if ep.is_null() || name.is_null() {
        return ptr::null_mut();
    }
    let names = CNames(ep);
    // SAFETY: the caller's contract.
    let i = funcs::get_struct(&names, unsafe { c_text(name) });
    // SAFETY: the index came from the array.
    unsafe { item_or_null(&(*ep).structs, i) }
}

/// `struct ep_sampler *ep_getsampler(struct effect_parser *ep, const char
/// *name)`: the first sampler named `name`, or `NULL`.
///
/// # Safety
///
/// As for [`ep_getstruct`], with `samplers` a darray of `struct
/// ep_sampler`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ep_getsampler(
    ep: *mut effect_parser,
    name: *const c_char,
) -> *mut ep_sampler {
    if ep.is_null() || name.is_null() {
        return ptr::null_mut();
    }
    let names = CNames(ep);
    // SAFETY: the caller's contract.
    let i = funcs::get_sampler(&names, unsafe { c_text(name) });
    // SAFETY: the index came from the array.
    unsafe { item_or_null(&(*ep).samplers, i) }
}

/// `struct ep_func *ep_getfunc_strref(struct effect_parser *ep, const
/// struct strref *ref)`: the first function whose name the text is, or
/// `NULL`.
///
/// # Safety
///
/// `ep` is null or a valid parser whose `funcs` is a darray of `struct
/// ep_func`; `ref` is null or a valid strref.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ep_getfunc_strref(
    ep: *mut effect_parser,
    r#ref: *const strref,
) -> *mut ep_func {
    if ep.is_null() || r#ref.is_null() {
        return ptr::null_mut();
    }
    let names = CNames(ep);
    // SAFETY: the caller's contract.
    let i = funcs::get_func_token(&names, unsafe { strref_text(r#ref) });
    // SAFETY: the index came from the array.
    unsafe { item_or_null(&(*ep).funcs, i) }
}

/// `struct ep_param *ep_getparam_strref(struct effect_parser *ep, const
/// struct strref *ref)`: the first param whose name the text is, or
/// `NULL`.
///
/// # Safety
///
/// As for [`ep_getfunc_strref`], with `params` a darray of `struct
/// ep_param`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ep_getparam_strref(
    ep: *mut effect_parser,
    r#ref: *const strref,
) -> *mut ep_param {
    if ep.is_null() || r#ref.is_null() {
        return ptr::null_mut();
    }
    let names = CNames(ep);
    // SAFETY: the caller's contract.
    let i = funcs::get_param_token(&names, unsafe { strref_text(r#ref) });
    // SAFETY: the index came from the array.
    unsafe { item_or_null(&(*ep).params, i) }
}

/// `int ep_check_for_keyword(struct effect_parser *ep, const char *keyword,
/// bool *val)`.
///
/// # Safety
///
/// `ep` is null or a valid parser whose `cfp.cur_token` points into its
/// terminated token array; `keyword` is null or a C string that outlives
/// the call; `val` is null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ep_check_for_keyword(
    ep: *mut effect_parser,
    keyword: *const c_char,
    val: *mut bool,
) -> c_int {
    if ep.is_null() || keyword.is_null() || val.is_null() {
        return PARSE_EOF;
    }
    // SAFETY: the caller's contract. The core keeps the keyword only for
    // the warning it may add in this call, and cf_adderror() copies it
    // into the error text, so 'static never outlives the call.
    let keyword: &'static CStr = unsafe { &*ptr::from_ref(CStr::from_ptr(keyword)) };
    // SAFETY: the caller's contract.
    let mut tokens = RawTokens(unsafe { &raw mut (*ep).cfp });
    // SAFETY: the caller's contract.
    funcs::check_for_keyword(&mut tokens, keyword, unsafe { &mut *val })
}

/// `enum ep_var_type`.
fn var_type_value(var_type: VarType) -> c_int {
    match var_type {
        VarType::In => 0,
        VarType::InOut => 1,
        VarType::Out => 2,
        VarType::Uniform => 3,
    }
}

/// A `bmalloc` copy of `s`, or `NULL` for `None`.
fn dup_or_null(s: Option<&[u8]>) -> *mut c_char {
    s.map_or(ptr::null_mut(), dup)
}

/// The function as `ep_func_init()` and the C parser build it, keeping
/// the caller's `type` and `name`.
///
/// # Safety
///
/// `ep` is a valid parser; `ret_type` and `name` are the caller's
/// `bmalloc`'d strings.
unsafe fn func_to_c(
    ep: *mut effect_parser,
    func: &Func,
    ret_type: *mut c_char,
    name: *mut c_char,
) -> ep_func {
    let mut c = ep_func {
        name,
        ret_type,
        mapping: dup_or_null(func.mapping.as_deref()),
        contents: dstr {
            array: ptr::null_mut(),
            len: 0,
            capacity: 0,
        },
        param_vars: empty_darray(),
        func_deps: empty_darray(),
        struct_deps: empty_darray(),
        param_deps: empty_darray(),
        sampler_deps: empty_darray(),
        written: false,
    };
    if !func.contents.is_empty() {
        // SAFETY: an empty dstr, grown on libobs's allocator.
        unsafe { dstr_append(&mut c.contents, &func.contents) };
    }
    for var in &func.param_vars {
        let v = ep_var {
            r#type: dup(&var.type_name),
            name: dup(&var.name),
            mapping: dup_or_null(var.mapping.as_deref()),
            var_type: var_type_value(var.var_type),
        };
        // SAFETY: param_vars is a darray of struct ep_var.
        unsafe { push(&mut c.param_vars, v) };
    }
    let target = |dep: DepName| -> *mut c_char {
        // SAFETY: each index came from the parser's arrays or the vars just
        // pushed, which the function is built from.
        unsafe {
            match dep {
                DepName::RetType => ret_type,
                DepName::VarType(i) => (*c.param_vars.array.cast::<ep_var>().add(i)).r#type,
                DepName::Struct(i) => (*(*ep).structs.array.cast::<ep_struct>().add(i)).name,
                DepName::Func(i) => (*(*ep).funcs.array.cast::<ep_func>().add(i)).name,
                DepName::Sampler(i) => (*(*ep).samplers.array.cast::<ep_sampler>().add(i)).name,
                DepName::Param(i) => (*(*ep).params.array.cast::<ep_param>().add(i)).name,
            }
        }
    };
    let lists = [
        (&func.func_deps, 0),
        (&func.struct_deps, 1),
        (&func.param_deps, 2),
        (&func.sampler_deps, 3),
    ];
    let mut out: [Vec<*mut c_char>; 4] = Default::default();
    for (deps, k) in lists {
        out[k] = deps.iter().map(|&d| target(d)).collect();
    }
    for (k, da) in [
        &mut c.func_deps,
        &mut c.struct_deps,
        &mut c.param_deps,
        &mut c.sampler_deps,
    ]
    .into_iter()
    .enumerate()
    {
        for &p in &out[k] {
            // SAFETY: each list is a darray of char *.
            unsafe { push(da, p) };
        }
    }
    c
}

/// `void ep_parse_function(struct effect_parser *ep, char *type, char
/// *name)`.
///
/// `ep_parse_other()` calls it on the `(` after a declaration's name, with
/// the type and name it allocated. A kept function keeps those two
/// strings and is pushed into `ep->funcs`; a dropped one frees them, as
/// `ep_func_free()` does.
///
/// # Safety
///
/// `ep` is null or a valid parser whose `cfp.cur_token` points into its
/// terminated token array and whose `structs`, `samplers`, `funcs` and
/// `params` are darrays of their structs; `type` and `name` are null or
/// `bmalloc`'d C strings, owned by the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ep_parse_function(
    ep: *mut effect_parser,
    r#type: *mut c_char,
    name: *mut c_char,
) {
    if ep.is_null() {
        return;
    }
    // SAFETY: the caller's contract.
    let (type_bytes, name_bytes) = unsafe { (c_text(r#type).to_vec(), c_text(name).to_vec()) };
    let mut p = FuncParser {
        // SAFETY: the caller's contract.
        tokens: RawTokens(unsafe { &raw mut (*ep).cfp }),
        names: CNames(ep),
    };
    match funcs::parse_function(&mut p, type_bytes, name_bytes) {
        Some(func) => {
            // SAFETY: the caller's contract.
            let c_func = unsafe { func_to_c(ep, &func, r#type, name) };
            // SAFETY: funcs is a valid darray of struct ep_func.
            unsafe { push(&mut (*ep).funcs, c_func) };
        }
        // SAFETY: the caller's contract: both are the call's to free.
        None => unsafe {
            bfree(r#type.cast());
            bfree(name.cast());
        },
    }
}
