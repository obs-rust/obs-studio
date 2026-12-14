//! Tier 3: the Rust C ABI shim (and through it the safe core) behaves like
//! the original `util/cf-lexer.c` preprocessor, compiled as the oracle: the
//! return value, the token stream, the defines, the dependencies and the
//! diagnostics are compared for source built from directive lines.
//!
//! Reminder: the mutation check (break the core, see this file fail) is done
//! once per port, not on every change.

use core::ffi::{CStr, c_char, c_int, c_void};
use core::mem::MaybeUninit;
use core::ptr;
use core::slice;
use std::env;
use std::fs;
use std::sync::LazyLock;

use obs_c_oracle::cf_preprocessor as c;
use obs_c_oracle::cf_tokenizer as clex;
use obs_c_oracle::darray::{OracleDarray, oracle_darray_free};
use obs_c_oracle::lexer::{
    OracleErrorData, OracleErrorItem, OracleStrref, oracle_error_data_buildstring,
};
use obs_util::ffi::cf_parser::cf_preprocessor;
use obs_util::ffi::cf_preprocessor as rs;
use obs_util::ffi::cf_tokenizer as rslex;
use obs_util::ffi::darray::{bfree, darray_free};
use obs_util::ffi::lexer::{error_data, error_data_buildstring, error_item, strref};
use proptest::prelude::*;

/// The `#include` fixtures' directory, in forward slashes so the generated
/// source is the same on every platform and contains no escape characters.
static DIR: LazyLock<String> = LazyLock::new(|| {
    let dir = env::temp_dir().join("obs-util-cf-parity");
    fs::create_dir_all(&dir).unwrap();
    let path = |name: &str| dir.join(name).to_string_lossy().replace('\\', "/");
    write_fixture(&dir, "a.inc", "#define A_VAL 1\nfrom_a\n");
    // The including file's directory is not used to resolve a nested
    // include (C prepends the *main* file's directory), so it is absolute.
    write_fixture(
        &dir,
        "nest.inc",
        &format!("#include \"{}\"\nfrom_nest\n", path("a.inc")),
    );
    write_fixture(
        &dir,
        "self.inc",
        &format!("#include \"{}\"\nfrom_self\n", path("self.inc")),
    );
    write_fixture(
        &dir,
        "x.inc",
        &format!("#include \"{}\"\nfrom_x\n", path("y.inc")),
    );
    write_fixture(
        &dir,
        "y.inc",
        &format!("#include \"{}\"\nfrom_y\n", path("x.inc")),
    );
    write_fixture(&dir, "e.inc", "ok\n#undef 3\n");
    write_fixture(&dir, "empty.inc", "");
    path("")
});

/// Writes one fixture so a reader never sees it half written. nextest runs
/// each test of this file in its own process, and every process rewrites the
/// same files: a plain `fs::write` truncates the file first, so a case in
/// another process could read it empty or cut short, and the two sides then
/// disagree or the case crashes. A fixture that already holds `text` is left
/// alone; otherwise a finished, process-private copy is renamed over it in
/// one step. Windows refuses that rename while another process has the
/// fixture open, which only happens once a writer has finished it, so a
/// failed rename is fine when the fixture holds `text`.
fn write_fixture(dir: &std::path::Path, name: &str, text: &str) {
    let target = dir.join(name);
    if fs::read(&target).is_ok_and(|have| have == text.as_bytes()) {
        return;
    }
    let staged = dir.join(format!("{name}.{}.tmp", std::process::id()));
    fs::write(&staged, text).unwrap();
    if let Err(err) = fs::rename(&staged, &target) {
        let _ = fs::remove_file(&staged);
        let have = fs::read(&target).unwrap_or_default();
        assert_eq!(have, text.as_bytes(), "{}: {err}", target.display());
    }
}

/// Whole lines, so every piece is a directive or text as the preprocessor
/// sees it when it opens a file.
static PIECES: LazyLock<Vec<String>> = LazyLock::new(|| {
    let dir = &*DIR;
    let mut pieces: Vec<String> = [
        "#define FOO 3\n",
        "#define FOO\n",
        "#define FOO 0x10\n",
        "#define M(x) x\n",
        "#define M(a, b) a + b\n",
        "#undef FOO\n",
        "#undef NOPE\n",
        "#ifdef FOO\n",
        "#ifndef FOO\n",
        "#if FOO\n",
        "#if FOO == 3\n",
        "#if 0x10 == 16\n",
        "#if 1\n",
        "#if 0\n",
        "#if 2 >= 3\n",
        "#elif 1\n",
        "#elif FOO != 0\n",
        "#else\n",
        "#endif\n",
        "#pragma once\n",
        "#define\n",
        "#bogus\n",
        "#include <s.inc>\n",
        "text\n",
        "FOO\n",
        "M(1, 2)\n",
        "M(1)\n",
        "A_VAL\n",
        "\n",
        " \t\n",
        "x y z\n",
        // No newline at the end of the source.
        "#define FOO 3",
        "#if 1",
    ]
    .iter()
    .map(|piece| (*piece).to_owned())
    .collect();
    pieces.push(format!("#include \"{dir}a.inc\"\n"));
    pieces.push(format!("#include \"{dir}nest.inc\"\n"));
    pieces.push(format!("#include \"{dir}nope.inc\"\n"));
    pieces
});

/// What the preprocessor produced, as comparable values.
#[derive(Debug, PartialEq)]
struct Snapshot {
    ok: bool,
    tokens: Vec<(c_int, Vec<u8>)>,
    defines: Vec<(Vec<u8>, bool, Vec<u8>)>,
    dependencies: Vec<(Vec<u8>, Vec<u8>)>,
    errors: Option<Vec<u8>>,
}

fn nul(v: &[u8]) -> Vec<u8> {
    let mut v = v.to_vec();
    v.push(0);
    v
}

/// # Safety
///
/// `array` must be NULL with `num` 0, or hold `num` items of `T`.
unsafe fn items<'a, T>(array: *mut c_void, num: usize) -> &'a [T] {
    if array.is_null() || num == 0 {
        &[]
    } else {
        // SAFETY: per the contract.
        unsafe { slice::from_raw_parts(array.cast::<T>(), num) }
    }
}

/// # Safety
///
/// `str` must describe live bytes, or be a cleared strref.
unsafe fn c_bytes(str: &OracleStrref) -> Vec<u8> {
    if str.array.is_null() {
        Vec::new()
    } else {
        // SAFETY: per the contract.
        unsafe { slice::from_raw_parts(str.array.cast::<u8>(), str.len) }.to_vec()
    }
}

/// # Safety
///
/// `str` must describe live bytes, or be a cleared strref.
unsafe fn rs_bytes(str: &strref) -> Vec<u8> {
    if str.array.is_null() {
        Vec::new()
    } else {
        // SAFETY: per the contract.
        unsafe { slice::from_raw_parts(str.array.cast::<u8>(), str.len) }.to_vec()
    }
}

/// # Safety
///
/// `p` must be NULL or NUL-terminated.
unsafe fn bytes(p: *const c_char) -> Vec<u8> {
    if p.is_null() {
        Vec::new()
    } else {
        // SAFETY: per the contract.
        unsafe { CStr::from_ptr(p) }.to_bytes().to_vec()
    }
}

/// A `cf_token_array_t` up to its end marker: type and text of each token.
///
/// # Safety
///
/// `array` must be NULL with `num` 0, or hold `num` live tokens.
unsafe fn c_tokens(array: *mut c_void, num: usize) -> Vec<(c_int, Vec<u8>)> {
    // SAFETY: per the contract.
    unsafe { items::<clex::OracleCfToken>(array, num) }
        .iter()
        .take_while(|token| token.kind != 0)
        .map(|token| (token.kind, unsafe { c_bytes(&token.str) }))
        .collect()
}

/// # Safety
///
/// `array` must be NULL with `num` 0, or hold `num` live tokens.
unsafe fn rs_tokens(array: *mut c_void, num: usize) -> Vec<(c_int, Vec<u8>)> {
    // SAFETY: per the contract.
    unsafe { items::<rslex::cf_token>(array, num) }
        .iter()
        .take_while(|token| token.r#type != 0)
        .map(|token| (token.r#type, unsafe { rs_bytes(&token.str) }))
        .collect()
}

/// Runs the C preprocessor on `src`, as the oracle compiled it.
fn c_snapshot(src: &[u8]) -> Snapshot {
    c_snapshot_with(src, None)
}

/// Runs the C preprocessor on `src`, after `cf_preprocessor_add_def` of a
/// define named `added` with no tokens, the way `ep_parse` adds the graphics
/// name.
fn c_snapshot_with(src: &[u8], added: Option<&'static CStr>) -> Snapshot {
    let src = nul(src);
    let file = nul(b"t.c");

    // SAFETY: every struct is initialized before use; `lex`, `pp`, `ed` and
    // the strings outlive the calls, and the free functions get back exactly
    // what they allocated.
    unsafe {
        let mut lex = MaybeUninit::<clex::OracleCfLexer>::uninit();
        clex::oracle_cf_lexer_init(lex.as_mut_ptr());
        let lex = lex.assume_init_mut();
        clex::oracle_cf_lexer_lex(lex, src.as_ptr().cast(), file.as_ptr().cast());

        let mut pp = MaybeUninit::<c::OracleCfPreprocessor>::uninit();
        c::oracle_cf_preprocessor_init(pp.as_mut_ptr());
        let pp = pp.assume_init_mut();

        if let Some(name) = added {
            let mut def = MaybeUninit::<c::OracleCfDef>::zeroed().assume_init();
            def.name.str.array = name.as_ptr();
            def.name.str.len = name.to_bytes().len();
            def.name.unmerged_str.array = name.as_ptr();
            def.name.unmerged_str.len = name.to_bytes().len();
            c::oracle_cf_preprocessor_add_def(pp, &raw mut def);
        }

        let mut ed = MaybeUninit::<OracleErrorData>::zeroed();
        let ed = ed.assume_init_mut();

        let ok = c::oracle_cf_preprocess(pp, lex, ed);

        let snapshot = Snapshot {
            ok,
            tokens: c_tokens(pp.tokens.array, pp.tokens.num),
            defines: items::<c::OracleCfDef>(pp.defines.array, pp.defines.num)
                .iter()
                .map(|def| {
                    (
                        c_bytes(&def.name.str),
                        def.macro_,
                        c_tokens(def.tokens.array, def.tokens.num)
                            .into_iter()
                            .flat_map(|(_, text)| text)
                            .collect(),
                    )
                })
                .collect(),
            dependencies: items::<clex::OracleCfLexer>(pp.dependencies.array, pp.dependencies.num)
                .iter()
                .map(|dep| {
                    (
                        bytes(dep.file),
                        c_tokens(dep.tokens.array, dep.tokens.num)
                            .into_iter()
                            .flat_map(|(_, text)| text)
                            .collect(),
                    )
                })
                .collect(),
            errors: {
                let built = oracle_error_data_buildstring(ed);
                let text = (!built.is_null()).then(|| bytes(built));
                if !built.is_null() {
                    bfree(built.cast());
                }
                text
            },
        };

        c::oracle_cf_preprocessor_free(pp);
        clex::oracle_cf_lexer_free(lex);
        for item in items::<OracleErrorItem>(ed.errors.array, ed.errors.num) {
            bfree(item.error.cast());
        }
        oracle_darray_free(ptr::from_mut(&mut ed.errors).cast::<OracleDarray>());
        snapshot
    }
}

/// Runs the Rust preprocessor on `src`.
fn rs_snapshot(src: &[u8]) -> Snapshot {
    rs_snapshot_with(src, None)
}

/// [`c_snapshot_with`] on the Rust shim.
fn rs_snapshot_with(src: &[u8], added: Option<&'static CStr>) -> Snapshot {
    let src = nul(src);
    let file = nul(b"t.c");

    // SAFETY: as in [`c_snapshot`], with the shim in place of the oracle.
    unsafe {
        let mut lex = MaybeUninit::<rslex::cf_lexer>::uninit();
        rslex::cf_lexer_init(lex.as_mut_ptr());
        let lex = lex.assume_init_mut();
        rslex::cf_lexer_lex(lex, src.as_ptr().cast(), file.as_ptr().cast());

        let mut pp = MaybeUninit::<cf_preprocessor>::uninit();
        rs::cf_preprocessor_init(pp.as_mut_ptr());
        let pp = pp.assume_init_mut();

        if let Some(name) = added {
            let mut def = MaybeUninit::<rs::cf_def>::zeroed().assume_init();
            def.name.str.array = name.as_ptr();
            def.name.str.len = name.to_bytes().len();
            def.name.unmerged_str.array = name.as_ptr();
            def.name.unmerged_str.len = name.to_bytes().len();
            rs::cf_preprocessor_add_def(pp, &raw mut def);
        }

        let mut ed = MaybeUninit::<error_data>::zeroed();
        let ed = ed.assume_init_mut();

        let ok = rs::cf_preprocess(pp, lex, ed);

        let snapshot = Snapshot {
            ok,
            tokens: rs_tokens(pp.tokens.array, pp.tokens.num),
            defines: items::<rs::cf_def>(pp.defines.array, pp.defines.num)
                .iter()
                .map(|def| {
                    (
                        rs_bytes(&def.name.str),
                        def.macro_,
                        rs_tokens(def.tokens.array, def.tokens.num)
                            .into_iter()
                            .flat_map(|(_, text)| text)
                            .collect(),
                    )
                })
                .collect(),
            dependencies: items::<rslex::cf_lexer>(pp.dependencies.array, pp.dependencies.num)
                .iter()
                .map(|dep| {
                    (
                        bytes(dep.file),
                        rs_tokens(dep.tokens.array, dep.tokens.num)
                            .into_iter()
                            .flat_map(|(_, text)| text)
                            .collect(),
                    )
                })
                .collect(),
            errors: {
                let built = error_data_buildstring(ed);
                let text = (!built.is_null()).then(|| bytes(built));
                if !built.is_null() {
                    bfree(built.cast());
                }
                text
            },
        };

        rs::cf_preprocessor_free(pp);
        rslex::cf_lexer_free(lex);
        for item in items::<error_item>(ed.errors.array, ed.errors.num) {
            bfree(item.error.cast());
        }
        darray_free(ptr::from_mut(&mut ed.errors));
        snapshot
    }
}

/// One directive or text line, in any order, with at most three open `#if`
/// blocks. Blocks left open are closed at the end.
///
/// Every piece but the last is followed by a newline, so a piece that has none
/// (`#define FOO 3`) is only a case of "no newline at the end of the source".
/// Joined to the next line it would define `FOO` in terms of itself
/// (`#define FOO 3#ifdef FOO`). Both sides now stop at the name being
/// expanded (#6525, `self_reference_test`), but such a case says nothing
/// about the directive the generator meant to test.
fn source() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(0..PIECES.len(), 0..=12).prop_map(|lines| {
        let mut chosen: Vec<&str> = Vec::new();
        let mut depth = 0;
        for line in lines {
            let piece = PIECES[line].as_str();
            let nests = piece.starts_with("#if");
            if nests && depth == 3 {
                continue;
            }
            if nests {
                depth += 1;
            } else if piece.starts_with("#endif") && depth != 0 {
                depth -= 1;
            }
            chosen.push(piece);
        }

        let mut source = Vec::new();
        for (i, piece) in chosen.iter().enumerate() {
            source.extend_from_slice(piece.as_bytes());
            let at_end_of_source = i + 1 == chosen.len() && depth == 0;
            if !at_end_of_source && !piece.ends_with('\n') {
                source.push(b'\n');
            }
        }
        for _ in 0..depth {
            source.extend_from_slice(b"#endif\n");
        }
        source
    })
}

/// Runs `body` on a thread whose stack fits the deepest case the generator
/// makes: C and the port both recurse per include, and a debug build's frames
/// for those do not always fit the test thread's default stack.
fn on_deep_stack<T: Send + 'static>(body: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(body)
        .expect("deep-stack thread")
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

#[test]
fn empty_source_test() {
    // `cf_lexer_lex("")` builds no tokens, so `cf_preprocess` returns false
    // and produces nothing.
    let ours = rs_snapshot(b"");
    assert!(!ours.ok);
    assert!(ours.tokens.is_empty() && ours.defines.is_empty());
    assert_eq!(ours, c_snapshot(b""));
}

#[test]
fn fixed_source_test() {
    // The `test_cf_lexer.c` define case, spelled out.
    let ours = rs_snapshot(b"#define FOO 3\nint a = FOO;");
    let text: Vec<u8> = ours.tokens.iter().flat_map(|(_, t)| t.clone()).collect();
    assert_eq!(text, b"\nint a =  3;");
    assert_eq!(ours.defines.len(), 1);
    assert_eq!(ours, c_snapshot(b"#define FOO 3\nint a = FOO;"));

    let include = format!("#include \"{}a.inc\"\nA_VAL x", DIR.as_str());
    let ours = rs_snapshot(include.as_bytes());
    let text: Vec<u8> = ours.tokens.iter().flat_map(|(_, t)| t.clone()).collect();
    assert_eq!(text, b"\nfrom_a\n\n 1 x");
    assert_eq!(ours.dependencies.len(), 1);
    assert_eq!(ours, c_snapshot(include.as_bytes()));

    let missing = format!("#include \"{}nope.inc\"\nx", DIR.as_str());
    let ours = rs_snapshot(missing.as_bytes());
    assert!(ours.errors.is_some());
    assert_eq!(ours, c_snapshot(missing.as_bytes()));
}

/// #6525: self-referencing defines, which both sides expanded by recursing
/// until the stack overflowed, now stop at the name being expanded, the
/// same way on both sides.
#[test]
fn self_reference_test() {
    for src in [
        "#define A A\nA",
        "#define A B\n#define B A\nA",
        "#define A B\n#define B A\nB",
        "#define F(x) F(x)\nF(1)",
        "#define F(x) G(x)\n#define G(y) F(y)\nF(1) G(2)",
        "#define ADD(a, b) (a+b)\nADD(ADD(1,2), 3)",
    ] {
        let ours = rs_snapshot(src.as_bytes());
        assert_eq!(ours, c_snapshot(src.as_bytes()), "{src:?}");
    }
}

/// #6524: include cycles, an error inside an included file and empty
/// included files. C recursed until the stack overflowed, counted the
/// position in the main file's text, and dereferenced NULL.
#[test]
fn include_safety_test() {
    for names in [
        &["self"][..],
        &["self", "self"],
        &["x"],
        &["x", "y", "x"],
        &["e"],
        &["empty"],
        &["empty", "empty"],
    ] {
        let mut src = String::new();
        for name in names {
            src.push_str(&format!("#include \"{}{name}.inc\"\n", DIR.as_str()));
        }
        src.push('x');
        let ours = rs_snapshot(src.as_bytes());
        assert_eq!(ours, c_snapshot(src.as_bytes()), "{names:?}");
        assert_eq!(ours.errors.is_some(), names == ["e"], "{names:?}");
    }
}

/// #6500: both sides keep the nesting on the heap, so deep nesting gives the
/// same tokens and errors on a 512 KiB stack. The recursion
/// overflowed it. A macro call that the text does not close is in
/// `cf_preprocessor.rs`: C steps past its last token there (#6523).
/// #6523: an error at the end marker of a define's value, a macro use at
/// the very end of a stream, and a define added with no tokens. C
/// dereferenced the marker's NULL lexer, stepped the cursor past the end
/// marker, and walked the define's NULL token array.
#[test]
fn terminator_test() {
    for src in [
        "#define F(x) x\n#define G F\nG",
        "#define F(x) x\n#define G F\nG(1)",
        "#define F(x) x\n#define G F(\nG",
        "#define F(x) x\n#define G F(1\nG)",
        "#define F(x) x\n#define G F(1,\nG 2)",
        "#define F(x) x\nF",
        "#define F(x) x\nF(",
        "#define F(x) x\nF(1",
        "#define F(x) x\nF(1,",
        "#define F(x, y) x y\n#define G(a) F(a\nG(1) 2)",
    ] {
        let ours = rs_snapshot(src.as_bytes());
        assert_eq!(ours, c_snapshot(src.as_bytes()), "{src:?}");
    }

    for src in [
        "a _OPENGL b",
        "_OPENGL",
        "#define G _OPENGL\nG",
        "#ifdef _OPENGL\nx\n#endif",
    ] {
        let ours = rs_snapshot_with(src.as_bytes(), Some(c"_OPENGL"));
        assert_eq!(
            ours,
            c_snapshot_with(src.as_bytes(), Some(c"_OPENGL")),
            "{src:?}"
        );
    }
}

#[test]
fn deep_nesting_test() {
    const LEVELS: usize = 1000;
    let chain = |last: &str, tail: &str| {
        let mut src: String = (0..LEVELS - 1)
            .map(|i| format!("#define D{i} D{}\n", i + 1))
            .collect();
        src += &format!("#define D{} {last}\n{tail}", LEVELS - 1);
        src
    };
    let nested = |start: &str, open: &str, middle: &str, close: &str| {
        format!(
            "{start}{}{middle}{}",
            open.repeat(LEVELS),
            close.repeat(LEVELS)
        )
    };
    let sources = [
        chain("1", "D0"),
        chain("1", "#if D0\nx\n#endif"),
        chain("D0", "D0 D1"),
        chain("D7", "#if D0\nx\n#endif"),
        nested("#define F(a) a\n", "F(", "1", ")"),
        nested("#define F(a, b) a b\n", "F(", "1", ", 2)"),
        nested("#define F(a) a\n", "F((", "1", "))"),
        nested("#define X\n", "#ifdef X\n", "1\n", "#endif\n"),
        nested("", "#if 1\n", "1\n", "#else\n2\n#endif\n"),
        // All ignored, and left open at the end.
        nested("#ifdef NOPE\n", "#if 1\n", "x\n", "#endif\n"),
        nested("#if 0\n", "#elif 0\n", "#else\nx\n", "#endif\n"),
    ];
    std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(move || {
            for src in &sources {
                let ours = rs_snapshot(src.as_bytes());
                assert!(ours == c_snapshot(src.as_bytes()), "{}", &src[..40]);
            }
        })
        .unwrap()
        .join()
        .unwrap();
}

/// #6500: `#if` on a define that names itself, which C followed until the
/// stack overflowed, has no value on both sides.
#[test]
fn if_define_cycle_test() {
    for src in [
        "#define A A\n#if A\nx",
        "#define A B\n#define B A\n#if A == 1\nx",
        "#define A B\n#define B C\n#define C B\n#if 1 == A\nx",
    ] {
        let ours = rs_snapshot(src.as_bytes());
        assert!(ours.errors.is_some(), "{src:?}");
        assert_eq!(ours, c_snapshot(src.as_bytes()), "{src:?}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(256)))]

    #[test]
    fn cf_preprocess_matches_c(src in source()) {
        let (ours, theirs) = on_deep_stack(move || (rs_snapshot(&src), c_snapshot(&src)));
        prop_assert_eq!(ours, theirs);
    }
}
