//! The C ABI surface of the D3D11 backend: the `struct gs_exports` function
//! table (`libobs/graphics/graphics-internal.h`) that `gs_create()` resolves
//! from the loaded module, plus the types and constants those signatures
//! name.
//!
//! Names mirror the C headers verbatim so the port stays a line-by-line diff
//! against the original.
#![allow(non_camel_case_types, reason = "names mirror the C headers")]
#![allow(
    unsafe_code,
    reason = "the gs_exports C ABI surface is #[no_mangle] extern \"C\""
)]

/// The Windows DXGI walk behind `device_enum_adapters`, the C backend's
/// `EnumD3DAdapters` (`libobs-d3d11/d3d11-subsystem.cpp.hpp`).
#[cfg(windows)]
pub mod dxgi;

/// The Windows D3D11 device behind `device_create` / `device_destroy`, the
/// C backend's `gs_device` constructor and destructor
/// (`libobs-d3d11/d3d11-subsystem.cpp.hpp:900-922`).
#[cfg(windows)]
pub mod d3d11;

pub mod exports;
