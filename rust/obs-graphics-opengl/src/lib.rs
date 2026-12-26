//! Rust port of the `libobs-opengl` OpenGL graphics host backend
//! (obs-rust/obs-studio#7648).
//!
//! First slice (#7697): the module has every export that
//! `load_graphics_imports()` (`libobs/graphics/graphics-imports.c.h`) needs
//! on each platform, and the rest of what the C module exports. Device
//! identity is implemented, and so is the choice between X11 and Wayland
//! ([`winsys`]). Every other export reports failure: `device_create` returns
//! `GS_ERROR_NOT_SUPPORTED`, so `gs_create()` fails cleanly and no other
//! export is ever called with a device. The C module in `libobs-opengl/` is
//! the one that ships.
//!
//! Second slice (#7710), so far the translation of shaders to GLSL
//! ([`shader_parser`]), vertex and index buffers ([`ffi::buffers`]), GPU timers
//! ([`ffi::timers`]), textures and the copies between them
//! ([`ffi::textures`]), staging surfaces ([`ffi::stagesurf`]), sampler states
//! ([`ffi::samplers`]), and shaders with their parameters, programs and texture
//! units ([`ffi::shaders`], [`ffi::params`], [`ffi::units`]). Their exports are
//! complete, but nothing can call them until there is a device.
//!
//! The text of a shader goes through libobs's own parser ([`ffi::parser`]).
//!
//! [`ffi::gl::Gl`] stands for a current context, and the types that own a GL
//! object keep one, so an object cannot be made or deleted without it.
//!
//! Differences from the C, all in cases where the C crashes or leaks:
//!
//! - A flush of a vertex buffer that is not dynamic logs the C's error. The C
//!   reads through a null pointer first.
//! - When GL has no memory for texture coordinates, the buffer that was made
//!   for them is deleted with the others. The C loses its name. It also loses
//!   a query, in debug builds, after an error of `glEndQuery`.
//! - A flush skips texture coordinates without an array, as it does the other
//!   arrays. The C copies from null.
//! - Compressed volume textures, and compressed cube textures with a side that
//!   is not a multiple of 4, have the right size in bytes. The C passes 0 for
//!   the one and leaves out the partial blocks of the other, and GL rejects
//!   both.
//! - A copy through a framebuffer deletes the framebuffer for the size before.
//!   The C loses it.
//! - Staging on macOS fails when GL has no framebuffer. The C reads through a
//!   null pointer.
//! - A failed map leaves the caller's address and pitch alone, and a null
//!   address is a failure.
//! - A null handle does nothing. libobs checks for one before every call.
//! - A sampler that GL made is deleted when an older error is found right after.
//!   The C loses it.
//! - A sampler that is set for the next draw and destroyed before it is not
//!   used. The draw takes the sampler of the shader. The C reads freed memory
//!   (#8037).
//! - When GL does not give the compiler's log, the log line ends there. The C
//!   prints uninitialised memory.
//!
//! # GL function loader
//!
//! The port keeps the generated loader in `deps/glad` and calls it through
//! this crate's `ffi` module. Reasons:
//!
//! - The C module uses the same loader. Both then resolve the same entry
//!   points and see the same `GLAD_*` extension flags, so a difference in a
//!   differential test comes from the port and not from the loader.
//! - It covers GL, EGL and WGL, which the later slices need. A Rust
//!   replacement means another generated table or new dependencies, and
//!   changes nothing for the user.
//! - `libobs-opengl` and `plugins/linux-pipewire` still need `deps/glad`, so
//!   replacing it here would remove no code.
//!
//! `build.rs` links it since the buffers and timers. The question can be opened
//! again when the C module goes.
//!
//! The tests are modules of `obs-tests-graphics`, included from
//! `rust/obs-graphics/tests/graphics.rs` out of
//! `rust/obs-graphics-opengl/tests/opengl/`.
#![deny(unsafe_code)]

pub mod ffi;
pub mod shader_parser;
pub mod winsys;
