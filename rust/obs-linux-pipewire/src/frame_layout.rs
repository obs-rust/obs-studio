//! The planes of a mapped PipeWire buffer (`frame-layout.c.h`).
//!
//! The sizes, offsets and strides come from another process, so each plane is
//! checked against its chunk and each chunk against its block. This module
//! gives positions, not pointers: the C adds them to the block's address.

/// `MAX_PLANES`: the planes of I420, the most any supported format has.
pub const MAX_PLANES: usize = 3;

/// `VIDEO_FORMAT_I420` of `enum video_format`.
pub const VIDEO_FORMAT_I420: i32 = 1;
/// `VIDEO_FORMAT_NV12`.
pub const VIDEO_FORMAT_NV12: i32 = 2;
/// `VIDEO_FORMAT_YUY2`.
pub const VIDEO_FORMAT_YUY2: i32 = 4;

/// `struct obs_pipewire_frame`: the frame to lay out.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    /// `enum video_format`.
    pub format: i32,
    /// Bytes per pixel, for a format with one plane.
    pub bpp: u32,
    /// YV12, which is I420 with the chroma planes swapped.
    pub v_before_u: bool,
}

/// `struct obs_pipewire_block`: what the server says about one block of
/// memory (`struct spa_data` and its chunk).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Block {
    pub maxsize: u32,
    pub offset: u32,
    pub size: u32,
    pub stride: i32,
    /// The block is mapped.
    pub has_data: bool,
    /// The block has a chunk; without one, `offset`, `size` and `stride` mean
    /// nothing.
    pub has_chunk: bool,
}

/// `struct obs_pipewire_plane`: where a plane of the frame is.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Plane {
    pub block: u32,
    /// From the start of the block.
    pub offset: u32,
    pub linesize: u32,
}

/// The planes of `frame` in `blocks`, in the order of the frame, or `None` for
/// a buffer that cannot be used. Planes the format does not have are 0.
pub fn layout(frame: &Frame, blocks: &[Block]) -> Option<[Plane; MAX_PLANES]> {
    let _ = (frame, blocks);
    todo!("port obs_pw_frame_layout (#7694)")
}
