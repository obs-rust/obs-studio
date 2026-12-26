//! The C ABI of the OpenGL backend: the functions `gs_create()` resolves
//! from the module into `struct gs_exports`
//! (`libobs/graphics/graphics-internal.h`), and the types they name.
//!
//! Names mirror the C headers.
#![allow(non_camel_case_types, reason = "names mirror the C headers")]
#![allow(
    unsafe_code,
    reason = "the gs_exports C ABI surface is #[no_mangle] extern \"C\""
)]

use crate::shader_parser;

/// Vertex and index buffers.
pub mod buffers;
/// The state of a device.
pub mod device;
/// Drawing, clearing, the viewport and the projection.
pub mod drawing;
/// Color formats.
pub mod formats;
/// OpenGL.
pub mod gl;
/// The functions of libobs.
pub mod host;
/// Shader parameters.
pub mod params;
/// libobs's shader parser.
pub mod parser;
/// Sampler states.
pub mod samplers;
/// Shaders and programs.
pub mod shaders;
/// Staging surfaces.
pub mod stagesurf;
/// The render state that GL keeps.
pub mod state;
/// Render targets and depth buffers.
pub mod targets;
/// 2D, volume and cube textures.
pub mod textures;
/// GPU timers.
pub mod timers;
/// Texture units.
pub mod units;

/// The exports every platform has.
pub mod exports;

/// The exports of `graphics-imports-linux.h`, and the two optional ones that
/// the C module defines only on Linux and the BSDs.
#[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "dragonfly"))]
pub mod exports_linux;

/// The exports of `graphics-imports-macos.h`.
#[cfg(target_os = "macos")]
pub mod exports_macos;

/// The exports of `graphics-imports-windows.h` that the C module has.
#[cfg(windows)]
pub mod exports_windows;
