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

/// The Windows D3D11 blend state behind `device_blend_function`,
/// `device_blend_function_separate` and `device_blend_op`, the C backend's
/// `BlendState` (`libobs-d3d11/d3d11-subsystem.hpp:848-876`) and setters
/// (`libobs-d3d11/d3d11-subsystem.cpp.hpp:2633-2670`).
#[cfg(windows)]
pub mod blend;

/// The Windows D3D11 device behind `device_create` / `device_destroy`, the
/// C backend's `gs_device` constructor and destructor
/// (`libobs-d3d11/d3d11-subsystem.cpp.hpp:900-922`), and the device state
/// the boot-path exports keep.
#[cfg(windows)]
pub mod d3d11;

/// The Windows D3D11 vertex buffers behind `device_vertexbuffer_create`,
/// `device_load_vertexbuffer`, `gs_vertexbuffer_destroy`,
/// `gs_vertexbuffer_flush`, `gs_vertexbuffer_flush_direct` and
/// `gs_vertexbuffer_get_data`, the C backend's `gs_vertex_buffer`
/// (`libobs-d3d11/d3d11-vertexbuffer.cpp.hpp:18-145`).
#[cfg(windows)]
pub mod vertexbuffer;

/// The Windows D3D11 swap chain, render-target and frame lifecycle behind
/// the swapchain, zstencil, render-target, sRGB, present and monitor-HDR
/// exports, the C backend's `gs_swap_chain` / `gs_zstencil_buffer` and
/// `gs_device` subset (`libobs-d3d11/d3d11-subsystem.cpp.hpp:100-350,
/// 1600-1780, 2220-2340`).
#[cfg(windows)]
pub mod swapchain;

/// Device-free helpers of the swap chain and render-target paths, shared
/// by `swapchain.rs` and the Tier 1 tests.
#[cfg(windows)]
pub mod swapchain_pure;

pub mod exports;
