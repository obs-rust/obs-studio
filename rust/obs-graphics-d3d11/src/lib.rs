//! Rust port of the `libobs-d3d11` D3D11 graphics host backend (obs-rust/
//! obs-studio#6531).
//!
//! Slice 1 is the crate scaffold: every hard-required `struct gs_exports`
//! symbol (`libobs/graphics/graphics-internal.h`, resolved by
//! `load_graphics_imports()` in `libobs/graphics/graphics-imports.c.h`) is
//! declared as an `extern "C"` export so a built `libobs_d3d11` module
//! resolves through `gs_create()`'s import loader, and the device-identity
//! surface is implemented. The rendering paths land in later slices; the C
//! backend in `libobs-d3d11/` keeps shipping until then.
//!
//! The tests live in the graphics category binary: they are modules of
//! `obs-tests-graphics`, included from `rust/obs-graphics/tests/graphics.rs`
//! out of `rust/obs-graphics-d3d11/tests/d3d11/`.
#![deny(unsafe_code)]

pub mod ffi;
