//! Which window system layer the backend uses on Linux and the BSDs: the
//! choice `init_winsys()` makes in `libobs-opengl/gl-nix.c.h`. Windows (WGL)
//! and macOS (Cocoa) have only one, so there is nothing to choose there.
//!
//! The Tier 1 and Tier 3 tests include this file with `#[path]`, so it must
//! stay free of crate imports.

/// `OBS_NIX_PLATFORM_X11_EGL` of `libobs/obs-nix-platform.h`.
pub const OBS_NIX_PLATFORM_X11_EGL: i32 = 1;
/// `OBS_NIX_PLATFORM_WAYLAND` of `libobs/obs-nix-platform.h`.
pub const OBS_NIX_PLATFORM_WAYLAND: i32 = 2;

/// A window system layer of the backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WinSys {
    /// `gl-x11-egl.c.h`.
    X11Egl,
    /// `gl-wayland-egl.c.h`.
    WaylandEgl,
}

/// The layer for `platform` (`enum obs_nix_platform_type`, what
/// `obs_get_nix_platform()` returns). `wayland` says whether the build has
/// Wayland support (`ENABLE_WAYLAND`).
///
/// `None` means that the build has no layer for `platform`. The C then
/// asserts, or calls through a null table when asserts are off.
pub fn select(platform: i32, wayland: bool) -> Option<WinSys> {
    match platform {
        OBS_NIX_PLATFORM_X11_EGL => Some(WinSys::X11Egl),
        OBS_NIX_PLATFORM_WAYLAND if wayland => Some(WinSys::WaylandEgl),
        _ => None,
    }
}
