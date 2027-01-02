//! Tier 3 for the formats a PipeWire video stream offers: the Rust against
//! the original `build_format` and `build_format_params`
//! (`obs-c-oracle/legacy/linux-pipewire-format-params.h`).

use obs_linux_pipewire::format_params::{
    Fraction, Param, Ranges, Rectangle, Request, params, ranges,
};
use obs_linux_pipewire::video_view::Version;
use proptest::prelude::*;

/// `ORACLE_PW_MAX_MODIFIERS` of the oracle.
const MAX_MODIFIERS: usize = 64;

#[repr(C)]
#[derive(Clone, Copy)]
struct OracleParam {
    format: u32,
    n_modifiers: u32,
    modifiers: [u64; MAX_MODIFIERS],
    size: [Rectangle; 3],
    framerate: [Fraction; 3],
}

unsafe extern "C" {
    fn oracle_pipewire_format_params(
        request: *const Request,
        counts: *const usize,
        n_formats: u32,
        server: *const Version,
        out: *mut OracleParam,
    ) -> u32;
}

/// The params the original builds, with the ranges of each, or none when it
/// refuses to build any.
fn oracle(request: &Request, counts: &[usize], server: &Version) -> Vec<(Param, Ranges)> {
    let empty = OracleParam {
        format: 0,
        n_modifiers: 0,
        modifiers: [0; MAX_MODIFIERS],
        size: [Rectangle::default(); 3],
        framerate: [Fraction::default(); 3],
    };
    let mut out = vec![empty; 2 * counts.len()];
    let n_formats = u32::try_from(counts.len()).expect("a short list");
    // SAFETY: `counts` holds `n_formats` values and `out` has room for the
    // 2 * n_formats params the original builds at most.
    let n = unsafe {
        oracle_pipewire_format_params(
            request,
            counts.as_ptr(),
            n_formats,
            server,
            out.as_mut_ptr(),
        )
    };
    if n == u32::MAX {
        return Vec::new();
    }
    out.truncate(n as usize);
    out.iter()
        .map(|p| {
            let format = p.format as usize;
            let with = p.n_modifiers > 0;
            if with {
                // The preferred modifier, then the list.
                let n = counts[format];
                assert_eq!(p.n_modifiers as usize, n + 1);
                let list: Vec<u64> = (0..n as u64).map(|j| format as u64 * 1000 + j).collect();
                assert_eq!(&p.modifiers[1..=n], list.as_slice());
                assert_eq!(p.modifiers[0], list[0]);
            }
            (
                Param {
                    format: p.format,
                    modifiers: with,
                },
                Ranges {
                    size: p.size,
                    framerate: p.framerate,
                },
            )
        })
        .collect()
}

fn rust(request: &Request, counts: &[usize], server: &Version) -> Vec<(Param, Ranges)> {
    let r = ranges(request);
    params(counts, server).into_iter().map(|p| (p, r)).collect()
}

fn version() -> impl Strategy<Value = Version> {
    (0..3i32, 0..5i32, 30..45i32).prop_map(|(major, minor, micro)| Version {
        major,
        minor,
        micro,
    })
}

fn fraction() -> impl Strategy<Value = Fraction> {
    (0..400u32, 0..3u32).prop_map(|(num, denom)| Fraction { num, denom })
}

fn rectangle() -> impl Strategy<Value = Rectangle> {
    (0..9000u32, 0..5000u32).prop_map(|(width, height)| Rectangle { width, height })
}

fn request() -> impl Strategy<Value = Request> {
    (
        any::<bool>(),
        fraction(),
        any::<bool>(),
        rectangle(),
        fraction(),
        rectangle(),
    )
        .prop_map(
            |(framerate_set, framerate, resolution_set, resolution, video_fps, video_output)| {
                Request {
                    framerate_set,
                    framerate,
                    resolution_set,
                    resolution,
                    video_fps,
                    video_output,
                }
            },
        )
}

#[test]
fn a_screen_capture_matches_the_original() {
    let request = Request {
        video_fps: Fraction { num: 60, denom: 1 },
        video_output: Rectangle {
            width: 1920,
            height: 1080,
        },
        ..Request::default()
    };
    let server = Version {
        major: 1,
        minor: 2,
        micro: 7,
    };
    let counts = [6, 6, 6, 6, 0, 0];
    let expected = oracle(&request, &counts, &server);
    assert_eq!(expected.len(), 10);
    assert_eq!(rust(&request, &counts, &server), expected);
}

#[test]
fn no_formats_no_params_like_the_original() {
    let server = Version {
        major: 1,
        minor: 0,
        micro: 0,
    };
    assert!(oracle(&Request::default(), &[], &server).is_empty());
    assert!(rust(&Request::default(), &[], &server).is_empty());
}

proptest! {
    #[test]
    fn params_match_the_original(
        request in request(),
        counts in prop::collection::vec(0..8usize, 0..7),
        server in version(),
    ) {
        prop_assert_eq!(rust(&request, &counts, &server), oracle(&request, &counts, &server));
    }
}
