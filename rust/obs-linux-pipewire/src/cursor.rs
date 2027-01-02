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

/// The cursor in `meta`, the bytes of a `SPA_META_Cursor` meta. `None` when
/// the meta is too small for one or its `id` is 0 (`spa_meta_cursor_is_valid`).
pub fn read(meta: &[u8]) -> Option<Cursor> {
    let _ = meta;
    todo!()
}

/// The bytes from one row of the bitmap to the next, with `bpp` bytes a
/// pixel: its stride, and never less than a row without padding (the C read
/// the rows packed whatever the stride said). 0 when there is no bitmap or
/// its rows do not all lie inside the meta.
pub fn pitch(cursor: &Cursor, bpp: u32) -> u32 {
    let _ = (cursor, bpp);
    todo!()
}
