//! The C ABI of `plugins/obs-outputs/outputs-mux.h` for the packet queues of an
//! MP4 file, which `mp4-mux.c.h` calls in the hybrid build.

use super::mp4::Mp4Track;
use core::ffi::c_void;
use core::ptr;

/// `OBS_OUTPUTS_MP4_CHAPTERS`
pub const OBS_OUTPUTS_MP4_CHAPTERS: usize = usize::MAX;

/// `struct obs_outputs_mp4_track_info`
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Mp4TrackInfo {
    pub kind: i32,
    pub codec: i32,
    pub id: u32,
    pub timebase_num: u32,
    pub timebase_den: u32,
    pub timescale: u32,
    pub sample_size: u32,
    pub frame_size: u32,
}

/// `struct obs_outputs_mp4_packet`
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Mp4Packet {
    pub data: *mut u8,
    pub size: usize,
    pub pts: i64,
    pub dts: i64,
    pub timebase_den: i32,
    pub keyframe: bool,
}

/// `obs_outputs_mp4_release_t`
pub type Mp4Release = unsafe extern "C" fn(param: *mut c_void, data: *mut u8);

/// `struct obs_outputs_mp4_queues`
pub struct Mp4Queues {
    _todo: (),
}

/// Not ported yet.
///
/// # Safety
///
/// See `outputs-mux.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_queues_create(
    _negative_cts: bool,
    _release: Mp4Release,
    _param: *mut c_void,
) -> *mut Mp4Queues {
    ptr::null_mut()
}

/// Not ported yet.
///
/// # Safety
///
/// See `outputs-mux.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_queues_destroy(_queues: *mut Mp4Queues) {}

/// Not ported yet.
///
/// # Safety
///
/// See `outputs-mux.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_queues_add_track(
    _queues: *mut Mp4Queues,
    _info: *const Mp4TrackInfo,
) -> usize {
    0
}

/// Not ported yet.
///
/// # Safety
///
/// See `outputs-mux.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_queues_push(
    _queues: *mut Mp4Queues,
    _track: usize,
    _packet: *const Mp4Packet,
) -> bool {
    false
}

/// Not ported yet.
///
/// # Safety
///
/// See `outputs-mux.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_queues_queued(
    _queues: *const Mp4Queues,
    _track: usize,
) -> usize {
    0
}

/// Not ported yet.
///
/// # Safety
///
/// See `outputs-mux.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_queues_ready(
    _queues: *const Mp4Queues,
    _next_frag_pts: i64,
) -> bool {
    false
}

/// Not ported yet.
///
/// # Safety
///
/// See `outputs-mux.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_queues_duration(_queues: *const Mp4Queues) -> u64 {
    0
}

/// Not ported yet.
///
/// # Safety
///
/// See `outputs-mux.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_queues_collect(
    _queues: *mut Mp4Queues,
    _track: usize,
    _next_frag_pts: i64,
) -> u64 {
    0
}

/// Not ported yet.
///
/// # Safety
///
/// See `outputs-mux.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_queues_describe(
    _queues: *const Mp4Queues,
    _track: usize,
    _out: *mut Mp4Track,
) {
}

/// Not ported yet.
///
/// # Safety
///
/// See `outputs-mux.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_queues_begin_chunk(
    _queues: *mut Mp4Queues,
    _track: usize,
    _pos: i64,
) -> bool {
    false
}

/// Not ported yet.
///
/// # Safety
///
/// See `outputs-mux.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_queues_take(
    _queues: *mut Mp4Queues,
    _track: usize,
    _packet: *mut Mp4Packet,
) -> bool {
    false
}

/// Not ported yet.
///
/// # Safety
///
/// See `outputs-mux.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_queues_end_chunk(
    _queues: *mut Mp4Queues,
    _track: usize,
    _pos: i64,
) {
}

/// Not ported yet.
///
/// # Safety
///
/// See `outputs-mux.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_placeholder(_mov: bool, _out: *mut u8) -> usize {
    0
}

/// Not ported yet.
///
/// # Safety
///
/// See `outputs-mux.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_mdat_header(
    _size: u64,
    _large_size: u64,
    _out: *mut u8,
) -> usize {
    0
}
