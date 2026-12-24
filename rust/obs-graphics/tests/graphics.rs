//! Shared category test executable.

// The D3D11 backend module (obs-rust/obs-studio#6531) is Windows-only; its
// tests load the built `libobs_d3d11.dll` through kernel32.
#[cfg(windows)]
#[path = "../../obs-graphics-d3d11/tests/d3d11/main.rs"]
mod d3d11;
#[path = "geometry/main.rs"]
mod geometry;
#[path = "linear/main.rs"]
mod linear;
#[path = "../../obs-graphics-opengl/tests/opengl/main.rs"]
mod opengl;
#[path = "render/main.rs"]
mod render;
#[path = "shader/main.rs"]
mod shader;
