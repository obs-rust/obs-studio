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

/// `struct plane_shape`: a plane as the format has it, in the order the server
/// sends them.
#[derive(Clone, Copy)]
struct Shape {
    /// The bytes of pixel data in one row.
    row_bytes: u64,
    rows: u32,
    /// What divides the first plane's stride, for a plane that has none of its
    /// own.
    stride_div: u64,
    /// The plane of the frame it becomes.
    frame_plane: usize,
}

/// `get_plane_shapes`.
fn shapes(frame: &Frame) -> ([Shape; MAX_PLANES], usize) {
    let width = u64::from(frame.width);
    let even_width = (width + 1) & !1;
    // The C's 32 bit sum: 0 rows for the largest height.
    let half_height = frame.height.wrapping_add(1) / 2;
    let first = |row_bytes| Shape {
        row_bytes,
        rows: frame.height,
        stride_div: 1,
        frame_plane: 0,
    };
    let chroma = |row_bytes, stride_div, frame_plane| Shape {
        row_bytes,
        rows: half_height,
        stride_div,
        frame_plane,
    };
    match frame.format {
        // Luma, then interleaved chroma, each row as wide as a luma row.
        VIDEO_FORMAT_NV12 => {
            let uv = chroma(even_width, 1, 1);
            ([first(width), uv, uv], 2)
        }
        // Luma, then U and V (V and U for YV12), half as wide, with half the
        // luma stride rounded up.
        VIDEO_FORMAT_I420 => {
            let (second, third) = if frame.v_before_u { (2, 1) } else { (1, 2) };
            let planes = [
                first(width),
                chroma(even_width / 2, 2, second),
                chroma(even_width / 2, 2, third),
            ];
            (planes, 3)
        }
        VIDEO_FORMAT_YUY2 => ([first(even_width * 2); MAX_PLANES], 1),
        _ => ([first(width * u64::from(frame.bpp)); MAX_PLANES], 1),
    }
}

/// `place_plane`: the plane at `pos` bytes into the valid data of a block, if
/// all its rows are in there.
fn place(index: usize, block: &Block, pos: u64, stride: u64, shape: &Shape) -> Option<Plane> {
    if !block.has_data || !block.has_chunk || stride < shape.row_bytes {
        return None;
    }
    let linesize = u32::try_from(stride).ok()?;
    if u64::from(block.offset) + u64::from(block.size) > u64::from(block.maxsize) {
        return None;
    }
    // libobs reads up to stride * rows. Two 32 bit factors fit in 64 bits, and
    // `pos` is inside the chunk or this is the first plane.
    let end = pos.checked_add(stride * u64::from(shape.rows))?;
    if end > u64::from(block.size) {
        return None;
    }
    Some(Plane {
        block: u32::try_from(index).ok()?,
        offset: u32::try_from(u64::from(block.offset) + pos).ok()?,
        linesize,
    })
}

/// The planes of `frame` in `blocks`, in the order of the frame, or `None` for
/// a buffer that cannot be used. Planes the format does not have are 0.
pub fn layout(frame: &Frame, blocks: &[Block]) -> Option<[Plane; MAX_PLANES]> {
    let (shapes, count) = shapes(frame);
    let shapes = &shapes[..count];
    let first = blocks.first().filter(|block| block.has_chunk)?;
    // The chunk's stride if the server set one, else `fallback`.
    let stride_of = |block: &Block, fallback| match u64::try_from(block.stride) {
        Ok(stride) if stride > 0 => stride,
        _ => fallback,
    };
    let stride = stride_of(first, shapes[0].row_bytes.next_multiple_of(4));
    let derived = |shape: &Shape| stride.div_ceil(shape.stride_div);

    let mut planes = [Plane::default(); MAX_PLANES];
    if blocks.len() >= count {
        // One block per plane.
        for (index, (shape, block)) in shapes.iter().zip(blocks).enumerate() {
            let stride = stride_of(block, derived(shape));
            planes[shape.frame_plane] = place(index, block, 0, stride, shape)?;
        }
    } else if let [block] = blocks {
        // All planes in one block, one after the other.
        let mut pos = 0;
        for shape in shapes {
            let stride = derived(shape);
            planes[shape.frame_plane] = place(0, block, pos, stride, shape)?;
            pos += stride * u64::from(shape.rows);
        }
    } else {
        return None;
    }
    Some(planes)
}
