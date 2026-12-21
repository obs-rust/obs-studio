//! Rust port of the `libobs-d3d11` D3D11 graphics host backend (obs-rust/
//! obs-studio#6531).
//!
//! The crate declares the full required `struct gs_exports` surface
//! (`libobs/graphics/graphics-internal.h`, resolved by
//! `load_graphics_imports()` in `libobs/graphics/graphics-imports.c.h`) as
//! `extern "C"` exports so a built `libobs_d3d11` module resolves through
//! `gs_create()`'s import loader. Device identity, the device lifecycle
//! (`device_create` / `device_destroy`) and the `gs_create` boot-path exports
//! (context entry, vertex buffers, blend state) are implemented; the
//! remaining rendering paths land in later slices and the C backend in
//! `libobs-d3d11/` keeps shipping until then.
//!
//! The tests live in the graphics category binary: they are modules of
//! `obs-tests-graphics`, included from `rust/obs-graphics/tests/graphics.rs`
//! out of `rust/obs-graphics-d3d11/tests/d3d11/`.
#![deny(unsafe_code)]

/// Device-free helpers of the `gs_create` boot path, shared by the backend
/// and its Tier 1 tests (`tests/d3d11/pure.rs` includes this file with
/// `#[path]`, so it must stay free of crate imports).
#[cfg_attr(
    not(windows),
    allow(
        dead_code,
        reason = "the Windows-only vertexbuffer and blend modules are its only users"
    )
)]
#[path = "ffi/boot_path_pure.rs"]
pub(crate) mod boot_path_pure;

pub mod ffi;
