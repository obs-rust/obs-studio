//! Tier 3 original-C parity for the effect parser's function parser and
//! its lookups (`libobs/graphics/effect-parser-funcs.c.h`,
//! `obs_graphics::ffi::effect_parser_funcs`).
//!
//! The whole-parse comparison is `super::effect_parser_entry_parity`: its
//! oracle runs the original C entry point on the original C function
//! parser (`oracle/effect_parser_funcs.c`), the shim side the Rust entry
//! point on the Rust one, and every function either keeps is compared by
//! what it holds (names, mapping, contents, param vars, the four
//! dependency lists by the names they point at). This file adds what that
//! comparison cannot see, each against the oracle:
//!
//! - which string each dependency entry points at (the function's own
//!   return type, one of its param vars' types, or the name of a struct,
//!   function, sampler or param in the parser): the C pushes the pointer,
//!   not a copy, and the shim must too;
//! - the four exported lookups on the same parser, by name and by strref,
//!   with duplicate, missing, empty and null names.
//!
//! The allocations left after `ep_free()` are compared by the entry parity's
//! fixed cases, which run in their own process (`bnum_allocs()` counts every
//! thread's).
//!
//! Inputs: the texts of `test_effect_parser_funcs` (the Tier 1 tables) and
//! random texts of structs, sampler states, params and functions whose
//! params and bodies name them, behind the C test's `{}` guard line so the
//! compile step never runs. Every `{` in a text is closed: the one
//! intentional difference, a text that ends inside a body (where the C
//! reads past the token array), is left out, and Tier 1 pins the port's side
//! (`edge_text_ends_inside_a_body`).

use core::ffi::{c_char, c_void};
use core::ptr;
use std::ffi::CString;

use obs_c_oracle::effect_parser_entry as entry;
use obs_c_oracle::effect_parser_funcs as c;
use obs_graphics::ffi::effect_lookups::gs_effect;
use obs_graphics::ffi::effect_parser::{ep_func, ep_param, ep_sampler, ep_struct, ep_var};
use obs_graphics::ffi::effect_parser_entry as rs_entry;
use obs_graphics::ffi::effect_parser_funcs as rs;
use obs_graphics::ffi::effect_parser_lifecycle::effect_parser;
use obs_util::ffi::darray::darray;
use obs_util::ffi::lexer::strref;
use proptest::prelude::*;

use super::effect_parser_funcs::{BODIES, DEPS, EOF, KEYWORDS, MIXED, SIGNATURES};

/// A parser and effect one side parsed a text into.
struct Parsed {
    ep: Box<effect_parser>,
    effect: Box<gs_effect>,
}

impl Parsed {
    /// `ep_init()` and `effect_init()`, then `ep_parse()` of the text behind
    /// the guard line: the shim's when `rust`, else the oracle's.
    fn new(text: &str, rust: bool) -> Self {
        // SAFETY: every field of both permits zero; the oracle initializes
        // them before anything reads them.
        let mut p = unsafe {
            Self {
                ep: Box::new(core::mem::zeroed()),
                effect: Box::new(core::mem::zeroed()),
            }
        };
        let text = CString::new(format!("{{}}\n{text}")).unwrap();
        let (ep, effect) = (p.ep(), (&raw mut *p.effect).cast::<c_void>());
        // SAFETY: a fresh parser and effect that stay put; the text
        // outlives the parse, which never reaches the compile step.
        unsafe {
            entry::oracle_effect_parser_entry_init(ep.cast(), effect);
            entry::oracle_effect_parser_entry_set_backend(ptr::null());
            let ok = if rust {
                rs_entry::ep_parse(ep, effect, text.as_ptr(), c"funcs.effect".as_ptr())
            } else {
                entry::oracle_ep_parse(ep.cast(), effect, text.as_ptr(), c"funcs.effect".as_ptr())
            };
            assert!(!ok, "the guard line fails the parse");
        }
        p
    }

    fn ep(&mut self) -> *mut effect_parser {
        &raw mut *self.ep
    }
}

impl Drop for Parsed {
    fn drop(&mut self) {
        let effect = (&raw mut *self.effect).cast::<c_void>();
        // SAFETY: an initialized parser and effect.
        unsafe { entry::oracle_effect_parser_entry_free(self.ep().cast(), effect) };
    }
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

/// Where a dependency entry points, by identity.
fn target(ep: &effect_parser, f: &ep_func, p: *mut c_char) -> String {
    if p == f.ret_type {
        return "ret_type".into();
    }
    // SAFETY: the parser's arrays and the function's vars, as parsed.
    unsafe {
        let named = |label: &str, names: Vec<*mut c_char>| {
            names
                .iter()
                .position(|&n| n == p)
                .map(|i| format!("{label}{i}"))
        };
        named(
            "var",
            items::<ep_var>(&f.param_vars)
                .iter()
                .map(|v| v.r#type)
                .collect(),
        )
        .or_else(|| {
            named(
                "struct",
                items::<ep_struct>(&ep.structs)
                    .iter()
                    .map(|s| s.name)
                    .collect(),
            )
        })
        .or_else(|| {
            named(
                "func",
                items::<ep_func>(&ep.funcs).iter().map(|f| f.name).collect(),
            )
        })
        .or_else(|| {
            named(
                "sampler",
                items::<ep_sampler>(&ep.samplers)
                    .iter()
                    .map(|s| s.name)
                    .collect(),
            )
        })
        .or_else(|| {
            named(
                "param",
                items::<ep_param>(&ep.params)
                    .iter()
                    .map(|p| p.name)
                    .collect(),
            )
        })
        .unwrap_or_else(|| "elsewhere".into())
    }
}

/// Every function's dependency entries, by where they point.
fn dep_targets(p: &mut Parsed) -> String {
    let ep = &*p.ep;
    let mut out = String::new();
    // SAFETY: the parser as parsed.
    for (i, f) in unsafe { items::<ep_func>(&ep.funcs) }.iter().enumerate() {
        for (label, da) in [
            ("func", &f.func_deps),
            ("struct", &f.struct_deps),
            ("param", &f.param_deps),
            ("sampler", &f.sampler_deps),
        ] {
            // SAFETY: a darray of char *.
            let deps: Vec<String> = unsafe { items::<*mut c_char>(da) }
                .iter()
                .map(|&d| target(ep, f, d))
                .collect();
            out += &format!("func{i} {label}: {}\n", deps.join(","));
        }
    }
    out
}

/// Parses the text on both sides and compares where each dependency
/// entry points.
fn check_text(text: &str) -> Result<(), TestCaseError> {
    let oracle = dep_targets(&mut Parsed::new(text, false));
    let shim = dep_targets(&mut Parsed::new(text, true));
    prop_assert_eq!(oracle, shim, "{:?}", text);
    Ok(())
}

#[test]
fn dep_targets_of_the_c_test_texts() {
    for table in [SIGNATURES, BODIES, DEPS, EOF, KEYWORDS, MIXED] {
        for (text, _) in table {
            check_text(text).unwrap();
        }
    }
}

/// A `struct strref` over `bytes`.
fn strref_of(bytes: &[u8]) -> strref {
    strref {
        array: bytes.as_ptr().cast(),
        len: bytes.len(),
    }
}

#[test]
fn lookups_on_one_parser() {
    let text = "struct A { float a; };\nstruct B { float b; };\nstruct A { float c; };\n\
                sampler_state s { Filter = Linear; };\nsampler_state A { Filter = Point; };\n\
                sampler_state s { Filter = Point; };\nuniform float c;\nuniform float A;\n\
                uniform float c;\nfloat4 g() { return 1; }\nfloat4 A() { return 2; }\n\
                float4 g() { return 3; }";
    let mut p = Parsed::new(text, false);
    let ep = p.ep();
    let names: &[&[u8]] = &[b"A", b"B", b"s", b"c", b"g", b"x", b"", b"AB", b"gg"];
    for &name in names {
        let cname = CString::new(name).unwrap();
        let r = strref_of(name);
        // SAFETY: a parsed parser, a C string and a strref over live bytes.
        unsafe {
            assert_eq!(
                rs::ep_getstruct(ep, cname.as_ptr()).cast::<c_void>(),
                c::oracle_funcs_ep_getstruct(ep.cast(), cname.as_ptr()),
                "struct {cname:?}"
            );
            assert_eq!(
                rs::ep_getsampler(ep, cname.as_ptr()).cast::<c_void>(),
                c::oracle_funcs_ep_getsampler(ep.cast(), cname.as_ptr()),
                "sampler {cname:?}"
            );
            assert_eq!(
                rs::ep_getfunc_strref(ep, &r).cast::<c_void>(),
                c::oracle_funcs_ep_getfunc_strref(ep.cast(), (&raw const r).cast()),
                "func {cname:?}"
            );
            assert_eq!(
                rs::ep_getparam_strref(ep, &r).cast::<c_void>(),
                c::oracle_funcs_ep_getparam_strref(ep.cast(), (&raw const r).cast()),
                "param {cname:?}"
            );
        }
    }
    // A strref with a null array is empty, and matches no named item.
    let null_ref = strref {
        array: ptr::null(),
        len: 3,
    };
    // SAFETY: as above.
    unsafe {
        assert_eq!(
            rs::ep_getfunc_strref(ep, &null_ref).cast::<c_void>(),
            c::oracle_funcs_ep_getfunc_strref(ep.cast(), (&raw const null_ref).cast()),
        );
        assert_eq!(
            rs::ep_getparam_strref(ep, &null_ref).cast::<c_void>(),
            c::oracle_funcs_ep_getparam_strref(ep.cast(), (&raw const null_ref).cast()),
        );
    }
}

#[test]
fn null_arguments() {
    // SAFETY: each shim checks its pointers first (the C dereferences them).
    unsafe {
        assert!(rs::ep_getstruct(ptr::null_mut(), c"A".as_ptr()).is_null());
        assert!(rs::ep_getsampler(ptr::null_mut(), c"A".as_ptr()).is_null());
        assert!(rs::ep_getfunc_strref(ptr::null_mut(), ptr::null()).is_null());
        assert!(rs::ep_getparam_strref(ptr::null_mut(), ptr::null()).is_null());
        let mut val = false;
        assert_eq!(
            rs::ep_check_for_keyword(ptr::null_mut(), c"in".as_ptr(), &mut val),
            -5
        );
        rs::ep_parse_function(ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
    }
    let mut p = Parsed::new("float4 g() { return 1; }", true);
    let ep = p.ep();
    // SAFETY: a parsed parser; a null name or strref finds nothing.
    unsafe {
        assert!(rs::ep_getstruct(ep, ptr::null()).is_null());
        assert!(rs::ep_getfunc_strref(ep, ptr::null()).is_null());
    }
}

/// A name the texts declare or use.
fn name() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec!["S", "T", "s", "c", "g", "f", "x", "def"])
}

/// One body token.
fn body_token() -> impl Strategy<Value = String> {
    prop_oneof![
        name().prop_map(String::from),
        prop::sample::select(vec![
            " ", "\n", "\t", ";", "(", ")", ".", ",", "+", "1", "\"}\""
        ])
        .prop_map(String::from),
        Just("{ x; }".to_owned()),
    ]
}

/// One function: a return type, a name, params with keywords and
/// mappings, an optional mapping, and a closed body.
fn function() -> impl Strategy<Value = String> {
    let kw = prop::sample::select(vec!["", "in ", "inout ", "out ", "uniform "]);
    let mapping = prop::option::of(prop::sample::select(vec!["POSITION", "TARGET", "1"]));
    let param = (kw, name(), name(), mapping.clone()).prop_map(|(k, t, n, m)| {
        format!(
            "{k}{t} {n}{}",
            m.map_or(String::new(), |m| format!(" : {m}"))
        )
    });
    (
        name(),
        name(),
        prop::collection::vec(param, 0..4),
        mapping,
        prop::collection::vec(body_token(), 0..12),
    )
        .prop_map(|(ret, n, params, m, body)| {
            format!(
                "{ret} {n}({}){} {{{}}}",
                params.join(", "),
                m.map_or(String::new(), |m| format!(" : {m}")),
                body.concat()
            )
        })
}

/// One top-level item.
fn item() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => function(),
        1 => name().prop_map(|n| format!("struct {n} {{ float4 a; }};")),
        1 => name().prop_map(|n| format!("sampler_state {n} {{ Filter = Linear; }};")),
        1 => name().prop_map(|n| format!("uniform float4 {n};")),
        1 => prop::sample::select(vec!["uniform uniform float u;", "const float4 h() {}", "float4 k(,)", "float4 k(float a) : {}"])
            .prop_map(String::from),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn dep_targets_of_random_texts(items in prop::collection::vec(item(), 1..6)) {
        check_text(&items.join("\n"))?;
    }
}
