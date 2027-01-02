//! Tier 1 for the formats a PipeWire video stream offers: the params, their
//! order, their ranges and the bytes their pods take.

use obs_linux_pipewire::format_params::{
    Fraction, MAX_FRAMERATE, MAX_SIZE, Param, Rectangle, Request, params, pod_size, ranges,
};
use obs_linux_pipewire::video_view::Version;

const DMABUF: Version = Version {
    major: 0,
    minor: 3,
    micro: 33,
};
const OLD: Version = Version {
    major: 0,
    minor: 3,
    micro: 32,
};

const fn param(format: u32, modifiers: bool) -> Param {
    Param { format, modifiers }
}

fn obs_video() -> Request {
    Request {
        video_fps: Fraction { num: 60, denom: 1 },
        video_output: Rectangle {
            width: 1920,
            height: 1080,
        },
        ..Request::default()
    }
}

#[test]
fn formats_with_modifiers_come_first_then_every_format_without() {
    assert_eq!(
        params(&[3, 0, 1], &DMABUF),
        [
            param(0, true),
            param(2, true),
            param(0, false),
            param(1, false),
            param(2, false),
        ]
    );
}

#[test]
fn a_server_before_0_3_33_gets_no_modifiers() {
    assert_eq!(
        params(&[3, 0, 1], &OLD),
        [param(0, false), param(1, false), param(2, false)]
    );
    let newer = Version {
        major: 1,
        minor: 0,
        micro: 0,
    };
    assert_eq!(params(&[2], &newer), [param(0, true), param(0, false)]);
}

#[test]
fn no_formats_no_params() {
    assert!(params(&[], &DMABUF).is_empty());
}

#[test]
fn a_stream_without_settings_offers_any_size_and_framerate_preferring_obs_video() {
    let r = ranges(&obs_video());
    assert_eq!(
        r.size,
        [
            Rectangle {
                width: 1920,
                height: 1080
            },
            Rectangle {
                width: 1,
                height: 1
            },
            MAX_SIZE,
        ]
    );
    assert_eq!(
        r.framerate,
        [
            Fraction { num: 60, denom: 1 },
            Fraction { num: 0, denom: 1 },
            MAX_FRAMERATE,
        ]
    );
}

#[test]
fn a_framerate_or_resolution_asked_for_is_the_only_one_offered() {
    let asked_rate = Fraction {
        num: 30000,
        denom: 1001,
    };
    let asked_size = Rectangle {
        width: 640,
        height: 480,
    };
    let r = ranges(&Request {
        framerate_set: true,
        framerate: asked_rate,
        ..obs_video()
    });
    assert_eq!(r.framerate, [asked_rate; 3]);
    assert_eq!(r.size[0].width, 1920);
    assert_eq!(r.size[2], MAX_SIZE);

    let r = ranges(&Request {
        resolution_set: true,
        resolution: asked_size,
        ..obs_video()
    });
    assert_eq!(r.size, [asked_size; 3]);
    assert_eq!(r.framerate[0], Fraction { num: 60, denom: 1 });
}

/// The sizes PipeWire's pod builder writes (spa/pod/builder.h): an object
/// of 16 bytes with five props of 24 (three ids) and 56 (two range
/// choices); the modifier prop adds 8 for its key and flags, 24 for the
/// choice and 8 for each long, the preferred one first.
#[test]
fn pod_sizes_match_the_spa_pod_builder() {
    assert_eq!(pod_size(0), 200);
    assert_eq!(pod_size(1), 248);
    assert_eq!(pod_size(4), 272);
    assert_eq!(pod_size(40), 560);
}
