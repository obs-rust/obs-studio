//! How a PipeWire video stream is drawn (`pipewire.c.h`): the size a source
//! reports after the crop and the transform of the last frame, the rotation
//! and flip its draw applies, the colour space and range of its format, and
//! the server version that decides which format features are asked for.
//!
//! The crop, the transform, the format and the version all come from the
//! server, another process: any value is possible. The matrix calls, the
//! draw and the stream calls stay C.

use core::ffi::c_int;

/// `SPA_META_TRANSFORMATION_*` (`spa/buffer/meta.h`): the transform of a
/// frame. Rotations are counter-clockwise; `FLIPPED*` flip around the
/// vertical axis first.
pub mod transform {
    pub const NONE: u32 = 0;
    pub const ROT_90: u32 = 1;
    pub const ROT_180: u32 = 2;
    pub const ROT_270: u32 = 3;
    pub const FLIPPED: u32 = 4;
    pub const FLIPPED_90: u32 = 5;
    pub const FLIPPED_180: u32 = 6;
    pub const FLIPPED_270: u32 = 7;
}

/// `GS_FLIP_U` (`graphics/graphics.h`).
pub const FLIP_U: u32 = 1 << 0;
/// `GS_FLIP_V` (`graphics/graphics.h`).
pub const FLIP_V: u32 = 1 << 1;

/// `struct obs_pipewire_video_view`: the frame size of a stream's format,
/// and the crop region and transform of its last frame.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct View {
    pub width: u32,
    pub height: u32,
    /// An `enum spa_meta_videotransform_value`, or anything else a server
    /// sends.
    pub transform: u32,
    pub crop_valid: bool,
    pub crop_x: i32,
    pub crop_y: i32,
    pub crop_width: u32,
    pub crop_height: u32,
}

/// `struct obs_pipewire_video_rotation`: the rotation a draw applies, and the
/// offset it moves the frame by first. `degrees` 0 is no rotation.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rotation {
    pub degrees: u32,
    pub offset_x: u32,
    pub offset_y: u32,
}

/// The size of what is shown before the transform: the crop region when
/// there is one, otherwise the frame.
fn shown(view: &View) -> (u32, u32) {
    if has_crop(view) {
        (view.crop_width, view.crop_height)
    } else {
        (view.width, view.height)
    }
}

/// Whether the crop region leaves out part of the frame.
pub fn has_crop(view: &View) -> bool {
    view.crop_valid
        && (view.crop_x != 0
            || view.crop_y != 0
            || view.crop_width < view.width
            || view.crop_height < view.height)
}

/// The width a source reports: of the crop region or the frame, turned with
/// the transform. 0 for a transform that is none of [`transform`].
pub fn width(view: &View) -> u32 {
    let (w, h) = shown(view);
    match view.transform {
        transform::NONE | transform::FLIPPED | transform::ROT_180 | transform::FLIPPED_180 => w,
        transform::ROT_90 | transform::FLIPPED_90 | transform::ROT_270 | transform::FLIPPED_270 => {
            h
        }
        _ => 0,
    }
}

/// The height a source reports, as [`width`].
pub fn height(view: &View) -> u32 {
    let (w, h) = shown(view);
    match view.transform {
        transform::NONE | transform::FLIPPED | transform::ROT_180 | transform::FLIPPED_180 => h,
        transform::ROT_90 | transform::FLIPPED_90 | transform::ROT_270 | transform::FLIPPED_270 => {
            w
        }
        _ => 0,
    }
}

/// The `GS_FLIP_*` flags a draw of a frame with `transform` uses.
pub fn flip(transform: u32) -> u32 {
    match transform {
        transform::FLIPPED | transform::FLIPPED_180 => FLIP_U,
        transform::FLIPPED_90 | transform::FLIPPED_270 => FLIP_V,
        _ => 0,
    }
}

/// The rotation a draw applies for the transform of `view`. None for a
/// transform that is none of [`transform`].
pub fn rotation(view: &View) -> Rotation {
    let (w, h) = shown(view);
    let (degrees, offset_x, offset_y) = match view.transform {
        transform::ROT_90 | transform::FLIPPED_90 => (90, 0, h),
        transform::ROT_180 | transform::FLIPPED_180 => (180, w, h),
        transform::ROT_270 | transform::FLIPPED_270 => (270, w, 0),
        _ => (0, 0, 0),
    };
    Rotation {
        degrees,
        offset_x,
        offset_y,
    }
}

/// `SPA_VIDEO_COLOR_MATRIX_BT709` and `_BT601` (`spa/param/video/color.h`).
const MATRIX_BT709: u32 = 3;
const MATRIX_BT601: u32 = 4;
/// `SPA_VIDEO_COLOR_RANGE_0_255` and `_16_235`.
const RANGE_0_255: u32 = 1;
const RANGE_16_235: u32 = 2;
/// `VIDEO_CS_DEFAULT`, `_601` and `_709` (`media-io/video-io.h`).
const VIDEO_CS_DEFAULT: c_int = 0;
const VIDEO_CS_601: c_int = 1;
const VIDEO_CS_709: c_int = 2;
/// `VIDEO_RANGE_DEFAULT`, `_PARTIAL` and `_FULL`.
const VIDEO_RANGE_DEFAULT: c_int = 0;
const VIDEO_RANGE_PARTIAL: c_int = 1;
const VIDEO_RANGE_FULL: c_int = 2;

/// `enum video_colorspace` of an `enum spa_video_color_matrix`.
pub fn colorspace(matrix: u32) -> c_int {
    match matrix {
        MATRIX_BT601 => VIDEO_CS_601,
        MATRIX_BT709 => VIDEO_CS_709,
        _ => VIDEO_CS_DEFAULT,
    }
}

/// `enum video_range_type` of an `enum spa_video_color_range`.
pub fn range(range: u32) -> c_int {
    match range {
        RANGE_0_255 => VIDEO_RANGE_FULL,
        RANGE_16_235 => VIDEO_RANGE_PARTIAL,
        _ => VIDEO_RANGE_DEFAULT,
    }
}

/// `struct obs_pipewire_version`: a PipeWire version.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Version {
    pub major: c_int,
    pub minor: c_int,
    pub micro: c_int,
}

/// Reads `major.minor.micro` from the start of `text` as
/// `sscanf(text, "%d.%d.%d", ...)` does: each number after optional white
/// space and a sign, the rest ignored. True when it read all three. The
/// numbers it read before it stopped are in `version`, the others are kept.
pub fn parse_version(text: &[u8], version: &mut Version) -> bool {
    let mut rest = text;
    let fields = [&mut version.major, &mut version.minor, &mut version.micro];
    for (i, field) in fields.into_iter().enumerate() {
        if i > 0 {
            match rest.split_first() {
                Some((b'.', tail)) => rest = tail,
                _ => return false,
            }
        }
        match scan_int(rest) {
            Some((value, tail)) => {
                *field = value;
                rest = tail;
            }
            None => return false,
        }
    }
    true
}

/// One `%d` of `sscanf`: white space, an optional sign and at least one
/// digit, stored as glibc stores it, the low bits of a `long` that
/// saturates. The number and what follows it.
fn scan_int(text: &[u8]) -> Option<(c_int, &[u8])> {
    let start = text
        .iter()
        .position(|&b| !matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r'))
        .unwrap_or(text.len());
    let mut rest = &text[start..];
    let negative = match rest.first() {
        Some(b'-') => {
            rest = &rest[1..];
            true
        }
        Some(b'+') => {
            rest = &rest[1..];
            false
        }
        _ => false,
    };
    let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 {
        return None;
    }
    let mut value: i64 = 0;
    let mut saturated = false;
    for &digit in &rest[..digits] {
        let d = i64::from(digit - b'0');
        let next = value.checked_mul(10).and_then(|v| {
            if negative {
                v.checked_sub(d)
            } else {
                v.checked_add(d)
            }
        });
        match next {
            Some(v) => value = v,
            None => {
                saturated = true;
                break;
            }
        }
    }
    if saturated {
        value = if negative { i64::MIN } else { i64::MAX };
    }
    // The low 32 bits, as the C stores a long in an int.
    Some((value as i32, &rest[digits..]))
}

/// Whether `version` is `major.minor.micro` or newer.
pub fn version_at_least(version: &Version, major: c_int, minor: c_int, micro: c_int) -> bool {
    if version.major != major {
        return version.major > major;
    }
    if version.minor != minor {
        return version.minor > minor;
    }
    version.micro >= micro
}
