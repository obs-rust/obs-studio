//! Tier 1 for the cursor a PipeWire server sends with a frame: the cursor
//! meta and its bitmap are read only inside the meta that holds them, and
//! the rows of the bitmap at its stride.

use obs_linux_pipewire::cursor::{BITMAP_SIZE, CURSOR_SIZE, Cursor, pitch, read};

/// `SPA_VIDEO_FORMAT_RGBA`.
const RGBA: u32 = 11;

/// `CURSOR_META_SIZE(w, h)` of `pipewire.c.h`: the meta the capture asks for.
fn meta_size(w: usize, h: usize) -> usize {
    CURSOR_SIZE + BITMAP_SIZE + w * h * 4
}

/// The fields of a `struct spa_meta_cursor` and of the bitmap after it.
#[derive(Clone, Copy)]
struct Sent {
    id: u32,
    x: i32,
    y: i32,
    hotspot_x: i32,
    hotspot_y: i32,
    bitmap_offset: u32,
    format: u32,
    width: u32,
    height: u32,
    stride: i32,
    offset: u32,
}

/// A 32x32 RGBA cursor right after the cursor header, as GNOME and KDE send
/// it.
fn sent() -> Sent {
    Sent {
        id: 1,
        x: 100,
        y: -20,
        hotspot_x: 3,
        hotspot_y: 4,
        bitmap_offset: CURSOR_SIZE as u32,
        format: RGBA,
        width: 32,
        height: 32,
        stride: 32 * 4,
        offset: BITMAP_SIZE as u32,
    }
}

fn put(meta: &mut [u8], at: usize, value: u32) {
    if let Some(bytes) = meta.get_mut(at..at + 4) {
        bytes.copy_from_slice(&value.to_ne_bytes());
    }
}

/// A meta of `size` bytes holding `s`. Fields past the end are left out.
fn meta(size: usize, s: Sent) -> Vec<u8> {
    let mut meta = vec![0u8; size];
    put(&mut meta, 0, s.id);
    put(&mut meta, 8, s.x as u32);
    put(&mut meta, 12, s.y as u32);
    put(&mut meta, 16, s.hotspot_x as u32);
    put(&mut meta, 20, s.hotspot_y as u32);
    put(&mut meta, 24, s.bitmap_offset);
    if s.bitmap_offset == 0 {
        return meta;
    }
    let at = s.bitmap_offset as usize;
    put(&mut meta, at, s.format);
    put(&mut meta, at + 4, s.width);
    put(&mut meta, at + 8, s.height);
    put(&mut meta, at + 12, s.stride as u32);
    put(&mut meta, at + 16, s.offset);
    meta
}

/// The byte range the capture uploads for `cursor`, or `None` when it
/// uploads nothing.
fn uploaded(cursor: &Cursor, bpp: u32) -> Option<(usize, usize)> {
    let pitch = pitch(cursor, bpp) as usize;
    if pitch == 0 {
        return None;
    }
    let row = cursor.width as usize * bpp as usize;
    let start = cursor.data_offset as usize;
    Some((start, start + pitch * (cursor.height as usize - 1) + row))
}

#[test]
fn a_cursor_reads_its_position_hotspot_and_bitmap() {
    let size = meta_size(64, 64);
    let cursor = read(&meta(size, sent())).expect("a valid cursor");
    assert_eq!(
        cursor,
        Cursor {
            id: 1,
            x: 100,
            y: -20,
            hotspot_x: 3,
            hotspot_y: 4,
            has_bitmap: true,
            format: RGBA,
            width: 32,
            height: 32,
            stride: 128,
            data_offset: (CURSOR_SIZE + BITMAP_SIZE) as u32,
            data_room: (size - CURSOR_SIZE - BITMAP_SIZE) as u32,
        }
    );
    assert_eq!(pitch(&cursor, 4), 128);
    assert_eq!(
        uploaded(&cursor, 4),
        Some((
            CURSOR_SIZE + BITMAP_SIZE,
            CURSOR_SIZE + BITMAP_SIZE + 32 * 32 * 4
        ))
    );
}

#[test]
fn a_bitmap_that_fills_its_meta_exactly_is_read() {
    let size = meta_size(64, 64);
    let s = Sent {
        width: 64,
        height: 64,
        stride: 256,
        ..sent()
    };
    let cursor = read(&meta(size, s)).expect("a valid cursor");
    assert_eq!(
        uploaded(&cursor, 4),
        Some((CURSOR_SIZE + BITMAP_SIZE, size))
    );
}

/// #7694: the default meta is `CURSOR_META_SIZE(64, 64)`; the C uploaded a
/// 65x65 bitmap from it, 516 bytes past its end.
#[test]
fn a_bitmap_larger_than_its_meta_is_not_read() {
    let size = meta_size(64, 64);
    for (w, h) in [(65, 65), (64, 65), (65, 64), (1024, 1024), (u32::MAX, 2)] {
        let s = Sent {
            width: w,
            height: h,
            stride: (w as i32).wrapping_mul(4),
            ..sent()
        };
        let cursor = read(&meta(size, s)).expect("the cursor itself is valid");
        assert!(cursor.has_bitmap, "{w}x{h}: the old bitmap still goes");
        assert_eq!(pitch(&cursor, 4), 0, "{w}x{h}");
        assert_eq!(uploaded(&cursor, 4), None, "{w}x{h}");
    }
}

#[test]
fn a_bitmap_whose_rows_are_padded_past_its_meta_is_not_read() {
    let size = meta_size(32, 32);
    let s = Sent {
        stride: 32 * 4 + 4,
        ..sent()
    };
    let cursor = read(&meta(size, s)).expect("a valid cursor");
    assert_eq!(pitch(&cursor, 4), 0);
}

#[test]
fn the_rows_are_read_at_the_stride() {
    let s = Sent {
        width: 30,
        height: 32,
        stride: 32 * 4,
        ..sent()
    };
    let cursor = read(&meta(meta_size(64, 64), s)).expect("a valid cursor");
    assert_eq!(pitch(&cursor, 4), 128);
    // The last row needs only its own pixels, not the padding after them.
    let size = CURSOR_SIZE + BITMAP_SIZE + 31 * 128 + 30 * 4;
    let cursor = read(&meta(size, s)).expect("a valid cursor");
    assert_eq!(
        uploaded(&cursor, 4),
        Some((CURSOR_SIZE + BITMAP_SIZE, size))
    );
    let cursor = read(&meta(size - 1, s)).expect("a valid cursor");
    assert_eq!(pitch(&cursor, 4), 0);
}

/// The C read the rows packed whatever the stride said; a stride shorter
/// than a row, 0 or negative still gives packed rows.
#[test]
fn a_stride_shorter_than_a_row_reads_packed_rows() {
    for stride in [0, 4, 127, -128, i32::MIN] {
        let s = Sent { stride, ..sent() };
        let cursor = read(&meta(meta_size(64, 64), s)).expect("a valid cursor");
        assert_eq!(pitch(&cursor, 4), 128, "stride {stride}");
    }
}

#[test]
fn a_bitmap_header_outside_the_meta_is_not_read() {
    let size = meta_size(64, 64);
    for bitmap_offset in [
        (size - BITMAP_SIZE + 1) as u32,
        size as u32,
        u32::MAX - 3,
        u32::MAX,
    ] {
        let mut m = meta(size, sent());
        put(&mut m, 24, bitmap_offset);
        let cursor = read(&m).expect("the cursor itself is valid");
        assert!(cursor.has_bitmap, "offset {bitmap_offset}");
        assert_eq!(
            (cursor.width, cursor.height),
            (0, 0),
            "offset {bitmap_offset}"
        );
        assert_eq!(pitch(&cursor, 4), 0, "offset {bitmap_offset}");
    }
    // The last place a header fits.
    let s = Sent {
        bitmap_offset: (size - BITMAP_SIZE) as u32,
        width: 1,
        height: 1,
        stride: 4,
        offset: 0,
        ..sent()
    };
    let cursor = read(&meta(size, s)).expect("a valid cursor");
    assert_eq!(cursor.data_offset as usize, size - BITMAP_SIZE);
    assert_eq!(pitch(&cursor, 4), 4);
}

#[test]
fn pixels_that_start_outside_the_meta_are_not_read() {
    let size = meta_size(64, 64);
    for offset in [
        (size - CURSOR_SIZE) as u32,
        (size - CURSOR_SIZE - 3) as u32,
        u32::MAX - CURSOR_SIZE as u32 + 1,
        u32::MAX,
    ] {
        let s = Sent {
            width: 1,
            height: 1,
            offset,
            ..sent()
        };
        let cursor = read(&meta(size, s)).expect("the cursor itself is valid");
        assert_eq!(pitch(&cursor, 4), 0, "offset {offset}");
    }
}

#[test]
fn a_cursor_without_a_bitmap_keeps_the_one_shown() {
    let s = Sent {
        bitmap_offset: 0,
        ..sent()
    };
    let cursor = read(&meta(meta_size(64, 64), s)).expect("a valid cursor");
    assert!(!cursor.has_bitmap);
    assert_eq!((cursor.x, cursor.y), (100, -20));
    assert_eq!(pitch(&cursor, 4), 0);
    // A meta just big enough for the cursor header.
    let cursor = read(&meta(CURSOR_SIZE, s)).expect("a valid cursor");
    assert_eq!((cursor.hotspot_x, cursor.hotspot_y), (3, 4));
}

#[test]
fn an_empty_bitmap_replaces_the_one_shown_with_none() {
    for (w, h) in [(0, 32), (32, 0), (0, 0)] {
        let s = Sent {
            width: w,
            height: h,
            ..sent()
        };
        let cursor = read(&meta(meta_size(64, 64), s)).expect("a valid cursor");
        assert!(cursor.has_bitmap);
        assert_eq!(pitch(&cursor, 4), 0, "{w}x{h}");
    }
}

#[test]
fn no_cursor_without_an_id_or_in_a_meta_too_small_for_one() {
    let s = Sent { id: 0, ..sent() };
    assert_eq!(read(&meta(meta_size(64, 64), s)), None);
    assert_eq!(read(&meta(CURSOR_SIZE - 1, sent())), None);
    assert_eq!(read(&[]), None);
}

#[test]
fn a_format_without_a_size_uploads_nothing() {
    let cursor = read(&meta(meta_size(64, 64), sent())).expect("a valid cursor");
    assert_eq!(pitch(&cursor, 0), 0);
}

mod properties {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// Whatever the server sends, what is uploaded lies inside the meta.
        #[test]
        fn what_is_uploaded_lies_inside_the_meta(
            size in 0usize..20_000,
            id in any::<u32>(),
            bitmap_offset in prop_oneof![Just(CURSOR_SIZE as u32), 0u32..20_000, any::<u32>()],
            width in prop_oneof![0u32..80, any::<u32>()],
            height in prop_oneof![0u32..80, any::<u32>()],
            stride in prop_oneof![0i32..400, any::<i32>()],
            offset in prop_oneof![Just(BITMAP_SIZE as u32), 0u32..20_000, any::<u32>()],
            bpp in 0u32..9,
        ) {
            let s = Sent { id, bitmap_offset, width, height, stride, offset, ..sent() };
            let m = meta(size, s);
            if let Some(cursor) = read(&m) {
                prop_assert!(size >= CURSOR_SIZE && id != 0);
                if let Some((start, end)) = uploaded(&cursor, bpp) {
                    prop_assert!(start <= end && end <= size);
                    let p = pitch(&cursor, bpp) as u64;
                    prop_assert!(p >= u64::from(cursor.width) * u64::from(bpp));
                    prop_assert!(stride < 0 || p == (stride as u64).max(u64::from(cursor.width) * u64::from(bpp)));
                }
            } else {
                prop_assert!(size < CURSOR_SIZE || id == 0);
            }
        }
    }
}
