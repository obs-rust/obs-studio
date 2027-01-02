//! Tier 1 for how a PipeWire video stream is drawn: its size after the crop
//! and transform, the rotation and flip of a draw, the colour space and range
//! of its format, and the server version.

use obs_linux_pipewire::video_view::{
    FLIP_U, FLIP_V, Rotation, Version, View, colorspace, flip, has_crop, height, parse_version,
    range, rotation, transform::*, version_at_least, width,
};

fn frame(width: u32, height: u32, transform: u32) -> View {
    View {
        width,
        height,
        transform,
        ..View::default()
    }
}

fn cropped(view: View, x: i32, y: i32, w: u32, h: u32) -> View {
    View {
        crop_valid: true,
        crop_x: x,
        crop_y: y,
        crop_width: w,
        crop_height: h,
        ..view
    }
}

const UPRIGHT: [u32; 4] = [NONE, FLIPPED, ROT_180, FLIPPED_180];
const TURNED: [u32; 4] = [ROT_90, FLIPPED_90, ROT_270, FLIPPED_270];

#[test]
fn a_crop_counts_only_when_it_leaves_out_part_of_the_frame() {
    let view = frame(1920, 1080, NONE);
    assert!(!has_crop(&view));
    assert!(!has_crop(&cropped(view, 0, 0, 1920, 1080)));
    assert!(!has_crop(&cropped(view, 0, 0, 4000, 4000)));
    assert!(has_crop(&cropped(view, 0, 0, 1919, 1080)));
    assert!(has_crop(&cropped(view, 0, 0, 1920, 1079)));
    assert!(has_crop(&cropped(view, 1, 0, 1920, 1080)));
    assert!(has_crop(&cropped(view, 0, -1, 1920, 1080)));
    let invalid = View {
        crop_valid: false,
        ..cropped(view, 10, 10, 100, 100)
    };
    assert!(!has_crop(&invalid));
}

#[test]
fn an_upright_frame_keeps_its_size_and_a_turned_one_swaps_it() {
    for t in UPRIGHT {
        let view = frame(1920, 1080, t);
        assert_eq!((width(&view), height(&view)), (1920, 1080), "{t}");
    }
    for t in TURNED {
        let view = frame(1920, 1080, t);
        assert_eq!((width(&view), height(&view)), (1080, 1920), "{t}");
    }
}

#[test]
fn the_size_is_the_crop_when_there_is_one() {
    for t in UPRIGHT {
        let view = cropped(frame(1920, 1080, t), 100, 50, 640, 480);
        assert_eq!((width(&view), height(&view)), (640, 480), "{t}");
    }
    for t in TURNED {
        let view = cropped(frame(1920, 1080, t), 100, 50, 640, 480);
        assert_eq!((width(&view), height(&view)), (480, 640), "{t}");
    }
    // A crop that covers the whole frame is no crop: the frame's size.
    let view = cropped(frame(1920, 1080, NONE), 0, 0, 4000, 3000);
    assert_eq!((width(&view), height(&view)), (1920, 1080));
}

#[test]
fn a_transform_a_server_made_up_has_no_size_rotation_or_flip() {
    for t in [8, 100, u32::MAX] {
        let view = cropped(frame(1920, 1080, t), 1, 1, 10, 10);
        assert_eq!((width(&view), height(&view)), (0, 0), "{t}");
        assert_eq!(rotation(&view), Rotation::default(), "{t}");
        assert_eq!(flip(t), 0, "{t}");
    }
}

#[test]
fn flipped_frames_flip_u_or_v() {
    assert_eq!(flip(FLIPPED), FLIP_U);
    assert_eq!(flip(FLIPPED_180), FLIP_U);
    assert_eq!(flip(FLIPPED_90), FLIP_V);
    assert_eq!(flip(FLIPPED_270), FLIP_V);
    for t in [NONE, ROT_90, ROT_180, ROT_270] {
        assert_eq!(flip(t), 0, "{t}");
    }
}

#[test]
fn a_rotation_moves_the_frame_back_into_view() {
    let rot = |t, v: View| rotation(&View { transform: t, ..v });
    let plain = frame(1920, 1080, NONE);
    let r = |degrees, offset_x, offset_y| Rotation {
        degrees,
        offset_x,
        offset_y,
    };

    assert_eq!(rot(NONE, plain), r(0, 0, 0));
    assert_eq!(rot(FLIPPED, plain), r(0, 0, 0));
    for t in [ROT_90, FLIPPED_90] {
        assert_eq!(rot(t, plain), r(90, 0, 1080), "{t}");
    }
    for t in [ROT_180, FLIPPED_180] {
        assert_eq!(rot(t, plain), r(180, 1920, 1080), "{t}");
    }
    for t in [ROT_270, FLIPPED_270] {
        assert_eq!(rot(t, plain), r(270, 1920, 0), "{t}");
    }

    let crop = cropped(plain, 10, 20, 640, 480);
    assert_eq!(rot(ROT_90, crop), r(90, 0, 480));
    assert_eq!(rot(ROT_180, crop), r(180, 640, 480));
    assert_eq!(rot(FLIPPED_270, crop), r(270, 640, 0));
}

#[test]
fn the_colour_matrix_and_range_map_to_libobs() {
    // SPA_VIDEO_COLOR_MATRIX_UNKNOWN, RGB, FCC, BT709, BT601, SMPTE240M, BT2020
    let cs: Vec<_> = (0..7).map(colorspace).collect();
    assert_eq!(cs, [0, 0, 0, 2, 1, 0, 0]); // VIDEO_CS_DEFAULT, _709, _601
    assert_eq!(colorspace(u32::MAX), 0);
    // SPA_VIDEO_COLOR_RANGE_UNKNOWN, 0_255, 16_235
    let ranges: Vec<_> = (0..3).map(range).collect();
    assert_eq!(ranges, [0, 2, 1]); // VIDEO_RANGE_DEFAULT, _FULL, _PARTIAL
    assert_eq!(range(3), 0);
    assert_eq!(range(u32::MAX), 0);
}

fn parsed(text: &str) -> (bool, Version) {
    let mut v = Version::default();
    (parse_version(text.as_bytes(), &mut v), v)
}

fn ver(major: i32, minor: i32, micro: i32) -> Version {
    Version {
        major,
        minor,
        micro,
    }
}

#[test]
fn a_server_version_reads_like_sscanf() {
    assert_eq!(parsed("1.2.7"), (true, ver(1, 2, 7)));
    assert_eq!(parsed("0.3.65-dev"), (true, ver(0, 3, 65)));
    assert_eq!(parsed("  1. 2.\t+3"), (true, ver(1, 2, 3)));
    assert_eq!(parsed("-1.-2.-3"), (true, ver(-1, -2, -3)));
    assert_eq!(parsed("1.2"), (false, ver(1, 2, 0)));
    assert_eq!(parsed("1 .2.3"), (false, ver(1, 0, 0)));
    assert_eq!(parsed("1.x.3"), (false, ver(1, 0, 0)));
    assert_eq!(parsed("1.-.3"), (false, ver(1, 0, 0)));
    assert_eq!(parsed(""), (false, ver(0, 0, 0)));
    assert_eq!(parsed("v1.2.3"), (false, ver(0, 0, 0)));
}

#[test]
fn a_number_past_int_wraps_as_glibc_stores_it() {
    // glibc reads a long and stores its low 32 bits; past a long, the long
    // saturates.
    assert_eq!(parsed("4294967297.0.0"), (true, ver(1, 0, 0)));
    assert_eq!(parsed("2147483648.0.0"), (true, ver(i32::MIN, 0, 0)));
    assert_eq!(
        parsed("99999999999999999999.0.0"),
        (true, ver(-1, 0, 0)) // LONG_MAX
    );
    assert_eq!(
        parsed("-99999999999999999999.0.0"),
        (true, ver(0, 0, 0)) // LONG_MIN
    );
}

#[test]
fn a_failed_parse_keeps_the_numbers_it_did_not_read() {
    let mut v = ver(7, 8, 9);
    assert!(!parse_version(b"5", &mut v));
    assert_eq!(v, ver(5, 8, 9));
}

#[test]
fn a_version_is_at_least_an_older_or_equal_one() {
    let v = ver(0, 3, 40);
    assert!(version_at_least(&v, 0, 3, 40));
    assert!(version_at_least(&v, 0, 3, 24));
    assert!(version_at_least(&v, 0, 2, 99));
    assert!(!version_at_least(&v, 0, 3, 41));
    assert!(!version_at_least(&v, 0, 4, 0));
    assert!(!version_at_least(&v, 1, 0, 0));
    assert!(version_at_least(&ver(1, 0, 0), 0, 3, 62));
    assert!(!version_at_least(&ver(0, 0, 0), 0, 3, 24));
}
