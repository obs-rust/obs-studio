//! The C ABI the `obs-ffmpeg-mux` helper calls in the hybrid build
//! (`plugins/obs-ffmpeg/ffmpeg-mux/mux-protocol.h`).

use core::ffi::{c_int, c_void};

use crate::message::{PacketInfo, ProtocolError};
use crate::reader;

/// `OBS_MUX_READ_ERROR`: the message is damaged or cut off.
pub const READ_ERROR: c_int = -1;
/// `OBS_MUX_READ_END`: the pipe ended between two messages.
pub const READ_END: c_int = 0;
/// `OBS_MUX_READ_OK`: `*info` holds a checked header.
pub const READ_OK: c_int = 1;

/// `struct ffm_packet_info`. Only ever written, from checked values, so the
/// `bool` and the enum (as its `u32`) are always valid for the C side.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FfmPacketInfo {
    pub pts: i64,
    pub dts: i64,
    pub size: u32,
    pub index: u32,
    pub kind: u32,
    pub keyframe: bool,
}

impl From<PacketInfo> for FfmPacketInfo {
    fn from(info: PacketInfo) -> Self {
        Self {
            pts: info.pts,
            dts: info.dts,
            size: info.size,
            index: info.index,
            kind: info.kind.to_wire(),
            keyframe: info.keyframe,
        }
    }
}

/// `obs_mux_read_t`: reads up to `size` bytes into `data` and returns how many
/// it read, 0 at the end or on an error, as `fread(data, 1, size, stdin)`.
pub type ReadFn =
    unsafe extern "C" fn(opaque: *mut c_void, data: *mut c_void, size: usize) -> usize;

/// Reads one header with `check` and stores it in `*info` when it is valid.
///
/// # Safety
///
/// `read` accepts `opaque` and any writable buffer; `info` is NULL or writable.
unsafe fn read_info(
    read: Option<ReadFn>,
    opaque: *mut c_void,
    info: *mut FfmPacketInfo,
    check: impl FnOnce(&mut dyn FnMut(&mut [u8]) -> usize) -> Result<Option<PacketInfo>, ProtocolError>,
) -> c_int {
    let Some(read) = read else { return READ_ERROR };
    if info.is_null() {
        return READ_ERROR;
    }
    let mut source = |buffer: &mut [u8]| {
        // SAFETY: `buffer` is writable for its length; the caller vouches for
        // `read` and `opaque`.
        unsafe { read(opaque, buffer.as_mut_ptr().cast(), buffer.len()) }
    };
    match check(&mut source) {
        Ok(Some(message)) => {
            // SAFETY: `info` is not NULL and the caller guarantees it is
            // writable and aligned.
            unsafe { info.write(message.into()) };
            READ_OK
        }
        Ok(None) => READ_END,
        Err(_) => READ_ERROR,
    }
}

/// Read the header of the next codec extradata message (`tracks` audio
/// tracks). `*info` is written only on `READ_OK`.
///
/// # Safety
///
/// `read` is NULL or a function that writes at most `size` bytes to `data`,
/// and accepts `opaque`; `info` is NULL or points to a writable
/// `struct ffm_packet_info`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_mux_read_header(
    read: Option<ReadFn>,
    opaque: *mut c_void,
    tracks: u32,
    info: *mut FfmPacketInfo,
) -> c_int {
    // SAFETY: the caller's guarantees, passed on.
    unsafe {
        read_info(read, opaque, info, |source| {
            reader::read_header(source, tracks)
        })
    }
}

/// Read the header of the next packet or file change. `*info` is written only
/// on `READ_OK`.
///
/// # Safety
///
/// As [`obs_mux_read_header`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_mux_read_packet(
    read: Option<ReadFn>,
    opaque: *mut c_void,
    info: *mut FfmPacketInfo,
) -> c_int {
    // SAFETY: the caller's guarantees, passed on.
    unsafe { read_info(read, opaque, info, |source| reader::read_packet(source)) }
}

/// Read a message's `size` bytes of payload into `data`, which holds
/// `capacity` bytes and may be uninitialized. False, with nothing read, when
/// the payload does not fit; false when the pipe ends before all of it came.
///
/// # Safety
///
/// `read` and `opaque` are as in [`obs_mux_read_header`]; `data` is writable
/// for `capacity` bytes (it may be NULL when `size` is 0).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_mux_read_payload(
    read: Option<ReadFn>,
    opaque: *mut c_void,
    data: *mut c_void,
    capacity: usize,
    size: u32,
) -> bool {
    let Some(read) = read else { return false };
    let size = size as usize;
    if size > capacity || (data.is_null() && size > 0) {
        return false;
    }
    let data = data.cast::<u8>();
    reader::fill(size, |at, left| {
        // SAFETY: `fill` keeps `at + left == size`, and `size <= capacity`,
        // so the callback writes inside the caller's buffer.
        unsafe { read(opaque, data.add(at).cast(), left) }
    }) == reader::Fill::Full
}
