//! Tier 1 and Tier 3 for the choice between X11 and Wayland, against the
//! original `init_winsys()` (`libobs-opengl/gl-nix.c.h`), built with and
//! without `ENABLE_WAYLAND`.
//!
//! One intentional difference: for a platform without a layer the C asserts.
//! The oracle compiles that assert out, as a release build does, and reports
//! the null table the C is left with. The port returns `None`.

use std::ffi::c_int;

use obs_c_oracle as _;
use proptest::prelude::{ProptestConfig, any, prop_oneof, proptest};

#[path = "../../src/winsys.rs"]
mod port;

use port::{OBS_NIX_PLATFORM_WAYLAND, OBS_NIX_PLATFORM_X11_EGL, WinSys, select};

unsafe extern "C" {
    /// 0: no layer, 1: X11, 2: Wayland.
    fn oracle_gl_init_winsys(platform: c_int, wayland: bool) -> c_int;
}

fn c_choice(platform: i32, wayland: bool) -> Option<WinSys> {
    // SAFETY: the fixture takes any value and resets its state on each call.
    match unsafe { oracle_gl_init_winsys(platform, wayland) } {
        0 => None,
        1 => Some(WinSys::X11Egl),
        2 => Some(WinSys::WaylandEgl),
        other => panic!("unknown layer {other}"),
    }
}

#[test]
fn x11_does_not_depend_on_wayland_support() {
    for wayland in [false, true] {
        assert_eq!(
            select(OBS_NIX_PLATFORM_X11_EGL, wayland),
            Some(WinSys::X11Egl)
        );
    }
}

#[test]
fn wayland_needs_wayland_support() {
    assert_eq!(
        select(OBS_NIX_PLATFORM_WAYLAND, true),
        Some(WinSys::WaylandEgl)
    );
    assert_eq!(select(OBS_NIX_PLATFORM_WAYLAND, false), None);
}

#[test]
fn an_unknown_platform_has_no_layer() {
    for platform in [i32::MIN, -1, 0, 3, i32::MAX] {
        assert_eq!(select(platform, true), None, "{platform}");
        assert_eq!(select(platform, false), None, "{platform}");
    }
}

#[test]
fn every_known_platform_matches_c() {
    for platform in -1..=3 {
        for wayland in [false, true] {
            assert_eq!(
                select(platform, wayland),
                c_choice(platform, wayland),
                "{platform} {wayland}"
            );
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(256)))]
    #[test]
    fn any_platform_matches_c(platform in prop_oneof![-1..=3, any::<i32>()], wayland: bool) {
        assert_eq!(select(platform, wayland), c_choice(platform, wayland));
    }
}
