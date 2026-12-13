//! Tier 1: safe-core tests. The `*_test` functions mirror
//! `test/cmocka/test_cf_preprocessor.c` one for one (`check_pp` is its
//! assertion set: joined output, token count, define and dependency counts,
//! error count and error text), and the `preprocess_*_test` cases mirror the
//! preprocessor part of `test/cmocka/test_cf_lexer.c`.
//!
//! `check_pp` in C also asserts `cf_preprocess` returns true. Here a lexer
//! that stopped at an unterminated comment is the only `false`; the empty
//! source case and the `add`/`remove` calls that need C token pointers are
//! in `cf_preprocessor_parity.rs`, which drives the shim.
//!
//! Files for `#include` live in a temporary directory instead of the working
//! directory the C test uses.

use obs_c_oracle as _; // links the test allocator
use obs_util::cf_preprocessor::{IncludeFiles, Lexer, Lexers, Preprocessor};
use obs_util::cf_tokenizer::CfTokenType;
use obs_util::lexer::{ErrorItem, build_error_string};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::sync::LazyLock;

const MAIN: &str = "cf_pp_test/main.c";

/// `setup_files`: the files the include cases read.
const FIXTURES: &[(&str, &str)] = &[
    ("cf_pp_test/a.inc", "#define A_VAL 1\nfrom_a\n"),
    ("cf_pp_test/nest.inc", "#include \"b.inc\"\n"),
    ("cf_pp_test/b.inc", "#define B_VAL 2\nfrom_b\n"),
    ("cf_pp_test/sys/s.inc", "#define S_VAL 9\nfrom_s\n"),
    ("cf_pp_test/self.inc", "#include \"self.inc\"\nfrom_self\n"),
    ("cf_pp_test/x.inc", "#include \"y.inc\"\nfrom_x\n"),
    ("cf_pp_test/y.inc", "#include \"x.inc\"\nfrom_y\n"),
    ("cf_pp_test/empty.inc", ""),
];

/// The directory the fixtures are written under, once per test process.
static ROOT: LazyLock<PathBuf> = LazyLock::new(|| {
    let root = env::temp_dir().join("obs-util-cf-preprocessor");
    for (path, text) in FIXTURES {
        write_fixture(&root.join(path), text);
    }
    root
});

/// Writes one fixture so a reader never sees it half written. nextest runs
/// each test of this file in its own process, and every process rewrites the
/// same files: a plain `fs::write` truncates the file first, so a case in
/// another process could read it empty (#6667, as #6442 was for the parity
/// file). A fixture that already holds `text` is left alone; otherwise a
/// finished, process-private copy is renamed over it in one step. Windows
/// refuses that rename while another process has the fixture open, which
/// only happens once a writer has finished it, so a failed rename is fine
/// when the fixture holds `text`.
fn write_fixture(target: &std::path::Path, text: &str) {
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    if fs::read(target).is_ok_and(|have| have == text.as_bytes()) {
        return;
    }
    let mut staged = target.as_os_str().to_owned();
    staged.push(format!(".{}.tmp", std::process::id()));
    let staged = PathBuf::from(staged);
    fs::write(&staged, text).unwrap();
    if let Err(err) = fs::rename(&staged, target) {
        let _ = fs::remove_file(&staged);
        let have = fs::read(target).unwrap_or_default();
        assert_eq!(have, text.as_bytes(), "{}: {err}", target.display());
    }
}

/// `os_fopen` plus `os_fread_utf8`, resolved under [`ROOT`].
struct Files;

impl IncludeFiles for Files {
    fn read(&mut self, path: &[u8]) -> Option<Vec<u8>> {
        let path = std::str::from_utf8(path).ok()?;
        fs::read(ROOT.join(path)).ok()
    }
}

/// The tokens before the end marker, and their joined text.
fn output(lexers: &Lexers, pp: &Preprocessor) -> (String, usize) {
    let mut out = Vec::new();
    let mut count = 0;
    for token in pp.tokens.iter() {
        if token.ty == CfTokenType::None {
            break;
        }
        out.extend_from_slice(lexers.text(*token));
        count += 1;
    }
    (String::from_utf8(out).unwrap(), count)
}

/// The diagnostics as `error_data_buildstring` prints them.
fn build_string(pp: &Preprocessor) -> String {
    let items: Vec<ErrorItem<'_>> = pp
        .diagnostics
        .iter()
        .map(|diagnostic| ErrorItem {
            file: Some(&diagnostic.file),
            row: diagnostic.row,
            column: diagnostic.column,
            error: Some(&diagnostic.message),
        })
        .collect();
    String::from_utf8(build_error_string(&items).unwrap_or_default()).unwrap()
}

/// `check_pp`: preprocess `src` and compare everything the C test compares.
#[allow(clippy::too_many_arguments)] // check_pp takes the C test's eight
fn check_pp(
    src: &str,
    file: &str,
    out: &str,
    ntok: usize,
    defines: usize,
    deps: usize,
    errors: usize,
    msg: Option<&str>,
) {
    let mut lexers = Lexers {
        list: vec![Lexer::new(file.as_bytes(), src.as_bytes())],
    };
    let mut pp = Preprocessor::new();
    assert!(
        pp.preprocess(&mut lexers, &mut Files),
        "{src:?} preprocesses"
    );

    let (joined, count) = output(&lexers, &pp);
    assert_eq!(joined, out, "joined output of {src:?}");
    assert_eq!(count, ntok, "token count of {src:?}");
    assert_eq!(pp.defines.len(), defines, "defines of {src:?}");
    assert_eq!(pp.dependencies.len(), deps, "dependencies of {src:?}");

    match msg {
        Some(msg) => {
            assert_eq!(pp.diagnostics.len(), errors, "error count of {src:?}");
            assert_eq!(build_string(&pp), msg, "error text of {src:?}");
        }
        None => assert_eq!(pp.diagnostics.len(), 0, "errors of {src:?}"),
    }
}

#[test]
fn include_test() {
    // The file is read relative to the including file. Its directive line
    // stays as a newline, and its defines are kept.
    check_pp(
        "#include \"a.inc\"\nA_VAL x",
        MAIN,
        "\nfrom_a\n\n 1 x",
        8,
        1,
        1,
        0,
        None,
    );

    // An include inside an include: both files are dependencies.
    check_pp(
        "#include \"nest.inc\"\nB_VAL",
        MAIN,
        "\nfrom_b\n\n\n 2",
        7,
        1,
        2,
        0,
        None,
    );

    // Twice: the text comes twice, the define is added twice, the file is
    // one dependency.
    check_pp(
        "#include \"a.inc\"\n#include \"a.inc\"\nA_VAL",
        MAIN,
        "\nfrom_a\n\n\nfrom_a\n\n 1",
        10,
        2,
        1,
        0,
        None,
    );
}

/// #6524: a file is not included again inside its own include, the rule
/// #6525 has for a define. It stays includable after its include ends.
#[test]
fn include_cycle_test() {
    check_pp(
        "#include \"self.inc\"\nx",
        MAIN,
        "\nfrom_self\n\nx",
        5,
        0,
        1,
        0,
        None,
    );
    check_pp(
        "#include \"self.inc\"\n#include \"self.inc\"\nx",
        MAIN,
        "\nfrom_self\n\n\nfrom_self\n\nx",
        9,
        0,
        1,
        0,
        None,
    );

    // Two files that include each other.
    check_pp(
        "#include \"x.inc\"\nz",
        MAIN,
        "\nfrom_y\n\nfrom_x\n\nz",
        8,
        0,
        2,
        0,
        None,
    );
}

/// #6524: an empty included file adds nothing.
#[test]
fn include_empty_test() {
    check_pp("#include \"empty.inc\"\nx", MAIN, "\nx", 2, 0, 1, 0, None);
}

#[test]
fn include_errors_test() {
    // The error text runs from the path token to the end of the source,
    // not only the path.
    check_pp(
        "#include \"nope.inc\"\nx",
        MAIN,
        "\nx",
        2,
        0,
        0,
        1,
        Some("cf_pp_test/main.c (1, 10): Could not open file '\"nope.inc\"\nx'\n"),
    );

    check_pp(
        "#include x\ny",
        MAIN,
        "\ny",
        2,
        0,
        0,
        1,
        Some("cf_pp_test/main.c (1, 10): Expected string\n"),
    );
}

#[test]
fn include_sys_test() {
    // <...> includes are skipped without an error, with or without a
    // system include directory.
    check_pp("#include <s.inc>\nS_VAL", MAIN, "\nS_VAL", 2, 0, 0, 0, None);
    check_pp("#include <s.inc>\nS_VAL", MAIN, "\nS_VAL", 2, 0, 0, 0, None);
}

#[test]
fn macro_params_test() {
    check_pp(
        "#define ADD(a, b) a + b\nADD(1, 2);",
        "t.c",
        "\n  1  +   2 ;",
        13,
        1,
        0,
        0,
        None,
    );

    // An argument that is itself a call is expanded.
    check_pp(
        "#define ADD(a, b) (a+b)\nADD(ADD(1,2), 3)",
        "t.c",
        "\n (  ( 1 + 2 ) +  3 )",
        21,
        1,
        0,
        0,
        None,
    );
}

#[test]
fn macro_params_errors_test() {
    // Too few: the missing parameter stays as its name.
    check_pp(
        "#define ADD(a, b) a + b\nADD(1)",
        "t.c",
        "\n  1  + b",
        9,
        1,
        0,
        1,
        Some("t.c (2, 6): Mismatching number of macro parameters\n"),
    );

    // Too many: the extra argument is dropped.
    check_pp(
        "#define ADD(a, b) a + b\nADD(1, 2, 3)",
        "t.c",
        "\n  1  +   2 ",
        12,
        1,
        0,
        1,
        Some("t.c (2, 12): Mismatching number of macro parameters\n"),
    );

    // No call: the body is inserted with the parameter names.
    check_pp(
        "#define ADD(a, b) a + b\nADD;",
        "t.c",
        "\n a + b",
        7,
        1,
        0,
        1,
        Some("t.c (2, 4): Expected '('\n"),
    );

    // An unterminated parameter list: no define, the call stays.
    check_pp(
        "#define ADD(a, b a + b\nADD(1,2)",
        "t.c",
        "\nADD(1,2)",
        7,
        0,
        0,
        1,
        Some("t.c (1, 18): Expected ',' or ')'\n"),
    );
}

#[test]
fn undef_test() {
    check_pp(
        "#define FOO 1\n#undef FOO\nFOO",
        "t.c",
        "\n\nFOO",
        3,
        0,
        0,
        0,
        None,
    );
    check_pp("#undef NOPE\nx", "t.c", "\nx", 2, 0, 0, 0, None);

    // A second #define adds a second entry; the first one is used.
    check_pp(
        "#define FOO 1\n#define FOO 2\nFOO",
        "t.c",
        "\n\n 1",
        4,
        2,
        0,
        0,
        None,
    );
}

#[test]
fn ifndef_nested_test() {
    check_pp(
        "#ifndef FOO\nyes\n#else\nno\n#endif",
        "t.c",
        "\nyes\n",
        3,
        0,
        0,
        0,
        None,
    );
    check_pp(
        "#define FOO\n#ifndef FOO\nyes\n#else\nno\n#endif",
        "t.c",
        "\n\nno\n",
        4,
        1,
        0,
        0,
        None,
    );

    // A block inside a skipped block is skipped as a whole.
    check_pp(
        "#ifdef A\n#ifdef B\nab\n#else\nanb\n#endif\n#else\nna\n#endif",
        "t.c",
        "\nna\n",
        3,
        0,
        0,
        0,
        None,
    );

    // A #define in a skipped block is not added.
    check_pp(
        "#ifdef A\n#define X 1\n#endif\nX",
        "t.c",
        "\nX",
        2,
        0,
        0,
        0,
        None,
    );
}

#[test]
fn expansion_test() {
    // A define whose value is another define is expanded again.
    check_pp(
        "#define A B\n#define B 3\nA",
        "t.c",
        "\n\n  3",
        5,
        2,
        0,
        0,
        None,
    );

    // A backslash continues the value on the next line.
    check_pp(
        "#define M 1 \\\n + 2\nM",
        "t.c",
        "\n 1  + 2",
        7,
        1,
        0,
        0,
        None,
    );

    // A '#' that is not first on its line is plain text.
    check_pp(
        "x # define Y 1\nY",
        "t.c",
        "x # define Y 1\nY",
        11,
        0,
        0,
        0,
        None,
    );
}

/// #6525: a name is not expanded again inside its own expansion (the C
/// rule), so a define that refers to itself, directly or through other
/// defines, leaves its name as a plain token instead of recursing until the
/// stack overflows. A name stays expandable in its own macro arguments
/// (`macro_params_test`'s `ADD(ADD(1,2), 3)`).
#[test]
fn self_reference_test() {
    check_pp("#define A A\nA", "t.c", "\n A", 3, 1, 0, 0, None);

    // A -> B -> A stops at the second A.
    check_pp(
        "#define A B\n#define B A\nA",
        "t.c",
        "\n\n  A",
        5,
        2,
        0,
        0,
        None,
    );

    // The same cycle entered from B stops at the second B.
    check_pp(
        "#define A B\n#define B A\nB",
        "t.c",
        "\n\n  B",
        5,
        2,
        0,
        0,
        None,
    );

    // A function-like macro whose body calls itself: the inner F stays a
    // name, its argument is still substituted.
    check_pp(
        "#define F(x) F(x)\nF(1)",
        "t.c",
        "\n F( 1 )",
        8,
        1,
        0,
        0,
        None,
    );

    // Two uses in a row each expand once.
    check_pp("#define A A\nA A", "t.c", "\n A  A", 6, 1, 0, 0, None);
}

/// #6500: the nesting depth is bounded only by the length of the source. The
/// stack here is that of a macOS secondary thread, which overflowed. Debug
/// frames are large, so fewer levels than test_cf_preprocessor_depth.c do.
#[test]
fn nesting_depth_test() {
    const LEVELS: usize = 2000;
    let chain = |levels: usize, prefix: &str, params: &str, last: &str, tail: &str| {
        let mut src: String = (0..levels - 1)
            .map(|i| format!("#define {prefix}{i}{params} {prefix}{}{params}\n", i + 1))
            .collect();
        src += &format!("#define {prefix}{}{params} {last}\n{tail}", levels - 1);
        src
    };
    let nested =
        |open: &str, close: &str| format!("{}1\n{}", open.repeat(LEVELS), close.repeat(LEVELS));
    let sources = [
        chain(LEVELS, "D", "", "1", "D0"),
        chain(LEVELS, "D", "", "1", "#if D0\n1\n#endif"),
        // Each level keeps its arguments, so the memory is quadratic.
        chain(500, "G", "(x)", "x", "G0(1)"),
        format!(
            "#define F(a) a\n{}1{}",
            "F(".repeat(LEVELS),
            ")".repeat(LEVELS)
        ),
        nested("#ifndef X\n", "#endif\n"),
        nested("#if 1\n", "#endif\n"),
        format!("#if 0\n{}#else\n1\n#endif\n", "#elif 0\n".repeat(LEVELS)),
    ];
    std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(move || {
            for src in &sources {
                let mut lexers = Lexers::default();
                lexers.list.push(Lexer::new(b"t.c", src.as_bytes()));
                let mut pp = Preprocessor::new();
                assert!(pp.preprocess(&mut lexers, &mut Files));
                let (out, _) = output(&lexers, &pp);
                assert_eq!(out.trim(), "1", "{}", &src[..40]);
                assert_eq!(build_string(&pp), "", "{}", &src[..40]);
            }
        })
        .unwrap()
        .join()
        .unwrap();
}

/// #6500: macro calls that the text does not close: each level reports its
/// errors and the nesting ends.
#[test]
fn nesting_depth_unclosed_test() {
    const LEVELS: usize = 1000;
    let src = format!("#define F(a) a\n{}1", "F(".repeat(LEVELS));
    let mut lexers = Lexers::default();
    lexers.list.push(Lexer::new(b"t.c", src.as_bytes()));
    let mut pp = Preprocessor::new();
    assert!(pp.preprocess(&mut lexers, &mut Files));
    // The argument is dropped, so the parameter name of the outer call stays.
    assert_eq!(output(&lexers, &pp).0.trim(), "a");
    assert_eq!(pp.diagnostics.len(), 2 * LEVELS);
}

/// #6500: `#if` on a define that names itself has no value.
#[test]
fn if_define_cycle_test() {
    for src in [
        "#define A A\n#define B 1\n#if A\nx",
        "#define A B\n#define B A\n#if A\nx",
    ] {
        check_pp(
            src,
            "t.c",
            "\n\n\nx",
            4,
            2,
            0,
            1,
            Some("t.c (3, 5): Expected identifier or number\n"),
        );
    }
}

#[test]
fn other_directives_test() {
    check_pp(
        "#pragma once\nx",
        "t.c",
        " \nx",
        3,
        0,
        0,
        1,
        Some("t.c (1, 9): Unexpected token after preprocessor, expected newline\n"),
    );

    // A second #else is accepted; the #endif after it then has no block.
    check_pp(
        "#ifdef A\n#else\n#else\n#endif",
        "t.c",
        "\n\n",
        2,
        0,
        0,
        1,
        Some("t.c (4, 2): #endif outside of #if/#ifdef/#ifndef block\n"),
    );

    check_pp(
        "#define\nx",
        "t.c",
        "\nx",
        2,
        0,
        0,
        1,
        Some("t.c (1, 8): Expected identifier\n"),
    );
    check_pp(
        "#define 3 4\nx",
        "t.c",
        "\nx",
        2,
        0,
        0,
        1,
        Some("t.c (1, 9): Expected identifier\n"),
    );
}

#[test]
fn if_test() {
    check_pp("#if 1\nx\n#endif", "t.c", "\nx\n", 3, 0, 0, 0, None);
    check_pp(
        "#if 0\nx\n#else\ny\n#endif",
        "t.c",
        "\ny\n",
        3,
        0,
        0,
        0,
        None,
    );

    // A define with a number value, also through another define.
    check_pp(
        "#define V 3\n#if V\nx\n#endif",
        "t.c",
        "\n\nx\n",
        4,
        1,
        0,
        0,
        None,
    );
    check_pp(
        "#define A B\n#define B 5\n#if A == 5\nx\n#endif",
        "t.c",
        "\n\n\nx\n",
        5,
        2,
        0,
        0,
        None,
    );

    // The comparators, and a number as sscanf "%i" reads it.
    check_pp(
        "#define V 3\n#if V == 3\nx\n#else\ny\n#endif",
        "t.c",
        "\n\nx\n",
        4,
        1,
        0,
        0,
        None,
    );
    check_pp(
        "#define V 3\n#if V != 3\nx\n#else\ny\n#endif",
        "t.c",
        "\n\ny\n",
        4,
        1,
        0,
        0,
        None,
    );
    check_pp(
        "#if 2 >= 3\na\n#endif\n#if 2 <= 3\nb\n#endif",
        "t.c",
        "\n\nb\n",
        4,
        0,
        0,
        0,
        None,
    );
    check_pp(
        "#if 2 < 3\na\n#endif\n#if 2 > 3\nb\n#endif",
        "t.c",
        "\na\n\n",
        4,
        0,
        0,
        0,
        None,
    );
    check_pp(
        "#if 0x10 == 16\nx\n#endif",
        "t.c",
        "\nx\n",
        3,
        0,
        0,
        0,
        None,
    );

    // An #if in a skipped block is skipped with it.
    check_pp(
        "#ifdef X\n#if 1\na\n#endif\n#endif\nz",
        "t.c",
        "\nz",
        2,
        0,
        0,
        0,
        None,
    );
}

#[test]
#[allow(clippy::too_many_lines)] // one function in the C test it mirrors
fn if_errors_test() {
    // On an error the line is dropped and the block is kept, so the #endif
    // then has no block. A negative number, an undefined name, a define
    // with text and a macro with parameters are not values.
    check_pp(
        "#if NOPE\nx\n#endif",
        "t.c",
        "\nx\n",
        3,
        0,
        0,
        2,
        Some(
            "t.c (1, 5): Expected identifier or number\n\
             t.c (3, 2): #endif outside of #if/#ifdef/#ifndef block\n",
        ),
    );
    check_pp(
        "#if -1\nx\n#endif",
        "t.c",
        "\nx\n",
        3,
        0,
        0,
        2,
        Some(
            "t.c (1, 5): Expected identifier or number\n\
             t.c (3, 2): #endif outside of #if/#ifdef/#ifndef block\n",
        ),
    );
    check_pp(
        "#define V abc\n#if V\nx\n#endif",
        "t.c",
        "\n\nx\n",
        4,
        1,
        0,
        2,
        Some(
            "t.c (2, 5): Expected identifier or number\n\
             t.c (4, 2): #endif outside of #if/#ifdef/#ifndef block\n",
        ),
    );
    check_pp(
        "#define M(a) a\n#if M\nx\n#endif",
        "t.c",
        "\n\nx\n",
        4,
        1,
        0,
        2,
        Some(
            "t.c (2, 5): Expected identifier or number\n\
             t.c (4, 2): #endif outside of #if/#ifdef/#ifndef block\n",
        ),
    );
    check_pp(
        "#if 1 =! 2\nx\n#endif",
        "t.c",
        "\nx\n",
        3,
        0,
        0,
        2,
        Some(
            "t.c (1, 10): Expected comparator\n\
             t.c (3, 2): #endif outside of #if/#ifdef/#ifndef block\n",
        ),
    );
    check_pp(
        "#if 1 2\nx\n#endif",
        "t.c",
        "\nx\n",
        3,
        0,
        0,
        2,
        Some(
            "t.c (1, 7): Expected comparator\n\
             t.c (3, 2): #endif outside of #if/#ifdef/#ifndef block\n",
        ),
    );
    check_pp(
        "#if 1 ==\nx\n#endif",
        "t.c",
        "\nx\n",
        3,
        0,
        0,
        2,
        Some(
            "t.c (1, 9): Expected identifier or number\n\
             t.c (3, 2): #endif outside of #if/#ifdef/#ifndef block\n",
        ),
    );

    check_pp(
        "#if 1\nx",
        "t.c",
        "\nx",
        2,
        0,
        0,
        1,
        Some("t.c (2, 2): Unexpected end of file before #endif\n"),
    );
}

#[test]
fn elif_test() {
    check_pp(
        "#if 0\na\n#elif 1\nb\n#else\nc\n#endif",
        "t.c",
        "\nb\n",
        3,
        0,
        0,
        0,
        None,
    );
    check_pp(
        "#if 0\na\n#elif 0\nb\n#else\nc\n#endif",
        "t.c",
        "\nc\n",
        3,
        0,
        0,
        0,
        None,
    );
    check_pp(
        "#ifdef X\na\n#elif 1\nb\n#endif",
        "t.c",
        "\nb\n",
        3,
        0,
        0,
        0,
        None,
    );

    // After a true branch the #elif condition is read as text on a
    // directive line.
    check_pp(
        "#if 1\na\n#elif 1\nb\n#endif",
        "t.c",
        "\na\n",
        3,
        0,
        0,
        1,
        Some("t.c (3, 7): Unexpected token after preprocessor, expected newline\n"),
    );

    check_pp(
        "#elif 1\nx",
        "t.c",
        " \nx",
        3,
        0,
        0,
        2,
        Some(
            "t.c (1, 2): #elif outside of #if/#ifdef/#ifndef block\n\
             t.c (1, 7): Unexpected token after preprocessor, expected newline\n",
        ),
    );
    check_pp(
        "#else\nx",
        "t.c",
        "\nx",
        2,
        0,
        0,
        1,
        Some("t.c (1, 2): #else outside of #if/#ifdef/#ifndef block\n"),
    );
}

#[test]
fn preprocess_define_test() {
    // `test_cf_lexer.c`: the directive line is dropped, FOO is replaced by
    // " 3" (a filler space then the number). `count_tokens` there counts the
    // terminator, so its 11 is the 10 tokens before it.
    let mut lexers = Lexers {
        list: vec![Lexer::new(b"t.c", b"#define FOO 3\nint a = FOO;")],
    };
    let mut pp = Preprocessor::new();
    assert!(pp.preprocess(&mut lexers, &mut Files));
    assert_eq!(pp.diagnostics.len(), 0);
    assert_eq!(pp.defines.len(), 1);

    let (joined, count) = output(&lexers, &pp);
    assert_eq!(count + 1, 11);
    assert_eq!(joined, "\nint a =  3;");
    let token = pp.tokens[8];
    assert_eq!(token.ty, CfTokenType::Num);
    assert_eq!(lexers.text(token), b"3");
}

#[test]
fn preprocess_ifdef_test() {
    // FOO undefined: the #else branch is kept.
    let mut lexers = Lexers {
        list: vec![Lexer::new(
            b"t.c",
            b"#ifdef FOO\nyes\n#else\nno\n#endif\nend",
        )],
    };
    let mut pp = Preprocessor::new();
    assert!(pp.preprocess(&mut lexers, &mut Files));
    assert_eq!(pp.diagnostics.len(), 0);
    let (joined, count) = output(&lexers, &pp);
    // `count_tokens` in `test_cf_lexer.c` counts the terminator.
    assert_eq!(count + 1, 6);
    assert_eq!(joined, "\nno\n\nend");

    // FOO defined: the #ifdef branch is kept.
    let mut lexers = Lexers {
        list: vec![Lexer::new(
            b"t.c",
            b"#define FOO\n#ifdef FOO\nyes\n#else\nno\n#endif\nend",
        )],
    };
    let mut pp = Preprocessor::new();
    assert!(pp.preprocess(&mut lexers, &mut Files));
    assert_eq!(pp.diagnostics.len(), 0);
    let (joined, count) = output(&lexers, &pp);
    assert_eq!(count + 1, 7);
    assert_eq!(joined, "\n\nyes\n\nend");
}

#[test]
fn preprocess_errors_test() {
    // Unterminated #ifdef.
    check_pp(
        "#ifdef FOO\nx",
        "t.c",
        "",
        0,
        0,
        0,
        1,
        Some("t.c (2, 2): Unexpected end of file before #endif\n"),
    );

    // #endif with no opening block.
    check_pp(
        "#endif",
        "t.c",
        "",
        0,
        0,
        0,
        1,
        Some("t.c (1, 2): #endif outside of #if/#ifdef/#ifndef block\n"),
    );
}
