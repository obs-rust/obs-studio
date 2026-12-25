//! Tier 1 and Tier 3 for the translation of shaders to GLSL
//! (`libobs-opengl/gl-shaderparser.c.h`).
//!
//! The parity tests give the same text to the original C, with the C shader
//! parser under it, and to the port, with the Rust one. The GLSL, the
//! attributes (name, semantic, direction) and the sampler of each texture must
//! be the same, or both sides must refuse the shader. The texts are:
//!
//! - every shader of every pass in every `.effect` file in the repository;
//! - the same shaders with a few words removed, repeated, moved or replaced;
//! - generated shaders, with calls cut short and semantics left out.
//!
//! The intentional differences are the shaders the C crashes on, which are
//! not given to it, and the port's limits. `src/shader_parser.rs` lists both.
//! `glsl::c_crashes()` finds the first kind without the port's help, so a port
//! that refuses more than those fails here.

use core::fmt::Write as _;
use std::ffi::{CStr, CString};

use obs_c_oracle::parity;
use proptest::prelude::*;
use proptest::sample::{Index, select};

use super::effects;
use super::glsl::port::{Error, MAX_GLSL, MAX_MEMBERS, MAX_NESTING, Stage};
use super::glsl::{Case, Crash, Failure, Fixes, Output, STAGES, check, rust_translate};

fn c_string(text: &str) -> CString {
    CString::new(text).unwrap()
}

fn translate(text: &str, stage: Stage) -> Result<Output, Failure> {
    rust_translate(&c_string(text), stage)
}

/// The GLSL after the functions that every shader starts with.
fn glsl(text: &str, stage: Stage) -> String {
    let glsl = translate(text, stage).unwrap().glsl;
    let start = glsl.rfind("return color;\n}\n\n").unwrap();
    glsl[start + "return color;\n}\n\n".len()..].to_owned()
}

/// The body that a pixel shader's `main` gets.
fn body(statements: &str) -> String {
    let text = format!(
        "uniform texture2d image;\nuniform texture3d lut;\nuniform float number;\n\
         sampler_state linear_clamp {{ Filter = Linear; }};\n\
         sampler_state point_clamp {{ Filter = Point; }};\n\
         float4 main(float4 pos : POSITION) : TARGET {{{statements}}}"
    );
    let glsl = glsl(&text, Stage::Pixel);
    let start = glsl.find(")\n{").unwrap() + ")\n{".len();
    let end = glsl.find("}\n\nvoid main(void)").unwrap();
    glsl[start..end].to_owned()
}

const VERTEX: &str = "uniform float4x4 ViewProj;
struct VertInOut {
	float4 pos : POSITION;
	float2 uv : TEXCOORD0;
};
VertInOut main(VertInOut vert_in)
{
	VertInOut vert_out;
	vert_out.pos = mul(float4(vert_in.pos.xyz, 1.0), ViewProj);
	vert_out.uv = vert_in.uv;
	return vert_out;
}
";

const PIXEL: &str = "uniform texture2d image;
sampler_state def_sampler {
	Filter = Linear;
};
struct VertInOut {
	float4 pos : POSITION;
	float2 uv : TEXCOORD0;
};
float4 main(VertInOut vert_in) : TARGET
{
	return image.Sample(def_sampler, vert_in.uv);
}
";

#[test]
fn a_vertex_shader() {
    assert_eq!(
        glsl(VERTEX, Stage::Vertex),
        "uniform mat4x4 ViewProj;

in vec4 _input_attrib0;
in vec2 _input_attrib1;

out vec2 _vertex_shader_attrib0;

out gl_PerVertex {
	vec4 gl_Position;
};

struct VertInOut {
	vec4 pos;
	vec2 uv;
};

VertInOut _main_wrap(VertInOut vert_in)
{
	VertInOut vert_out;
	vert_out.pos = ((vec4(vert_in.pos.xyz, 1.0)) * (ViewProj));
	vert_out.uv = vert_in.uv;
	return vert_out;
}

void main(void)
{
	VertInOut vert_in;
	VertInOut outputval;

	vert_in.pos = _input_attrib0;
	vert_in.uv = _input_attrib1;

	outputval = _main_wrap(vert_in);

	gl_Position = outputval.pos;
	_vertex_shader_attrib0 = outputval.uv;
}
"
    );
}

#[test]
fn a_pixel_shader() {
    let output = translate(PIXEL, Stage::Pixel).unwrap();
    assert_eq!(output.sampler_ids, [Some(0)]);
    assert_eq!(
        output.attributes,
        [
            ("_vertex_shader_attrib0".into(), "TEXCOORD0".into(), true),
            ("_pixel_shader_attrib0".into(), "TARGET".into(), false),
        ]
    );
    assert_eq!(
        glsl(PIXEL, Stage::Pixel),
        "uniform sampler2D image;

in vec2 _vertex_shader_attrib0;

out vec4 _pixel_shader_attrib0;

struct VertInOut {
	vec4 pos;
	vec2 uv;
};

vec4 _main_wrap(VertInOut vert_in)
{
	return texture(image, vert_in.uv);
}

void main(void)
{
	VertInOut vert_in;
	vert_in.pos = gl_FragCoord;
	vert_in.uv = _vertex_shader_attrib0;

	_pixel_shader_attrib0 = _main_wrap(vert_in);
}
"
    );
}

#[test]
fn the_vertex_number_is_a_built_in() {
    let text = "struct Out { float4 pos : POSITION; };\n\
                Out main(uint id : VERTEXID) { Out o; return o; }";
    let output = translate(text, Stage::Vertex).unwrap();
    assert_eq!(output.attributes, []);
    assert!(output.glsl.contains("\tid = uint(gl_VertexID);\n"));
}

#[test]
fn types_and_functions_with_another_name() {
    for (hlsl, glsl) in [
        ("float2(1, 2)", "vec2(1, 2)"),
        ("int3 a; uint4 b;", "ivec3 a; uvec4 b;"),
        ("float3x4 m;", "mat3x4 m;"),
        ("FLOAT4 float5 float", "FLOAT4 float5 float"),
        ("atan2(a, b)", "atan(a, b)"),
        ("ddx(a) + ddy(b)", "dFdx(a) + dFdy(b)"),
        ("fmod(frac(a), b)", "mod(fract(a), b)"),
        ("lerp(a, b, rsqrt(c))", "mix(a, b, inversesqrt(c))"),
        ("saturate(a + (b))", "clamp(a + (b), 0.0, 1.0)"),
        ("mul(a, mul(b, c))", "((a) * (((b) * (c))))"),
        ("mad(a, b, f(c, d))", "((a) * (b) + (f(c, d)))"),
        (
            "sincos(a, s, c); sincos(b, s, c);",
            "float sincos_var_internal_1 = (a); s = sin(sincos_var_internal_1); \
             c = cos(sincos_var_internal_1); \
             float sincos_var_internal_2 = (b); s = sin(sincos_var_internal_2); \
             c = cos(sincos_var_internal_2);",
        ),
        // Not calls.
        ("mul mad; saturate + sincos", "mul mad; saturate + sincos"),
    ] {
        assert_eq!(body(hlsl), glsl, "{hlsl}");
    }
}

#[test]
fn texture_calls() {
    for (hlsl, glsl) in [
        ("image.Sample(linear_clamp, uv)", "texture(image, uv)"),
        (
            "image.SampleBias(point_clamp, uv, 1)",
            "texture(image, uv, 1)",
        ),
        (
            "image.SampleGrad(point_clamp, uv, x, y)",
            "textureGrad(image, uv, x, y)",
        ),
        (
            "image.SampleLevel(point_clamp, uv, 0)",
            "textureLod(image, uv, 0)",
        ),
        (
            "image.Load(int3(1, 2, 0))",
            "obs_load_2d(image, ivec3(1, 2, 0))",
        ),
        (
            "lut.Load(int4(1, 2, 3, 0))",
            "obs_load_3d(lut, ivec4(1, 2, 3, 0))",
        ),
        // Copied as they are.
        ("image.Sample(unknown, uv)", "image.Sample(unknown, uv)"),
        (
            "image.Gather(linear_clamp, uv)",
            "image.Gather(linear_clamp, uv)",
        ),
        (
            "number.Sample(linear_clamp, uv)",
            "number.Sample(linear_clamp, uv)",
        ),
        ("image", "image"),
    ] {
        assert_eq!(body(hlsl), glsl, "{hlsl}");
    }
}

#[test]
fn a_texture_keeps_its_last_sampler() {
    let text = "uniform texture2d a; uniform float n; uniform texture2d b;\n\
                sampler_state s0 { Filter = Linear; }; sampler_state s1 { Filter = Point; };\n\
                float4 main(float2 uv : TEXCOORD0) : TARGET\n\
                { a.Sample(s0, uv); a.Sample(s1, uv); a.Load(int3(0, 0, 0)); }";
    let output = translate(text, Stage::Pixel).unwrap();
    assert_eq!(output.sampler_ids, [Some(1), None, None]);
}

/// `uv` is the start of `uv2`. Only whole names are renamed, so the GLSL
/// has the attributes' names whatever their order. The C's rename of `uv`
/// changes `uv2` too, when `uv` comes first (#7835).
#[test]
fn a_name_that_starts_with_another_name() {
    for (members, uv, uv2, case) in [
        (
            "float2 uv : TEXCOORD0; float2 uv2 : TEXCOORD1;",
            0,
            1,
            Case::Fixed(Fixes {
                names: true,
                ..Fixes::default()
            }),
        ),
        (
            "float2 uv2 : TEXCOORD1; float2 uv : TEXCOORD0;",
            1,
            0,
            Case::Translated,
        ),
    ] {
        let text = format!(
            "struct V {{ {members} }};\n\
             float4 main(V v) : TARGET {{ return float4(v.uv, v.uv2); }}"
        );
        let output = translate(&text, Stage::Pixel).unwrap();
        let names = ["_vertex_shader_attrib0", "_vertex_shader_attrib1"];
        assert_eq!(
            output
                .attributes
                .iter()
                .filter(|a| a.2)
                .map(|a| a.0.as_str())
                .collect::<Vec<_>>(),
            names
        );
        assert!(
            output
                .glsl
                .contains(&format!("in vec2 {};\nin vec2 {};\n", names[0], names[1])),
            "{}",
            output.glsl
        );
        let assign_uv = format!("\tv.uv = {};\n", names[uv]);
        let assign_uv2 = format!("\tv.uv2 = {};\n", names[uv2]);
        assert!(output.glsl.contains(&assign_uv), "{}", output.glsl);
        assert!(output.glsl.contains(&assign_uv2), "{}", output.glsl);
        assert_eq!(check(&c_string(&text), Stage::Pixel), Ok(case));
    }
}

/// An array keeps its count, which the C leaves out (#7835).
#[test]
fn an_array_keeps_its_count() {
    let text = "uniform float weights[4]; uniform float4 colors[2]; uniform float one;\n\
                float4 main(float2 uv : TEXCOORD0) : TARGET { return colors[1] * weights[3]; }";
    for stage in STAGES {
        let output = translate(text, stage).unwrap();
        assert!(
            output.glsl.contains(
                "uniform float weights[4];\nuniform vec4 colors[2];\nuniform float one;\n"
            ),
            "{}",
            output.glsl
        );
        assert_eq!(
            check(&c_string(text), stage),
            Ok(Case::Fixed(Fixes {
                arrays: true,
                ..Fixes::default()
            }))
        );
    }
}

/// Every parameter of `main` has its GLSL type and is filled from the inputs.
/// The C fills only the first one, and keeps the HLSL types (#7835).
#[test]
fn main_fills_every_parameter() {
    let text = "float4 main(float4 pos : POSITION, float2 uv : TEXCOORD0) : TARGET\n\
                { return float4(uv, pos.xy); }";
    let output = translate(text, Stage::Pixel).unwrap();
    assert!(
        output.glsl.ends_with(
            "void main(void)
{
\tvec4 pos;
\tvec2 uv;
\tpos = gl_FragCoord;
\tuv = _vertex_shader_attrib0;

\t_pixel_shader_attrib0 = _main_wrap(pos, uv);
}
"
        ),
        "{}",
        output.glsl
    );
    let main_params = Case::Fixed(Fixes {
        main_params: true,
        ..Fixes::default()
    });
    for stage in STAGES {
        assert_eq!(check(&c_string(text), stage), Ok(main_params));
    }
    // A struct and then another parameter.
    let text = "struct V { float4 pos : POSITION; float2 uv : TEXCOORD0; };\n\
                float4 main(V v, float2 more : TEXCOORD1) : TARGET { return v.pos; }";
    let output = translate(text, Stage::Pixel).unwrap();
    assert!(
        output.glsl.contains(
            "\tv.pos = gl_FragCoord;\n\tv.uv = _vertex_shader_attrib0;\n\
             \tmore = _vertex_shader_attrib1;\n"
        ),
        "{}",
        output.glsl
    );
    assert_eq!(check(&c_string(text), Stage::Pixel), Ok(main_params));
}

#[test]
fn a_shader_needs_a_main() {
    let translated = translate("float4 f(float2 uv : TEXCOORD0) : TARGET { }", Stage::Pixel);
    assert_eq!(translated, Err(Failure::Translate(Error::NoMain)));
    assert_eq!(Error::NoMain.to_string(), "function 'main' not found");
}

// The shaders the C crashes on.

#[test]
fn an_input_or_output_needs_a_semantic() {
    for (text, name) in [
        ("float4 main(float2 uv) : TARGET { }", "uv"),
        ("float4 main(float2 uv : TEXCOORD0) { }", "outputval"),
        ("void main(float2 uv : TEXCOORD0) { }", "outputval"),
        (
            "struct In { float2 uv : TEXCOORD0; float2 more; };\n\
             float4 main(In v) : TARGET { }",
            "more",
        ),
    ] {
        for stage in STAGES {
            assert_eq!(
                translate(text, stage),
                Err(Failure::Translate(Error::MissingSemantic(name.into()))),
                "{text}"
            );
            assert_eq!(
                check(&c_string(text), stage),
                Ok(Case::Crash(Crash::NullSemantic))
            );
        }
    }
}

#[test]
fn a_struct_cannot_contain_itself() {
    for structs in [
        "struct A { A a : TEXCOORD0; };",
        "struct A { float2 uv : TEXCOORD0; B b; }; struct B { A a; A b; };",
    ] {
        let text = format!("{structs}\nfloat4 main(A v) : TARGET {{ }}");
        for stage in STAGES {
            assert_eq!(
                translate(&text, stage),
                Err(Failure::Translate(Error::RecursiveStruct("A".into())))
            );
            assert_eq!(
                check(&c_string(&text), stage),
                Ok(Case::Crash(Crash::EndlessStruct))
            );
        }
        // It may be there when no input or output uses it.
        let text = format!("{structs}\nfloat4 main(float2 uv : TEXCOORD0) : TARGET {{ }}");
        assert_eq!(check(&c_string(&text), Stage::Pixel), Ok(Case::Translated));
    }
}

#[test]
fn main_without_parameters_has_no_inputs() {
    let text = "float4 main() : TARGET\n{\n\treturn float4(1, 0, 0, 1);\n}";
    assert_eq!(
        glsl(text, Stage::Pixel),
        "

out vec4 _pixel_shader_attrib0;

vec4 _main_wrap()
{
	return vec4(1, 0, 0, 1);
}

void main(void)
{

	_pixel_shader_attrib0 = _main_wrap();
}
"
    );
    assert_eq!(
        check(&c_string(text), Stage::Pixel),
        Ok(Case::Crash(Crash::NoParameter))
    );
}

// The port's limits. At the limit both sides still agree.

#[test]
fn nesting_has_a_limit() {
    let nested = |depth: usize| {
        c_string(&format!(
            "float4 main(float2 uv : TEXCOORD0) : TARGET {{ {}1{}; }}",
            "(".repeat(depth),
            ")".repeat(depth)
        ))
    };
    // The function's body is a level.
    let deepest = nested(MAX_NESTING - 1);
    assert_eq!(check(&deepest, Stage::Pixel), Ok(Case::Translated));
    assert_eq!(
        rust_translate(&nested(MAX_NESTING), Stage::Pixel),
        Err(Failure::Translate(Error::NestedTooDeep))
    );
    assert_eq!(
        rust_translate(&nested(20_000), Stage::Pixel),
        Err(Failure::Translate(Error::NestedTooDeep))
    );
}

#[test]
fn the_number_of_inputs_and_outputs_has_a_limit() {
    let members = |count: usize| {
        let mut text = "struct In {".to_owned();
        for i in 0..count {
            write!(text, " float v{i:04} : TEXCOORD{i};").unwrap();
        }
        c_string(&(text + " };\nfloat4 main(In v) : TARGET { }"))
    };
    // The struct and the output count too.
    let most = members(MAX_MEMBERS - 2);
    assert_eq!(check(&most, Stage::Pixel), Ok(Case::Translated));
    assert_eq!(
        rust_translate(&members(MAX_MEMBERS - 1), Stage::Pixel),
        Err(Failure::Translate(Error::TooLarge))
    );
}

/// Each struct has the one before it twice, so 40 of them have 2^40 members,
/// and none of them writes a byte.
#[test]
fn structs_that_double_reach_the_limit() {
    let mut text = "struct S0 { float4 pos : POSITION; };\n".to_owned();
    for i in 1..=40 {
        writeln!(text, "struct S{i} {{ S{0} a; S{0} b; }};", i - 1).unwrap();
    }
    text += "float4 main(S40 v) : TARGET { }";
    assert_eq!(
        translate(&text, Stage::Pixel),
        Err(Failure::Translate(Error::TooLarge))
    );
}

/// A `sincos` that never finds its second argument is translated, given up,
/// and its text then translated again. 200 of them inside each other would
/// take 2^200 steps.
#[test]
fn nested_sincos_reaches_the_limit() {
    let nested = |depth: usize| {
        c_string(&format!(
            "float4 main(float2 uv : TEXCOORD0) : TARGET {{ {} }}",
            "sincos(".repeat(depth)
        ))
    };
    assert_eq!(check(&nested(8), Stage::Pixel), Ok(Case::Translated));
    assert_eq!(
        rust_translate(&nested(200), Stage::Pixel),
        Err(Failure::Translate(Error::TooLarge))
    );
}

#[test]
fn the_glsl_has_a_limit() {
    let text = format!(
        "float4 main(float2 uv : TEXCOORD0) : TARGET {{ {} }}",
        "x".repeat(MAX_GLSL)
    );
    assert_eq!(
        translate(&text, Stage::Pixel),
        Err(Failure::Translate(Error::TooLarge))
    );
}

// Tier 3.

/// The shipped effects whose attribute names start with an earlier one's
/// (`uv` and `uv2`), in both shaders of their pass. The C's rename changes
/// both shaders the same way, so they still link; the port gives them the
/// names of the attribute list (#7835).
const RENAMED_BY_THE_C: &[&str] = &[
    "plugins/obs-filters/data/blend_add_filter.effect",
    "plugins/obs-filters/data/blend_mul_filter.effect",
    "plugins/obs-filters/data/blend_sub_filter.effect",
    "plugins/obs-filters/data/mask_alpha_filter.effect",
    "plugins/obs-filters/data/mask_color_filter.effect",
];

#[test]
fn every_effect_shader_matches_c() {
    let shaders = effects::shaders();
    let mut renamed = Vec::new();
    for shader in shaders {
        let case = check(&shader.text, shader.stage);
        let names = Fixes {
            names: true,
            ..Fixes::default()
        };
        if case == Ok(Case::Fixed(names)) {
            renamed.push(shader.name.as_str());
            continue;
        }
        assert_eq!(case, Ok(Case::Translated), "{}", shader.name);
    }
    let expected = RENAMED_BY_THE_C
        .iter()
        .flat_map(|file| [format!("{file}#0"), format!("{file}#1")])
        .collect::<Vec<_>>();
    assert_eq!(renamed, expected);
    let count = |stage| shaders.iter().filter(|s| s.stage == stage).count();
    // Each pass has both. Fewer than this means that files were not found.
    assert_eq!(count(Stage::Vertex), count(Stage::Pixel));
    assert!(shaders.len() > 400, "{} shaders", shaders.len());
}

/// Cases with a result to compare in every branch of the C that the shipped
/// shaders do not reach.
const FIXED: &[&str] = &[
    "",
    "not a shader",
    "float4 main(float2 uv : TEXCOORD0) : TARGET { return 1; ",
    "uniform float a[4]; const float b = 1.5; float c;\n\
     float4 main(float2 uv : TEXCOORD0) : TARGET { }",
    "float4 f(in float a, inout float2 b, out float3 c, uniform int d) { }\n\
     float4 main(float2 uv : TEXCOORD0) : TARGET { }",
    // `main` twice, and a struct twice: the first counts.
    "float4 main(float2 uv : TEXCOORD0) : TARGET { a; }\n\
     float4 main(float3 xyz : COLOR) : TARGET { b; }",
    "struct S { float2 a : TEXCOORD0; }; struct S { float3 b : COLOR; };\n\
     float4 main(S s) : TARGET { }",
    // Structs in structs, as input and output.
    "struct A { float4 pos : POSITION; float2 uv : TEXCOORD0; uint id : VERTEXID; };\n\
     struct B { A a; float3 n : NORMAL; A b; };\n\
     B main(B b, A a) { return b; }",
    "struct A { }; A main(A a) { return a; }",
    // A struct with a semantic: the call assigns the output.
    "struct A { float4 pos : POSITION; }; A main(A a) : TARGET { return a; }",
    "float4 main(float4 pos : POSITION) : POSITION { return pos; }",
    // Names that contain what the attributes are called.
    "float4 main(float2 uv : TEXCOORD0, float2 uv2 : TEXCOORD1, float2 u : COLOR) : TARGET\n\
     { inputval_uv2; outputval; outputval_x; inputval_; xinputval_uv; }",
    // Calls cut short, which take the text after their function.
    "float4 g(float a : A) : B { mul(a } float4 main(float2 uv : TEXCOORD0) : TARGET { b }",
    "float4 g(float a : A) : B { mad(a, } float4 main(float2 uv : TEXCOORD0) : TARGET { b, c }",
    "float4 g(float a : A) : B { saturate(a } float4 main(float2 uv : TEXCOORD0) : TARGET { ) }",
    "float4 g(float a : A) : B { sincos(a, } float4 main(float2 uv : TEXCOORD0) : TARGET { b }",
    "float4 g(float a : A) : B { sincos( } float4 main(float2 uv : TEXCOORD0) : TARGET { , c, }",
    "uniform texture2d t; sampler_state s { Filter = Linear; };\n\
     float4 main(float2 uv : TEXCOORD0) : TARGET { t.Sample(s, }",
    "uniform texture2d t; sampler_state s { Filter = Linear; };\n\
     float4 main(float2 uv : TEXCOORD0) : TARGET { t.Sample(s) t.Sample(s uv) t.Load() t.Load }",
    "uniform texture2d t; float4 main(float2 uv : TEXCOORD0) : TARGET { t.Load( }",
    "uniform texture3d v; uniform texture3 w; float4 main(float3 uv : TEXCOORD0) : TARGET\n\
     { v.Load(int4(uv, 0)) w.Load(int4(uv, 0)) v.SampleGrad(s, uv, uv, uv) }",
    "uniform texture2d t; float4 main(float2 uv : TEXCOORD0) : TARGET { t. }",
    // The first parameter with a name counts, whatever its type is.
    "uniform float t; uniform texture2d t; sampler_state s { Filter = Linear; };\n\
     float4 main(float2 uv : TEXCOORD0) : TARGET { t.Sample(s, uv) }",
    "uniform texture t; uniform texture_rect r; uniform texture_cube c; uniform Texture2D u;\n\
     sampler_state s { Filter = Linear; };\n\
     float4 main(float2 uv : TEXCOORD0) : TARGET\n\
     { t.Sample(s, uv) r.Sample(s, uv) c.Sample(s, uv) u.Sample(s, uv) t.Load(uv) }",
    // Arguments with brackets, spaces, comments and strings.
    "float4 main(float2 uv : TEXCOORD0) : TARGET\n\
     { mul ( a[1, 2] /* , */ , \"b)\" // )\n , c ) mul({a, b}, c) mul() mul(,) mad(,,) }",
    "float4 main(float2 uv : TEXCOORD0) : TARGET { sat\\\nurate(flo\\\nat2(1, 2)) }",
    // The preprocessor.
    "#define TWICE(x) x x\n#define EMPTY\n#ifdef EMPTY\n\
     float4 main(float2 uv : TEXCOORD0) : TARGET { TWICE(mul(a, b)) EMPTY float3 }\n#endif\n",
    "#define SHORT mul(a\nfloat4 main(float2 uv : TEXCOORD0) : TARGET { SHORT, b) }",
];

#[test]
fn fixed_shaders_match_c() {
    for text in FIXED {
        for stage in STAGES {
            let case = check(&c_string(text), stage).unwrap_or_else(|error| panic!("{error}"));
            assert!(
                matches!(case, Case::Translated | Case::Refused | Case::Fixed(_)),
                "{case:?}: {text}"
            );
        }
    }
}

/// The end of the text at every place in a shader.
#[test]
fn shaders_cut_short_match_c() {
    for text in [VERTEX, PIXEL].iter().chain(FIXED) {
        for end in 0..text.len() {
            // A brace so that the function still ends.
            for tail in ["", "}"] {
                let text = c_string(&format!("{}{tail}", &text[..end]));
                check(&text, Stage::Pixel).unwrap_or_else(|error| panic!("{error}"));
            }
        }
    }
}

const TYPES: &[&str] = &[
    "float",
    "float2",
    "float3",
    "float4",
    "int",
    "int2",
    "uint",
    "uint3",
    "float3x3",
    "float3x4",
    "float4x4",
    "bool",
    "texture2d",
    "texture3d",
    "texture_cube",
    "texture_rect",
    "S0",
    "S1",
    "S2",
    "void",
];
const SEMANTICS: &[&str] = &[
    "POSITION",
    "TEXCOORD0",
    "TEXCOORD1",
    "COLOR",
    "TARGET",
    "VERTEXID",
    "NORMAL",
];
/// Some start with another one of them.
const NAMES: &[&str] = &["a", "ab", "uv", "uv2", "pos", "t0", "t1", "outputval", "s0"];
const WORDS: &[&str] = &[
    "a",
    "uv",
    "f",
    "1",
    "0.5",
    "\"s\"",
    "float2",
    "int3",
    "uint4",
    "float4x4",
    "texture2d",
    "atan2",
    "ddx",
    "ddy",
    "fmod",
    "frac",
    "lerp",
    "rsqrt",
    "mad",
    "mul",
    "saturate",
    "sincos",
    "t0",
    "t1",
    "s0",
    "s1",
    "Sample",
    "SampleBias",
    "SampleGrad",
    "SampleLevel",
    "Load",
    "t0.Sample(s0, uv)",
    "t1.Load(int3(uv, 0))",
    "t0.SampleLevel(s1,",
    "mul(a, b)",
    "sincos(a, s, c)",
    "mad(a, b, c)",
    "saturate(",
    "mul(",
    "sincos(",
    "mad(",
    "inputval_uv",
    "outputval",
    "return",
    ".",
    ",",
    ";",
    "(",
    ")",
    "[",
    "]",
    "=",
    "+",
    "\n",
    " ",
    "/* , */",
    "\\\n",
];

/// Text for a function's body: its braces match, its parentheses may not.
fn statements() -> impl Strategy<Value = String> {
    let separator = select(&["", " "][..]);
    let word = (select(WORDS), separator).prop_map(|(word, space)| format!("{word}{space}"));
    let words = prop::collection::vec(word, 0..12).prop_map(|words| words.concat());
    words.prop_recursive(3, 48, 4, |inner| {
        let group = (
            prop::collection::vec(inner, 1..4),
            select(&["()", "{}", "(}"][..]),
        )
            .prop_map(|(parts, pair)| {
                let text = parts.concat();
                match pair {
                    "()" => format!("({text})"),
                    "{}" => format!("{{{text}}}"),
                    _ => format!("({text}"),
                }
            });
        group.boxed()
    })
}

fn variable(semantic: f64) -> impl Strategy<Value = String> {
    (
        select(&["", "", "", "in ", "out ", "inout "][..]),
        select(TYPES),
        select(NAMES),
        prop::option::weighted(semantic, select(SEMANTICS)),
    )
        .prop_map(|(qualifier, ty, name, semantic)| match semantic {
            Some(semantic) => format!("{qualifier}{ty} {name} : {semantic}"),
            None => format!("{qualifier}{ty} {name}"),
        })
}

/// A shader with up to three structs, which can contain each other.
fn shader() -> impl Strategy<Value = String> {
    let member = (
        select(TYPES),
        select(NAMES),
        prop::option::weighted(0.95, select(SEMANTICS)),
    )
        .prop_map(|(ty, name, semantic)| match semantic {
            Some(semantic) => format!("{ty} {name} : {semantic};"),
            None => format!("{ty} {name};"),
        });
    let structs = prop::collection::vec(prop::collection::vec(member, 0..4), 0..4);
    let uniform = (
        select(&["uniform ", "const ", ""][..]),
        select(TYPES),
        select(NAMES),
    );
    let function = |name| {
        (
            select(TYPES),
            prop::collection::vec(variable(0.95), 0..4),
            prop::option::weighted(0.8, select(SEMANTICS)),
            statements(),
        )
            .prop_map(move |(ty, params, semantic, body)| {
                let semantic = semantic.map_or(String::new(), |s| format!(" : {s}"));
                format!("{ty} {name}({}){semantic}\n{{{body}}}\n", params.join(", "))
            })
    };
    (
        structs,
        prop::collection::vec(uniform, 0..4),
        0..3_usize,
        function("f"),
        function("main"),
        any::<bool>(),
    )
        .prop_map(|(structs, uniforms, samplers, f, main, main_first)| {
            let mut text = String::new();
            for (i, members) in structs.iter().enumerate() {
                writeln!(text, "struct S{i} {{ {} }};", members.join(" ")).unwrap();
            }
            for (qualifier, ty, name) in uniforms {
                writeln!(text, "{qualifier}{ty} {name};").unwrap();
            }
            text += "uniform texture2d t0; uniform texture3d t1;\n";
            for i in 0..samplers {
                writeln!(text, "sampler_state s{i} {{ Filter = Linear; }};").unwrap();
            }
            text + &if main_first { main + &f } else { f + &main }
        })
}

/// A change to one word of a shader.
#[derive(Clone, Debug)]
enum Edit {
    Remove(Index),
    Repeat(Index),
    Swap(Index, Index),
    Replace(Index, &'static str),
    Insert(Index, &'static str),
}

fn edit() -> impl Strategy<Value = Edit> {
    prop_oneof![
        any::<Index>().prop_map(Edit::Remove),
        any::<Index>().prop_map(Edit::Repeat),
        any::<(Index, Index)>().prop_map(|(a, b)| Edit::Swap(a, b)),
        (any::<Index>(), select(WORDS)).prop_map(|(at, word)| Edit::Replace(at, word)),
        (any::<Index>(), select(WORDS)).prop_map(|(at, word)| Edit::Insert(at, word)),
    ]
}

/// The words, spaces and signs of a shader. Together they are its text.
fn split(text: &str) -> Vec<&str> {
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut parts = Vec::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let len = if is_word(first) {
            rest.find(|c| !is_word(c)).unwrap_or(rest.len())
        } else {
            first.len_utf8()
        };
        let (part, tail) = rest.split_at(len);
        parts.push(part);
        rest = tail;
    }
    parts
}

fn apply(text: &CStr, edits: &[Edit]) -> CString {
    let mut parts = split(text.to_str().unwrap());
    for edit in edits {
        let len = parts.len();
        match edit {
            Edit::Remove(at) => _ = parts.remove(at.index(len)),
            Edit::Repeat(at) => parts.insert(at.index(len), parts[at.index(len)]),
            Edit::Swap(a, b) => parts.swap(a.index(len), b.index(len)),
            Edit::Replace(at, word) => parts[at.index(len)] = word,
            Edit::Insert(at, word) => parts.insert(at.index(len), word),
        }
    }
    c_string(&parts.concat())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(parity::cases(4000)))]

    #[test]
    fn generated_shaders_match_c(text in shader(), stage in select(&STAGES[..])) {
        check(&c_string(&text), stage).map_err(TestCaseError::fail)?;
    }

    #[test]
    fn edited_effect_shaders_match_c(
        shader in any::<Index>(),
        edits in prop::collection::vec(edit(), 1..5),
    ) {
        let shader = shader.get(effects::shaders());
        check(&apply(&shader.text, &edits), shader.stage).map_err(TestCaseError::fail)?;
    }
}
