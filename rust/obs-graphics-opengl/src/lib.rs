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
//! ([`shader_parser`]). Nothing calls it yet.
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
//! The first slice that calls GL links it. This one calls no GL function, so
//! it does not. The question can be opened again when the C module goes.
//!
//! The tests are modules of `obs-tests-graphics`, included from
//! `rust/obs-graphics/tests/graphics.rs` out of
//! `rust/obs-graphics-opengl/tests/opengl/`.
#![deny(unsafe_code)]

pub mod ffi;
pub mod shader_parser;
pub mod winsys;
