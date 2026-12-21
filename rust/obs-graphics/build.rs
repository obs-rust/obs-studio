//! Test-binary link arguments for `obs-tests-graphics`.
//!
//! The D3D11 backend's `device_vertexbuffer_create` frees its `gs_vb_data`
//! with libobs's `bfree`, resolved at runtime from `obs.dll` (production) or
//! from the main executable (standalone tests, where the module is the test
//! binary itself). `obs-util` already defines `bfree` as a `#[no_mangle]`
//! export and the test binary links it, but a PE executable exports only the
//! symbols the linker is told to export, so the Windows test binaries re-export
//! it here (`dxgi::core_symbol`'s `GetModuleHandleW(NULL)` fallback).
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
    }
}
