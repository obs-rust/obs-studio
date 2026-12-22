//! Test-binary link arguments for `obs-tests-graphics`.
//!
//! The D3D11 backend resolves libobs C symbols at runtime from `obs.dll`
//! (production) or from the main executable (standalone tests, where the
//! module is the test binary itself): `bfree` and `bmalloc` for vertex
//! buffers, index buffers, shader errors and the shader cache;
//! `shader_parse`, `error_data_buildstring`, `cf_lexer_free` and
//! `cf_preprocessor_free` for parsing HLSL; and `os_get_program_data_path_ptr`,
//! `os_mkdirs`, `gs_matrix_get`, `gs_get_effect` and `gs_effect_update_params`
//! for the shader cache directory and `device_draw`. The `obs-util` and
//! `obs-graphics` ports define them as `#[no_mangle]` exports and the test
//! binary links them, but a PE executable exports only the symbols the linker
//! is told to export, so the Windows test binaries re-export them here
//! (`dxgi::core_symbol`'s `GetModuleHandleW(NULL)` fallback).
//!
//! The target is read from Cargo's `CARGO_CFG_TARGET_*` variables rather than
//! a host `#[cfg(windows)]`: CI's `rust-tests-windows-wine` job cross-builds
//! `x86_64-pc-windows-msvc` from a Linux host, where the host cfg is false and
//! the flag would never reach the cross-linked test binaries. The flag is
//! emitted only for an MSVC target so a GNU-target build does not get an
//! `link.exe`-style `/EXPORT:` argument.
//!
//! `cargo:rustc-link-arg-tests` applies to test targets only: the shipped
//! `obs-graphics-d3d11` DLL is unaffected.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_ENV");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os == "windows" && target_env == "msvc" {
        println!("cargo:rustc-link-arg-tests=/EXPORT:bfree");
        println!("cargo:rustc-link-arg-tests=/EXPORT:shader_parse");
        println!("cargo:rustc-link-arg-tests=/EXPORT:error_data_buildstring");
        println!("cargo:rustc-link-arg-tests=/EXPORT:cf_lexer_free");
        println!("cargo:rustc-link-arg-tests=/EXPORT:cf_preprocessor_free");
        println!("cargo:rustc-link-arg-tests=/EXPORT:os_get_program_data_path_ptr");
        println!("cargo:rustc-link-arg-tests=/EXPORT:os_mkdirs");
        println!("cargo:rustc-link-arg-tests=/EXPORT:gs_matrix_get");
        println!("cargo:rustc-link-arg-tests=/EXPORT:gs_get_effect");
        println!("cargo:rustc-link-arg-tests=/EXPORT:gs_effect_update_params");
        println!("cargo:rustc-link-arg-tests=/EXPORT:bmalloc");
    }
}
