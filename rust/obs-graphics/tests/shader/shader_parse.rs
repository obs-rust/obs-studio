//! Tier 1: `shader_parse()`'s walk of the preprocessed tokens in
//! `obs_graphics::shader_parser` — parameters (with arrays and default
//! values), functions (with parameters, mappings and body bounds), structs
//! and sampler states. The tokens are obs-util's port of the C lexer
//! (`cf_lex`), and the errors obs-util's `cf_adderror` text at the token's
//! place, exactly as the blocks' Tier 1 tests use.
use obs_graphics::shader_parser::{SHADER_VAR_CONST, SHADER_VAR_NONE, SHADER_VAR_UNIFORM, parse};
use proptest::prelude::*;

use obs_util::cf_tokenizer::CfTokenType;

use super::shader_parser::LexTokens;
use super::shader_parser::{sampler_line, struct_line};

fn s(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// The value bytes as `shader_var.default_val` holds them.
fn bytes(b: &[u8]) -> String {
    b.iter()
        .map(|x| format!("{x:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The token at `mark`, or `EOF` at the terminator, as [`LexTokens::at`].
fn at_mark(t: &LexTokens, mark: usize) -> String {
    if t.lexed.tokens[mark].kind == CfTokenType::None {
        "EOF".into()
    } else {
        t.text_at(mark)
    }
}

/// The whole result, one line per item, with the body bounds as the token
/// texts the C's `start` and `end` point at.
fn dump(text: &str) -> String {
    let mut t = LexTokens::new(text);
    let parsed = parse(&mut t);
    let mut out = String::new();
    for var in &parsed.params {
        out += &format!(
            "param {} {} kind {} count {} gl {} default [{}]\n",
            s(&var.type_name),
            s(&var.name),
            var.var_type,
            var.array_count,
            var.gl_sampler_id,
            bytes(&var.default_val),
        );
    }
    for func in &parsed.funcs {
        out += &format!(
            "func {} -> {} : {} params {} body {}..{}\n",
            s(&func.name),
            s(&func.return_type),
            func.mapping.as_deref().map_or("(null)".into(), s),
            func.params.len(),
            t.text_at(func.start),
            at_mark(&t, func.end),
        );
        for var in &func.params {
            out += &format!(
                "  arg {} {} : {} kind {} gl {}\n",
                s(&var.type_name),
                s(&var.name),
                var.mapping.as_deref().map_or("(null)".into(), s),
                var.var_type,
                var.gl_sampler_id,
            );
        }
    }
    for st in &parsed.structs {
        out += &format!("{}\n", struct_line(st));
    }
    for ss in &parsed.samplers {
        out += &format!("{}\n", sampler_line(ss));
    }
    for error in &t.errors {
        out += error;
        out += "\n";
    }
    out + "at " + &t.at() + "\n"
}

#[test]
fn whole_shader() {
    assert_eq!(
        dump(
            "uniform float4x4 ViewProj;\nfloat4 main(float4 pos : POSITION) : COLOR { return pos; }"
        ),
        concat!(
            "param float4x4 ViewProj kind 3 count 0 gl 18446744073709551615 default []\n",
            "func main -> float4 : COLOR params 1 body {..EOF\n",
            "  arg float4 pos : POSITION kind 0 gl 0\n",
            "at EOF\n",
        )
    );
}

#[test]
fn kinds_and_blocks() {
    assert_eq!(
        dump(concat!(
            "const float k = 1.0;\n",
            "sampler_state s { Filter = Linear; };\n",
            "struct S { float4 pos : POSITION; };\n",
            "float4 f(out float2 uv) { return float4(uv, 0, 1); }\n",
        )),
        concat!(
            "param float k kind 4 count 0 gl 18446744073709551615 default [00 00 80 3f]\n",
            "func f -> float4 : (null) params 1 body {..EOF\n",
            "  arg float2 uv : (null) kind 2 gl 0\n",
            "struct S { float4 pos : POSITION; }\n",
            "sampler s { Filter = Linear; }\n",
            "at EOF\n",
        )
    );
}

#[test]
fn default_values() {
    assert_eq!(
        dump(
            "uniform float3 v = {-1.5, 0, 2.5}; uniform int i = -42; uniform float2x2 m = {1,2,3,4};"
        ),
        concat!(
            "param float3 v kind 3 count 0 gl 18446744073709551615 default [00 00 c0 bf 00 00 00 00 00 00 20 40]\n",
            "param int i kind 3 count 0 gl 18446744073709551615 default [d6 ff ff ff]\n",
            "param float2x2 m kind 3 count 0 gl 18446744073709551615 default [00 00 80 3f 00 00 00 40 00 00 40 40 00 00 80 40]\n",
            "at EOF\n",
        )
    );
}

#[test]
fn arrays() {
    assert_eq!(
        dump("uniform float a[4]; uniform int b[3];"),
        concat!(
            "param float a kind 3 count 4 gl 18446744073709551615 default []\n",
            "param int b kind 3 count 3 gl 18446744073709551615 default []\n",
            "at EOF\n",
        )
    );
}

#[test]
fn error_steps() {
    let out = dump("bool b = true; float5 v = {1,2,3,4,5};");
    assert!(
        out.contains("Invalid type 'bool' used for assignment"),
        "{out}"
    );
    assert!(out.contains("Invalid row count"), "{out}");
    // The bad assignment drops `b`; the float5 row still pushes five values.
    assert!(out.contains("param float5 v"), "{out}");
    assert!(!out.contains("param bool"), "{out}");
    // `float1x`: the column digit is the terminator, -48, so no value is
    // read and the count is not 208; the dropped parameter leaves the `1`
    // to start a declaration that fails as "Expected 'type'".
    let out = dump("uniform float1x r = {1}; uniform float s = 2;");
    assert!(out.contains("Invalid column count"), "{out}");
    assert!(out.contains("Expected 'type'"), "{out}");
    assert!(!out.contains("Expected ','"), "{out}");
    assert!(!out.contains("param float1x"), "{out}");
    assert!(out.contains("param float s"), "{out}");

    let out = dump("const uniform float f(float a) { return a; }");
    assert!(
        out.contains("'const' keyword cannot be used with a function"),
        "{out}"
    );
    assert!(
        out.contains("'uniform' keyword cannot be used with a function"),
        "{out}"
    );

    let out = dump("const const float f = 1;");
    assert!(out.contains("'const' keyword already specified"), "{out}");
    assert_eq!(
        dump("const const float f = 1;").matches("param ").count(),
        1
    );

    let out = dump("{ unexpected; }");
    assert!(out.contains("Unexpected code segment"), "{out}");
    assert!(!out.contains("param"), "{out}");
}

#[test]
fn keyword_values() {
    assert_eq!(SHADER_VAR_NONE, 0);
    assert_eq!(SHADER_VAR_UNIFORM, 3);
    assert_eq!(SHADER_VAR_CONST, 4);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(256)))]

    /// The walk stays on the terminated token stream for any token soup.
    #[test]
    fn never_past_the_end(body in prop::collection::vec(
        prop::sample::select(vec![
            "float", "int", "float4", "uniform", "const", "in", "out", "inout",
            "a", "b", "s", "1", "-2", "0.5", "struct", "sampler_state",
            "(", ")", "{", "}", "[", "]", ";", ":", ",", "=", " ", "\n",
        ]),
        0..32,
    )) {
        let mut t = LexTokens::new(&body.concat());
        let _ = parse(&mut t);
    }
}
