//! Differential translation of libobs shaders to GLSL
//! (`libobs-opengl/gl-shaderparser.c.h`, obs-rust/obs-studio#7710): the
//! original C on the C shader parser, against the port in
//! `obs-graphics-opengl` on the Rust one.
//!
//! The first byte picks a vertex or a pixel shader. The rest, up to a NUL, is
//! the shader. An odd first byte puts it in the body of a `main` function, as
//! few random texts have one.
//!
//! Exclusions:
//! - Text with `include`: the preprocessor would read files.
//! - The shaders the C crashes on, and the port's limits. For those the port
//!   must give the result that `obs-graphics-opengl/src/shader_parser.rs`
//!   documents. `glsl.rs` finds the crashing ones without the port's help.

#![no_main]

use std::ffi::CString;

use libfuzzer_sys::fuzz_target;

#[path = "../../../obs-graphics-opengl/tests/opengl/glsl.rs"]
mod glsl;

use glsl::{STAGES, check};

const BEFORE: &[u8] = b"uniform texture2d t; uniform texture3d v; sampler_state s { Filter = Linear; };\n\
    struct S { float4 pos : POSITION; float2 uv : TEXCOORD0; };\n\
    float4 main(S i) : TARGET {";

fuzz_target!(|input: &[u8]| {
    let Some((&first, text)) = input.split_first() else {
        return;
    };
    let text = text.split(|&byte| byte == 0).next().unwrap_or_default();
    if text.windows(7).any(|window| window == b"include") {
        return;
    }
    let text = if first & 1 == 0 {
        text.to_vec()
    } else {
        [BEFORE, text, b"}"].concat()
    };
    let text = CString::new(text).unwrap();
    let stage = STAGES[usize::from(first >> 1) % STAGES.len()];
    if let Err(difference) = check(&text, stage) {
        panic!("{difference}");
    }
});
