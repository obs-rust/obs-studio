//! Tier 3 for how a PipeWire video stream is drawn: the Rust against the
//! original version checks, crop, rotation, flip, colour mapping and size
//! getters (`obs-c-oracle/legacy/linux-pipewire-video-view.h`).

use std::ffi::{CString, c_char, c_int};
use std::sync::Mutex;

use obs_linux_pipewire::video_view::{
    Version, View, colorspace, flip, has_crop, height, parse_version, range, rotation,
    version_at_least, width,
};
use proptest::prelude::*;

/// `struct oracle_pw_rotation`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Recorded {
    pushed: bool,
    angle: f32,
    offset_x: f32,
    offset_y: f32,
}

/// `struct oracle_pw_view_out`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Out {
    has_crop: bool,
    width: u32,
    height: u32,
    flip: c_int,
    rotated: bool,
    rotation: Recorded,
}

unsafe extern "C" {
    /// `in` is `struct oracle_pw_view`, laid out as [`View`].
    fn oracle_pipewire_video_view(view: *const View, out: *mut Out);
    fn oracle_pipewire_video_colorspace(matrix: u32) -> c_int;
    fn oracle_pipewire_video_range(range: u32) -> c_int;
    fn oracle_pipewire_version_parse(text: *const c_char, version: *mut Version) -> bool;
    fn oracle_pipewire_version_at_least(
        version: *const Version,
        major: c_int,
        minor: c_int,
        micro: c_int,
    ) -> bool;
}

/// The oracle's matrix stand-ins record into a global.
static ORACLE: Mutex<()> = Mutex::new(());

fn oracle_view(view: &View) -> Out {
    let _guard = ORACLE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut out = Out::default();
    // SAFETY: both point to live values of the layout the oracle uses.
    unsafe { oracle_pipewire_video_view(view, &mut out) };
    out
}

/// What the Rust makes a draw do, as the original records it: the matrix is
/// pushed only for a rotation, then turned by `degrees` and moved by
/// `(float)-(double)offset`.
fn rust_view(view: &View) -> Out {
    let rot = rotation(view);
    let rotated = rot.degrees != 0;
    Out {
        has_crop: has_crop(view),
        width: width(view),
        height: height(view),
        flip: flip(view.transform) as c_int,
        rotated,
        rotation: if rotated {
            Recorded {
                pushed: true,
                angle: rot.degrees as f32,
                offset_x: -f64::from(rot.offset_x) as f32,
                offset_y: -f64::from(rot.offset_y) as f32,
            }
        } else {
            Recorded::default()
        },
    }
}

fn check_view(view: View) {
    assert_eq!(rust_view(&view), oracle_view(&view), "{view:?}");
}

fn oracle_parse(text: &[u8], start: Version) -> (bool, Version) {
    let text = CString::new(text).expect("no NUL");
    let mut version = start;
    // SAFETY: a C string and a live struct obs_pw_version.
    let ok = unsafe { oracle_pipewire_version_parse(text.as_ptr(), &mut version) };
    (ok, version)
}

fn rust_parse(text: &[u8], start: Version) -> (bool, Version) {
    let mut version = start;
    (parse_version(text, &mut version), version)
}

#[test]
fn every_transform_and_crop_edge_matches_the_original() {
    let sizes = [(0, 0), (1, 1), (1920, 1080), (1080, 1920), (u32::MAX, 7)];
    let crops = [
        None,
        Some((0, 0, 1920, 1080)),
        Some((0, 0, 1919, 1080)),
        Some((0, 0, 1920, 1079)),
        Some((1, 0, 1920, 1080)),
        Some((0, -1, 10, 10)),
        Some((i32::MIN, i32::MAX, u32::MAX, 0)),
    ];
    for (w, h) in sizes {
        for transform in (0..10).chain([u32::MAX]) {
            for crop in crops {
                let mut view = View {
                    width: w,
                    height: h,
                    transform,
                    ..View::default()
                };
                if let Some((x, y, cw, ch)) = crop {
                    view.crop_valid = true;
                    view.crop_x = x;
                    view.crop_y = y;
                    view.crop_width = cw;
                    view.crop_height = ch;
                }
                check_view(view);
                check_view(View {
                    crop_valid: false,
                    ..view
                });
            }
        }
    }
}

#[test]
fn every_colour_matrix_and_range_matches_the_original() {
    for value in (0..16).chain([u32::MAX, 0x8000_0000]) {
        // SAFETY: plain values.
        let (cs, r) = unsafe {
            (
                oracle_pipewire_video_colorspace(value),
                oracle_pipewire_video_range(value),
            )
        };
        assert_eq!(colorspace(value), cs, "matrix {value}");
        assert_eq!(range(value), r, "range {value}");
    }
}

#[test]
fn server_versions_parse_as_the_original() {
    let start = Version {
        major: 7,
        minor: 8,
        micro: 9,
    };
    for text in [
        "1.2.7",
        "0.3.65-dev",
        "  1. 2.\t+3",
        "\n\x0b\x0c\r1.2.3",
        "-1.-2.-3",
        "1.2",
        "1.2.",
        "1 .2.3",
        "1.x.3",
        "1.-.3",
        "1.+",
        "",
        " ",
        "v1.2.3",
        "007.08.0009",
        "1..2",
        "1.2.3.4",
    ] {
        let text = text.as_bytes();
        assert_eq!(
            rust_parse(text, start),
            oracle_parse(text, start),
            "{:?}",
            String::from_utf8_lossy(text)
        );
    }
}

#[test]
fn version_checks_match_the_original() {
    let values = [-1, 0, 1, 2, 3, 24, 33, 40, 62, i32::MAX, i32::MIN];
    for &major in &values[..5] {
        for &minor in &values {
            for &micro in &values {
                let v = Version {
                    major,
                    minor,
                    micro,
                };
                for (a, b, c) in [(0, 3, 24), (0, 3, 33), (0, 3, 40), (0, 3, 62), (1, 0, 0)] {
                    // SAFETY: a live struct obs_pw_version.
                    let c_result = unsafe { oracle_pipewire_version_at_least(&v, a, b, c) };
                    assert_eq!(version_at_least(&v, a, b, c), c_result, "{v:?} {a}.{b}.{c}");
                }
            }
        }
    }
}

/// Text of the kind a server version is made of. Numbers stay within an
/// `int`: past it, each C library stores something else.
fn version_text() -> impl Strategy<Value = Vec<u8>> {
    let piece = prop_oneof![
        "[0-9]{1,9}".prop_map(String::into_bytes),
        Just(b".".to_vec()),
        Just(b"-".to_vec()),
        Just(b"+".to_vec()),
        Just(b" ".to_vec()),
        Just(b"\t".to_vec()),
        "[a-z]".prop_map(String::into_bytes),
    ];
    proptest::collection::vec(piece, 0..10).prop_map(|pieces| pieces.concat())
}

proptest! {
    #[test]
    fn any_view_matches_the_original(
        width in prop_oneof![0u32..4, 1000u32..3000, any::<u32>()],
        height in prop_oneof![0u32..4, 1000u32..3000, any::<u32>()],
        transform in prop_oneof![0u32..8, any::<u32>()],
        crop_valid in any::<bool>(),
        crop_x in prop_oneof![-2i32..3, any::<i32>()],
        crop_y in prop_oneof![-2i32..3, any::<i32>()],
        crop_width in prop_oneof![0u32..4, 1000u32..3000, any::<u32>()],
        crop_height in prop_oneof![0u32..4, 1000u32..3000, any::<u32>()],
    ) {
        check_view(View {
            width,
            height,
            transform,
            crop_valid,
            crop_x,
            crop_y,
            crop_width,
            crop_height,
        });
    }

    #[test]
    fn any_version_text_parses_as_the_original(text in version_text(), major in any::<i32>()) {
        let start = Version { major, minor: 5, micro: 6 };
        prop_assert_eq!(rust_parse(&text, start), oracle_parse(&text, start));
    }
}
