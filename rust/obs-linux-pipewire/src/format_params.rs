//! The formats a PipeWire video stream offers when it connects and when it
//! renegotiates (`pipewire.c.h`): which `SPA_PARAM_EnumFormat` params it
//! builds, in which order, the size and framerate ranges each one carries,
//! and the bytes their pods take.
//!
//! The pods themselves are written in C with PipeWire's pod builder, into a
//! buffer of [`Param`] sizes summed, so a format with many DMA-BUF modifiers
//! never runs out of room.

use crate::video_view::{Version, version_at_least};

/// `struct spa_fraction`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fraction {
    pub num: u32,
    pub denom: u32,
}

/// `struct spa_rectangle`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rectangle {
    pub width: u32,
    pub height: u32,
}

/// What a stream asks for: the framerate and the resolution it was
/// connected with, when it was (a camera's setting), and otherwise the
/// frame rate and output size of OBS's video.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Request {
    pub framerate_set: bool,
    pub framerate: Fraction,
    pub resolution_set: bool,
    pub resolution: Rectangle,
    /// `obs_video_info.fps_num` and `fps_den`.
    pub video_fps: Fraction,
    /// `obs_video_info.output_width` and `output_height`.
    pub video_output: Rectangle,
}

/// The ranges a format param offers: the preferred value, the least and the
/// most.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ranges {
    pub size: [Rectangle; 3],
    pub framerate: [Fraction; 3],
}

/// One format param: the format at `format` in the stream's list, with the
/// format's DMA-BUF modifiers or without any (shared memory).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Param {
    pub format: u32,
    pub modifiers: bool,
}

/// The largest size a stream offers when none was asked for.
pub const MAX_SIZE: Rectangle = Rectangle {
    width: 8192,
    height: 4320,
};

/// The highest framerate a stream offers when none was asked for.
pub const MAX_FRAMERATE: Fraction = Fraction { num: 360, denom: 1 };

/// The ranges every format param of a stream offers: exactly the framerate
/// and the resolution it was connected with, or any from 0 to
/// [`MAX_FRAMERATE`] and 1x1 to [`MAX_SIZE`], preferring OBS's own.
#[must_use]
pub fn ranges(request: &Request) -> Ranges {
    let _ = request;
    todo!()
}

/// The params a stream offers for formats with `modifier_counts[i]`
/// modifiers each: first each format that has modifiers, with them, when
/// the server is 0.3.33 or newer; then every format without modifiers.
#[must_use]
pub fn params(modifier_counts: &[usize], server: &Version) -> Vec<Param> {
    let _ = (modifier_counts, server, version_at_least);
    todo!()
}

/// The bytes the pod of a format param with `modifiers` modifiers takes:
/// its object and the media type, subtype, format, size and framerate
/// props, and for any modifiers the modifier prop, a choice of the
/// preferred one and then all of them.
#[must_use]
pub fn pod_size(modifiers: usize) -> usize {
    let _ = modifiers;
    todo!()
}
