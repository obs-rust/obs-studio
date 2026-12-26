//! obs-graphics-opengl tests (obs-rust/obs-studio#7697, #7710). They run in
//! `obs-tests-graphics`, included by `rust/obs-graphics/tests/graphics.rs`.
//!
//! The tests load the built module, as `gs_create()` does, instead of
//! linking the crate: `obs-graphics` and the C oracle define some of the same
//! symbols (`gs_texture_destroy`, `gs_shader_set_texture`, ...).

mod alloc_count;
mod buffers;
mod c_source;
mod drawing;
mod effects;
mod gl_port;
mod gl_port_drawing;
mod gl_port_shaders;
mod gl_port_textures;
mod glsl;
#[cfg(not(target_os = "macos"))]
mod identity;
#[cfg(target_os = "linux")]
mod mesa;
mod parser_functions;
mod recorder;
mod shader_parser;
mod shaders;
mod surface;
mod textures;
mod winsys;

/// The module Cargo built for this test run.
///
/// Not on macOS: that lane runs on another machine, from a bundle that
/// carries the test executables and no libraries
/// (`ci/macos_test_artifact.py`). `surface.rs` checks the macOS exports in
/// the crate's source, on every host.
#[cfg(not(target_os = "macos"))]
mod module {
    use std::env::consts::{DLL_PREFIX, DLL_SUFFIX};
    use std::path::PathBuf;

    /// Cargo puts a dev-dependency's cdylib in the profile directory, in its
    /// `deps/`, or in `build/<package>/<hash>/out/`, depending on its
    /// version and on how the crate was built.
    fn path() -> PathBuf {
        let name = format!("{DLL_PREFIX}obs_graphics_opengl{DLL_SUFFIX}");
        let exe = std::env::current_exe().unwrap();
        for dir in exe.ancestors().skip(1).take(6) {
            let mut found = vec![dir.join(&name)];
            if dir.file_name().is_some_and(|dir| dir == "build")
                && let Ok(units) = std::fs::read_dir(dir.join("obs-graphics-opengl"))
            {
                found.extend(
                    units
                        .flatten()
                        .map(|unit| unit.path().join("out").join(&name)),
                );
            }
            let newest = found
                .into_iter()
                .filter_map(|path| Some((path.metadata().ok()?.modified().ok()?, path)))
                .max();
            if let Some((_, path)) = newest {
                return path;
            }
        }
        panic!(
            "no {name} above {} (build it: soldr cargo build -p obs-graphics-opengl)",
            exe.display()
        );
    }

    pub(super) fn load() -> libloading::Library {
        let path = path();
        // SAFETY: the module has no initialisers of its own; loading it runs
        // only the Rust runtime's.
        unsafe { libloading::Library::new(&path) }
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
    }
}
