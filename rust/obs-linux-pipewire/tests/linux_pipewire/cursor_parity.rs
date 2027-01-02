//! Tier 3 for the cursor a PipeWire server sends: the Rust against the
//! original cursor block of `process_video_sync`
//! (`obs-c-oracle/legacy/linux-pipewire-cursor.h`).
//!
//! The original reads a bitmap that does not lie inside its meta, past the
//! end of it, so the oracle only gets cursors whose packed bitmap fits. It
//! also reads the rows packed whatever the stride says, so the oracle only
//! gets strides no longer than a row: those are the intentional differences
//! (`rust/README.md`), and `cursor.rs` covers them.

use std::sync::Mutex;

use obs_linux_pipewire::cursor::{BITMAP_SIZE, CURSOR_SIZE, pitch, read};
use proptest::prelude::*;

/// `struct oracle_pw_cursor_out`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Out {
    valid: bool,
    cleared: bool,
    created: bool,
    swapped: bool,
    format: u32,
    width: u32,
    height: u32,
    data_offset: u32,
    hotspot_x: i32,
    hotspot_y: i32,
    x: i32,
    y: i32,
}

unsafe extern "C" {
    fn oracle_pipewire_cursor(meta: *const u8, size: u32, visible: bool, out: *mut Out);
}

/// The oracle's texture stand-ins record into a global.
static ORACLE: Mutex<()> = Mutex::new(());

/// `SPA_VIDEO_FORMAT_*`.
const RGBX: u32 = 7;
const BGRX: u32 = 8;
const RGBA: u32 = 11;
const BGRA: u32 = 12;
const YUY2: u32 = 4;

/// `GS_RGBA`, `GS_BGRX` and `GS_BGRA` (`graphics/graphics.h`).
const GS_RGBA: u32 = 3;
const GS_BGRX: u32 = 4;
const GS_BGRA: u32 = 5;

/// The oracle's rows of formats.c.h: the texture format, whether red and
/// blue are swapped, and the bytes a pixel.
fn format(spa: u32) -> Option<(u32, bool, u32)> {
    match spa {
        BGRA => Some((GS_BGRA, false, 4)),
        RGBA => Some((GS_RGBA, false, 4)),
        BGRX => Some((GS_BGRX, false, 4)),
        RGBX => Some((GS_BGRX, true, 4)),
        _ => None,
    }
}

fn oracle(meta: &[u8], visible: bool) -> Out {
    let _guard = ORACLE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut out = Out::default();
    let size = u32::try_from(meta.len()).expect("a test meta fits in u32");
    // SAFETY: `meta` is `size` readable bytes, `out` a live value of the
    // layout the oracle uses. The callers only pass bitmaps that fit.
    unsafe { oracle_pipewire_cursor(meta.as_ptr(), size, visible, &mut out) };
    out
}

/// What pipewire.c.h does with the Rust, recorded as the oracle records the
/// original.
fn rust(meta: &[u8], visible: bool) -> Out {
    let cursor = read(meta);
    let mut out = Out {
        valid: cursor.is_some(),
        hotspot_x: -7,
        hotspot_y: -7,
        x: -7,
        y: -7,
        ..Out::default()
    };
    let Some(cursor) = cursor.filter(|_| visible) else {
        return out;
    };
    out.cleared = cursor.has_bitmap;
    if let Some((gs, swap, bpp)) = format(cursor.format)
        && pitch(&cursor, bpp) != 0
    {
        out.created = true;
        out.swapped = swap;
        out.format = gs;
        out.width = cursor.width;
        out.height = cursor.height;
        out.data_offset = cursor.data_offset;
        out.hotspot_x = cursor.hotspot_x;
        out.hotspot_y = cursor.hotspot_y;
    }
    out.x = cursor.x;
    out.y = cursor.y;
    out
}

fn put(meta: &mut [u8], at: usize, value: u32) {
    if let Some(bytes) = meta.get_mut(at..at + 4) {
        bytes.copy_from_slice(&value.to_ne_bytes());
    }
}

fn meta(
    size: usize,
    id: u32,
    position: (i32, i32),
    hotspot: (i32, i32),
    bitmap_offset: u32,
    bitmap: (u32, u32, u32, i32, u32),
) -> Vec<u8> {
    let mut meta = vec![0u8; size];
    put(&mut meta, 0, id);
    put(&mut meta, 8, position.0 as u32);
    put(&mut meta, 12, position.1 as u32);
    put(&mut meta, 16, hotspot.0 as u32);
    put(&mut meta, 20, hotspot.1 as u32);
    put(&mut meta, 24, bitmap_offset);
    let (format, width, height, stride, offset) = bitmap;
    if bitmap_offset == 0 {
        return meta;
    }
    let at = bitmap_offset as usize;
    put(&mut meta, at, format);
    put(&mut meta, at + 4, width);
    put(&mut meta, at + 8, height);
    put(&mut meta, at + 12, stride as u32);
    put(&mut meta, at + 16, offset);
    meta
}

/// Whether the original reads only inside `meta`: the meta holds a cursor
/// header, and a bitmap it uploads lies inside.
fn original_stays_inside(meta: &[u8]) -> bool {
    let word = |at: usize| {
        meta.get(at..at + 4)
            .map(|b| u32::from_ne_bytes([b[0], b[1], b[2], b[3]]))
    };
    if meta.len() < CURSOR_SIZE || word(0) == Some(0) {
        return true;
    }
    let bitmap_offset = word(24).unwrap_or(0) as usize;
    if bitmap_offset == 0 {
        return true;
    }
    if bitmap_offset + BITMAP_SIZE > meta.len() {
        return false;
    }
    let (Some(format), Some(width), Some(height), Some(offset)) = (
        word(bitmap_offset),
        word(bitmap_offset + 4),
        word(bitmap_offset + 8),
        word(bitmap_offset + 16),
    ) else {
        return false;
    };
    let Some((_, _, bpp)) = format_if_uploaded(format, width, height) else {
        return true;
    };
    let end = bitmap_offset as u64
        + u64::from(offset)
        + u64::from(width) * u64::from(height) * u64::from(bpp);
    end <= meta.len() as u64
}

fn format_if_uploaded(spa: u32, width: u32, height: u32) -> Option<(u32, bool, u32)> {
    if width == 0 || height == 0 {
        return None;
    }
    format(spa)
}

fn same(meta: &[u8]) {
    for visible in [true, false] {
        assert_eq!(
            rust(meta, visible),
            oracle(meta, visible),
            "visible {visible}"
        );
    }
}

#[test]
fn a_cursor_as_compositors_send_it() {
    for format in [RGBA, BGRA, RGBX, BGRX, YUY2, 0, 99] {
        let m = meta(
            CURSOR_SIZE + BITMAP_SIZE + 64 * 64 * 4,
            1,
            (100, -20),
            (3, 4),
            CURSOR_SIZE as u32,
            (format, 32, 32, 128, BITMAP_SIZE as u32),
        );
        same(&m);
    }
}

#[test]
fn a_bitmap_that_fills_its_meta() {
    let size = CURSOR_SIZE + BITMAP_SIZE + 64 * 64 * 4;
    let m = meta(
        size,
        7,
        (0, 0),
        (63, 63),
        CURSOR_SIZE as u32,
        (RGBA, 64, 64, 256, BITMAP_SIZE as u32),
    );
    same(&m);
}

#[test]
fn no_bitmap_an_empty_bitmap_no_id_and_no_room() {
    let size = CURSOR_SIZE + BITMAP_SIZE + 16;
    let bitmap = (RGBA, 2, 2, 8, BITMAP_SIZE as u32);
    same(&meta(size, 1, (5, 6), (1, 1), 0, bitmap));
    same(&meta(
        size,
        1,
        (5, 6),
        (1, 1),
        CURSOR_SIZE as u32,
        (RGBA, 0, 2, 8, 20),
    ));
    same(&meta(
        size,
        1,
        (5, 6),
        (1, 1),
        CURSOR_SIZE as u32,
        (RGBA, 2, 0, 8, 20),
    ));
    same(&meta(size, 0, (5, 6), (1, 1), CURSOR_SIZE as u32, bitmap));
    same(&meta(CURSOR_SIZE, 1, (5, 6), (1, 1), 0, bitmap));
    same(&meta(CURSOR_SIZE - 1, 1, (5, 6), (1, 1), 0, bitmap));
    same(&[]);
}

proptest! {
    #[test]
    fn any_cursor_whose_bitmap_fits(
        size in 0usize..6_000,
        id in prop_oneof![Just(0u32), any::<u32>()],
        position in any::<(i32, i32)>(),
        hotspot in any::<(i32, i32)>(),
        bitmap_offset in prop_oneof![Just(0u32), Just(CURSOR_SIZE as u32), 1u32..6_000],
        format in prop_oneof![Just(RGBA), Just(BGRA), Just(RGBX), Just(BGRX), Just(YUY2), any::<u32>()],
        width in 0u32..40,
        height in 0u32..40,
        offset in prop_oneof![Just(BITMAP_SIZE as u32), 0u32..6_000],
        stride_short in 0i32..=1,
    ) {
        // A stride no longer than a packed row: what the original reads.
        let row = (width * 4) as i32;
        let stride = if stride_short == 0 { row } else { row / 2 };
        let m = meta(size, id, position, hotspot, bitmap_offset, (format, width, height, stride, offset));
        prop_assume!(original_stays_inside(&m));
        for visible in [true, false] {
            prop_assert_eq!(rust(&m, visible), oracle(&m, visible));
        }
    }
}
