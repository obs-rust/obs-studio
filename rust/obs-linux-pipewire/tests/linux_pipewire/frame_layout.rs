//! Tier 1 for the frame layout, starting with what a server should not send.

use obs_linux_pipewire::ffi::obs_pipewire_frame_layout;
use obs_linux_pipewire::frame_layout::{
    Block, Frame, Plane, VIDEO_FORMAT_I420, VIDEO_FORMAT_NV12, VIDEO_FORMAT_YUY2, layout,
};

/// 6x4 pixels of 4 bytes.
const RGB: Frame = Frame {
    width: 6,
    height: 4,
    format: 9,
    bpp: 4,
    v_before_u: false,
};
const NV12: Frame = Frame {
    format: VIDEO_FORMAT_NV12,
    ..RGB
};
const I420: Frame = Frame {
    format: VIDEO_FORMAT_I420,
    ..RGB
};

/// A mapped block that is full.
fn block(size: u32, stride: i32) -> Block {
    Block {
        maxsize: size,
        offset: 0,
        size,
        stride,
        has_data: true,
        has_chunk: true,
    }
}

fn plane(block: u32, offset: u32, linesize: u32) -> Plane {
    Plane {
        block,
        offset,
        linesize,
    }
}

const NONE: Plane = Plane {
    block: 0,
    offset: 0,
    linesize: 0,
};

#[test]
fn a_chunk_past_its_block_is_refused() {
    let good = block(96, 24);
    assert_eq!(layout(&RGB, &[good]), Some([plane(0, 0, 24), NONE, NONE]));
    for bad in [
        Block {
            maxsize: 95,
            ..good
        },
        Block { offset: 1, ..good },
        // The sum is 95 in 32 bits.
        Block {
            offset: u32::MAX,
            ..good
        },
        Block {
            size: u32::MAX,
            ..good
        },
    ] {
        assert_eq!(layout(&RGB, &[bad]), None, "{bad:?}");
    }
}

#[test]
fn a_chunk_too_small_for_the_rows_is_refused() {
    assert_eq!(layout(&RGB, &[block(95, 24)]), None);
    assert_eq!(layout(&RGB, &[block(0, 24)]), None);
    // Four rows of the largest stride do not fit in 32 bits.
    assert_eq!(layout(&RGB, &[block(u32::MAX, i32::MAX)]), None);
}

#[test]
fn a_stride_smaller_than_a_row_is_refused() {
    assert_eq!(layout(&RGB, &[block(96, 23)]), None);
    assert_eq!(layout(&RGB, &[block(96, 1)]), None);
}

/// Without a usable stride, rows are rounded up to 4 bytes.
#[test]
fn a_missing_or_negative_stride_is_derived() {
    let odd = Frame {
        width: 5,
        bpp: 1,
        ..RGB
    };
    for stride in [0, -1, i32::MIN] {
        assert_eq!(
            layout(&odd, &[block(32, stride)]),
            Some([plane(0, 0, 8), NONE, NONE])
        );
        assert_eq!(layout(&odd, &[block(31, stride)]), None);
    }
}

#[test]
fn missing_blocks_memory_and_chunks_are_refused() {
    assert_eq!(layout(&RGB, &[]), None);
    let good = block(96, 24);
    let unmapped = Block {
        has_data: false,
        ..good
    };
    let bare = Block {
        has_chunk: false,
        ..good
    };
    assert_eq!(layout(&RGB, &[unmapped]), None);
    assert_eq!(layout(&RGB, &[bare]), None);
    let luma = block(24, 6);
    assert_eq!(
        layout(
            &NV12,
            &[
                luma,
                Block {
                    has_chunk: false,
                    ..luma
                }
            ]
        ),
        None
    );
    // Three planes in two blocks: neither packed nor one block each.
    assert_eq!(layout(&I420, &[luma, luma]), None);
}

#[test]
fn sizes_that_overflow_are_refused() {
    let huge = Frame {
        width: u32::MAX,
        height: u32::MAX,
        ..RGB
    };
    for format in [9, VIDEO_FORMAT_NV12, VIDEO_FORMAT_I420, VIDEO_FORMAT_YUY2] {
        let frame = Frame { format, ..huge };
        assert_eq!(layout(&frame, &[block(u32::MAX, 0)]), None);
        assert_eq!(layout(&frame, &[block(u32::MAX, i32::MAX); 3]), None);
    }
}

#[test]
fn nv12_has_its_chroma_after_the_luma_or_in_a_second_block() {
    assert_eq!(
        layout(&NV12, &[block(48, 8)]),
        Some([plane(0, 0, 8), plane(0, 32, 8), NONE])
    );
    assert_eq!(layout(&NV12, &[block(47, 8)]), None);
    assert_eq!(
        layout(&NV12, &[block(32, 8), block(20, 10)]),
        Some([plane(0, 0, 8), plane(1, 0, 10), NONE])
    );
}

/// At an odd width a tightly packed chroma row has (width + 1) / 2 bytes.
#[test]
fn i420_rounds_its_chroma_up() {
    let odd = Frame {
        width: 5,
        height: 3,
        ..I420
    };
    let packed = [block(15 + 6 + 6, 5)];
    assert_eq!(
        layout(&odd, &packed),
        Some([plane(0, 0, 5), plane(0, 15, 3), plane(0, 21, 3)])
    );
    let yv12 = Frame {
        v_before_u: true,
        ..odd
    };
    assert_eq!(
        layout(&yv12, &packed),
        Some([plane(0, 0, 5), plane(0, 21, 3), plane(0, 15, 3)])
    );
}

#[test]
fn the_chunk_offset_counts_from_the_block() {
    let shifted = Block {
        maxsize: 100,
        offset: 40,
        ..block(48, 8)
    };
    assert_eq!(
        layout(&NV12, &[shifted]),
        Some([plane(0, 40, 8), plane(0, 72, 8), NONE])
    );
}

#[test]
fn yuy2_rows_hold_whole_pixel_pairs() {
    let odd = Frame {
        width: 5,
        format: VIDEO_FORMAT_YUY2,
        ..RGB
    };
    assert_eq!(
        layout(&odd, &[block(48, 12)]),
        Some([plane(0, 0, 12), NONE, NONE])
    );
    assert_eq!(layout(&odd, &[block(44, 11)]), None);
}

#[test]
fn a_refused_buffer_leaves_the_planes_alone() {
    let before = [plane(7, 7, 7); 3];
    let mut planes = before;
    let bad = [block(95, 24)];
    // SAFETY: every pointer is NULL or valid for what the call does with it.
    unsafe {
        assert!(!obs_pipewire_frame_layout(
            &RGB,
            bad.as_ptr(),
            1,
            &mut planes
        ));
        assert!(!obs_pipewire_frame_layout(
            core::ptr::null(),
            bad.as_ptr(),
            1,
            &mut planes
        ));
        assert!(!obs_pipewire_frame_layout(
            &RGB,
            core::ptr::null(),
            1,
            &mut planes
        ));
        assert!(!obs_pipewire_frame_layout(
            &RGB,
            bad.as_ptr(),
            1,
            core::ptr::null_mut()
        ));
        assert_eq!(planes, before);
        assert!(obs_pipewire_frame_layout(
            &RGB,
            [block(96, 24)].as_ptr(),
            1,
            &mut planes
        ));
    }
    assert_eq!(planes, [plane(0, 0, 24), NONE, NONE]);
}
