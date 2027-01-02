//! The cursor a PipeWire server sends with a video frame (`pipewire.c.h`):
//! `struct spa_meta_cursor` and the `struct spa_meta_bitmap` it points to,
//! read from the meta that holds them.
//!
//! Every offset and size in them comes from the server, another process. A
//! bitmap that does not lie inside its meta is not read: the capture used to
//! upload `width * height * 4` bytes from wherever the offsets pointed, past
//! the end of the meta for any bitmap larger than the meta it was given
//! (#7694). The format lookup and the textures stay C.

/// `sizeof(struct spa_meta_cursor)`: `id`, `flags`, `position`, `hotspot`
/// and `bitmap_offset`, each 4 bytes (`spa/buffer/meta.h`).
pub const CURSOR_SIZE: usize = 28;
/// `sizeof(struct spa_meta_bitmap)`: `format`, `size`, `stride` and `offset`.
pub const BITMAP_SIZE: usize = 20;

/// `struct obs_pipewire_cursor`: what a cursor meta says.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cursor {
    pub id: u32,
    pub x: i32,
    pub y: i32,
    pub hotspot_x: i32,
    pub hotspot_y: i32,
    /// The meta points to a bitmap (`bitmap_offset` is not 0), so the one
    /// shown so far goes. The fields below are 0 when there is none, or
    /// when it has no pixels or does not lie inside the meta.
    pub has_bitmap: bool,
    /// An `enum spa_video_format`, or anything else a server sends.
    pub format: u32,
    pub width: u32,
    pub height: u32,
    pub stride: i32,
    /// Where the pixels start, in bytes from the start of the meta.
    pub data_offset: u32,
    /// The bytes of the meta from `data_offset` on.
    pub data_room: u32,
}

fn u32_at(meta: &[u8], at: usize) -> Option<u32> {
    let bytes = meta.get(at..at.checked_add(4)?)?;
    Some(u32::from_ne_bytes(bytes.try_into().ok()?))
}

fn i32_at(meta: &[u8], at: usize) -> Option<i32> {
    u32_at(meta, at).map(|value| i32::from_ne_bytes(value.to_ne_bytes()))
}

/// The bitmap at `bitmap_offset`: its header and the start of its pixels
/// inside the meta, and at least one pixel.
fn bitmap(meta: &[u8], bitmap_offset: u32) -> Option<Cursor> {
    let at = usize::try_from(bitmap_offset).ok()?;
    if meta.len().checked_sub(at)? < BITMAP_SIZE {
        return None;
    }
    let format = u32_at(meta, at)?;
    let width = u32_at(meta, at + 4)?;
    let height = u32_at(meta, at + 8)?;
    let stride = i32_at(meta, at + 12)?;
    let offset = u32_at(meta, at + 16)?;
    if width == 0 || height == 0 {
        return None;
    }
    let data_offset = bitmap_offset.checked_add(offset)?;
    let data_room = u32::try_from(meta.len()).ok()?.checked_sub(data_offset)?;
    Some(Cursor {
        format,
        width,
        height,
        stride,
        data_offset,
        data_room,
        ..Cursor::default()
    })
}

/// The cursor in `meta`, the bytes of a `SPA_META_Cursor` meta. `None` when
/// the meta is too small for one or its `id` is 0 (`spa_meta_cursor_is_valid`).
pub fn read(meta: &[u8]) -> Option<Cursor> {
    if meta.len() < CURSOR_SIZE {
        return None;
    }
    let id = u32_at(meta, 0)?;
    if id == 0 {
        return None;
    }
    let cursor = Cursor {
        id,
        x: i32_at(meta, 8)?,
        y: i32_at(meta, 12)?,
        hotspot_x: i32_at(meta, 16)?,
        hotspot_y: i32_at(meta, 20)?,
        ..Cursor::default()
    };
    let bitmap_offset = u32_at(meta, 24)?;
    if bitmap_offset == 0 {
        return Some(cursor);
    }
    let pixels = bitmap(meta, bitmap_offset).unwrap_or_default();
    Some(Cursor {
        has_bitmap: true,
        format: pixels.format,
        width: pixels.width,
        height: pixels.height,
        stride: pixels.stride,
        data_offset: pixels.data_offset,
        data_room: pixels.data_room,
        ..cursor
    })
}

/// The bytes from one row of the bitmap to the next, with `bpp` bytes a
/// pixel: its stride, and never less than a row without padding (the C read
/// the rows packed whatever the stride said). 0 when there is no bitmap or
/// its rows do not all lie inside the meta.
pub fn pitch(cursor: &Cursor, bpp: u32) -> u32 {
    if cursor.width == 0 || cursor.height == 0 || bpp == 0 {
        return 0;
    }
    let row = u64::from(cursor.width) * u64::from(bpp);
    let pitch = u64::try_from(cursor.stride).unwrap_or(0).max(row);
    let Some(need) = pitch
        .checked_mul(u64::from(cursor.height - 1))
        .and_then(|rows| rows.checked_add(row))
    else {
        return 0;
    };
    if need > u64::from(cursor.data_room) {
        return 0;
    }
    u32::try_from(pitch).unwrap_or(0)
}
