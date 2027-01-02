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

/// Whether the crop region leaves out part of the frame.
pub fn has_crop(view: &View) -> bool {
    todo!("{view:?}")
}

/// The width a source reports: of the crop region or the frame, turned with
/// the transform. 0 for a transform that is none of [`transform`].
pub fn width(view: &View) -> u32 {
    todo!("{view:?}")
}

/// The height a source reports, as [`width`].
pub fn height(view: &View) -> u32 {
    todo!("{view:?}")
}

/// The `GS_FLIP_*` flags a draw of a frame with `transform` uses.
pub fn flip(transform: u32) -> u32 {
    todo!("{transform}")
}

/// The rotation a draw applies for the transform of `view`. None for a
/// transform that is none of [`transform`].
pub fn rotation(view: &View) -> Rotation {
    todo!("{view:?}")
}

/// `enum video_colorspace` of an `enum spa_video_color_matrix`.
pub fn colorspace(matrix: u32) -> c_int {
    todo!("{matrix}")
}

/// `enum video_range_type` of an `enum spa_video_color_range`.
pub fn range(range: u32) -> c_int {
    todo!("{range}")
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
    todo!("{text:?} {version:?}")
}

/// Whether `version` is `major.minor.micro` or newer.
pub fn version_at_least(version: &Version, major: c_int, minor: c_int, micro: c_int) -> bool {
    todo!("{version:?} {major} {minor} {micro}")
}
