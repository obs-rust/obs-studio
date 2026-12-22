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

/// Device-free helpers of the 2D-texture, sampler, stage-surface,
/// copy/stage, render-state and projection exports: converters, state bags,
/// descriptors, validation and projection math, shared by `textures.rs`
/// and the Tier 1 tests. Unconditional because `exports.rs` re-exports the
/// `gs_rect` / `gs_sampler_info` layouts in every target's signatures.
pub mod textures_pure;

/// The Windows D3D11 2D textures, sampler states, stage surfaces, copy/
/// stage paths, render-state setters, viewport/scissor and projection
/// behind the #7423 exports, the C backend's `gs_texture_2d`,
/// `gs_stage_surface`, `gs_sampler_state` and `gs_device` subset
/// (`libobs-d3d11/d3d11-texture2d.cpp.hpp:20-289`,
/// `d3d11-stagesurf.cpp.hpp:20-43`,
/// `d3d11-samplerstate.cpp.hpp:64-88`,
/// `d3d11-subsystem.cpp.hpp:885-953, 1002-1029, 1707-1807, 1929-1932,
/// 2003-2063, 2133-2139, 2151-2198, 2258-2386, 2500-2525, 2564-2836,
/// 2854-2928, 2994-3024, 3063-3093`).
#[cfg(windows)]
pub mod textures;

/// Device-free helpers of the #7429 shader, shader-parameter, index-buffer
/// and draw exports: HLSL parsing/rewriting records, input layouts, sampler
/// conversion, constant-buffer packing, the compile cache and index-buffer
/// decisions, shared by `shaders.rs` and the Tier 1 tests. Unconditional
/// because `exports.rs` re-exports its `vec2`/`vec3`/`vec4`/`matrix3`/
/// `matrix4`/`gs_shader_param_info` layouts in every target's signatures.
pub mod shaders_pure;

/// The Windows D3D11 shaders, shader parameters, index buffers, shader
/// loaders and `device_draw` behind the #7429 exports, the C backend's
/// `gs_shader` / `gs_vertex_shader` / `gs_pixel_shader` /
/// `gs_index_buffer` and `gs_device` draw subset
/// (`libobs-d3d11/d3d11-shader.cpp.hpp`,
/// `libobs-d3d11/d3d11-shaderprocessor.cpp.hpp`,
/// `libobs-d3d11/d3d11-indexbuffer.cpp.hpp`,
/// `libobs-d3d11/d3d11-subsystem.cpp.hpp:620-1030, 1809-1870, 1889-2160,
/// 2403-2467, 3150-3200`).
#[cfg(windows)]
pub mod shaders;

pub mod exports;
