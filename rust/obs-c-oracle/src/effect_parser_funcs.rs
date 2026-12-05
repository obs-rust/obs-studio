//! `oracle_funcs_*` build of `libobs/graphics/effect-parser-funcs.c.h`
//! (oracle/effect_parser_funcs.c): the effect parser's function parser and
//! its lookups, renamed, on the C cf-parser inlines with the C
//! `cf_adderror`, `strref_cmp` and dstr. The C entry point
//! ([`crate::effect_parser_entry`]) calls the specifier check and the
//! function parser here.

use core::ffi::{c_char, c_int, c_void};

unsafe extern "C" {
    /// `struct ep_struct *ep_getstruct(struct effect_parser *, const char *)`.
    pub fn oracle_funcs_ep_getstruct(ep: *mut c_void, name: *const c_char) -> *mut c_void;
    /// `struct ep_sampler *ep_getsampler(struct effect_parser *, const char
    /// *)`.
    pub fn oracle_funcs_ep_getsampler(ep: *mut c_void, name: *const c_char) -> *mut c_void;
    /// `struct ep_func *ep_getfunc_strref(struct effect_parser *, const
    /// struct strref *)`.
    pub fn oracle_funcs_ep_getfunc_strref(ep: *mut c_void, r#ref: *const c_void) -> *mut c_void;
    /// `struct ep_param *ep_getparam_strref(struct effect_parser *, const
    /// struct strref *)`.
    pub fn oracle_funcs_ep_getparam_strref(ep: *mut c_void, r#ref: *const c_void) -> *mut c_void;
    /// `int ep_check_for_keyword(struct effect_parser *, const char *, bool
    /// *)`.
    pub fn oracle_funcs_ep_check_for_keyword(
        ep: *mut c_void,
        keyword: *const c_char,
        val: *mut bool,
    ) -> c_int;
    /// `void ep_parse_function(struct effect_parser *, char *, char *)`,
    /// owning both strings.
    pub fn oracle_funcs_ep_parse_function(ep: *mut c_void, r#type: *mut c_char, name: *mut c_char);
}
