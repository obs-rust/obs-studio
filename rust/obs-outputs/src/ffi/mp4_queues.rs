//! The C ABI of `plugins/obs-outputs/outputs-mux.h` for the packet queues of an
//! MP4 file, which `mp4-mux.c.h` calls in the hybrid build.
//!
//! The release callback may call these functions again. So it never runs while a
//! reference to the queues exists: a packet leaves them first.

use super::mp4::{Mp4Table, Mp4Track, codec, kind};
use crate::mp4::{Packet, Queues, TrackId, TrackInfo, data_header, placeholder};
use core::ffi::c_void;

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
#[derive(Debug)]
pub struct Mp4Queues {
    /// The data of a packet is a pointer the C side owns; nothing here reads it.
    queues: Queues<*mut u8>,
    release: Mp4Release,
    param: *mut c_void,
}

fn track_id(track: usize) -> TrackId {
    if track == OBS_OUTPUTS_MP4_CHAPTERS {
        TrackId::Chapters
    } else {
        TrackId::Media(track)
    }
}

/// `struct obs_outputs_mp4_queues *obs_outputs_mp4_queues_create(...)`.
///
/// # Safety
///
/// `release` can be called with `param` until the queues are destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_queues_create(
    negative_cts: bool,
    release: Mp4Release,
    param: *mut c_void,
) -> *mut Mp4Queues {
    Box::into_raw(Box::new(Mp4Queues {
        queues: Queues::new(negative_cts),
        release,
        param,
    }))
}

/// `void obs_outputs_mp4_queues_destroy(...)`.
///
/// # Safety
///
/// `queues` is NULL or comes from [`obs_outputs_mp4_queues_create`], and is not
/// used after this.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_queues_destroy(queues: *mut Mp4Queues) {
    if queues.is_null() {
        return;
    }
    // SAFETY: the caller's contract.
    let (release, param) = unsafe { ((*queues).release, (*queues).param) };
    loop {
        // SAFETY: the caller's contract. The reference ends with the statement.
        let packet = unsafe { &mut (*queues).queues }.pop();
        let Some(packet) = packet else { break };
        // SAFETY: the contract of the creation. The packet's reference is ours.
        unsafe { release(param, packet.data) };
    }
    // SAFETY: the caller's contract.
    drop(unsafe { Box::from_raw(queues) });
}

/// `size_t obs_outputs_mp4_queues_add_track(...)`.
///
/// # Safety
///
/// `queues` is valid, `info` is readable, and no other call runs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_queues_add_track(
    queues: *mut Mp4Queues,
    info: *const Mp4TrackInfo,
) -> usize {
    // SAFETY: the caller's contract.
    let (queues, info) = unsafe { (&mut *queues, &*info) };
    match queues.queues.add_track(TrackInfo {
        kind: kind(info.kind),
        codec: codec(info.codec),
        id: info.id,
        timebase_num: info.timebase_num,
        timebase_den: info.timebase_den,
        timescale: info.timescale,
        sample_size: info.sample_size,
        frame_size: info.frame_size,
    }) {
        TrackId::Media(index) => index,
        TrackId::Chapters => OBS_OUTPUTS_MP4_CHAPTERS,
    }
}

/// `bool obs_outputs_mp4_queues_push(...)`.
///
/// # Safety
///
/// As [`obs_outputs_mp4_queues_add_track`], and the caller owns the reference
/// that `packet.data` stands for. It no longer does after this.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_queues_push(
    queues: *mut Mp4Queues,
    track: usize,
    packet: *const Mp4Packet,
) -> bool {
    // SAFETY: the caller's contract.
    let raw = unsafe { *packet };
    let packet = Packet {
        data: raw.data,
        size: raw.size,
        pts: raw.pts,
        dts: raw.dts,
        timebase_den: raw.timebase_den,
        keyframe: raw.keyframe,
    };
    // SAFETY: the caller's contract. The reference ends with the statement.
    let refused = unsafe { &mut (*queues).queues }.push(track_id(track), packet);
    let Err(packet) = refused else { return true };
    // SAFETY: the contract of the creation. The packet's reference is ours.
    unsafe { ((*queues).release)((*queues).param, packet.data) };
    false
}

/// `size_t obs_outputs_mp4_queues_queued(...)`.
///
/// # Safety
///
/// `queues` is valid, and no call that changes it runs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_queues_queued(
    queues: *const Mp4Queues,
    track: usize,
) -> usize {
    // SAFETY: the caller's contract.
    let queues = unsafe { &(*queues).queues };
    queues
        .get(track_id(track))
        .map_or(0, |queue| queue.queued())
}

/// `bool obs_outputs_mp4_queues_ready(...)`.
///
/// # Safety
///
/// As [`obs_outputs_mp4_queues_queued`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_queues_ready(
    queues: *const Mp4Queues,
    next_frag_pts: i64,
) -> bool {
    // SAFETY: the caller's contract.
    unsafe { &(*queues).queues }.ready(next_frag_pts)
}

/// `uint64_t obs_outputs_mp4_queues_duration(...)`.
///
/// # Safety
///
/// As [`obs_outputs_mp4_queues_queued`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_queues_duration(queues: *const Mp4Queues) -> u64 {
    // SAFETY: the caller's contract.
    unsafe { &(*queues).queues }.duration()
}

/// `uint64_t obs_outputs_mp4_queues_collect(...)`.
///
/// # Safety
///
/// As [`obs_outputs_mp4_queues_add_track`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_queues_collect(
    queues: *mut Mp4Queues,
    track: usize,
    next_frag_pts: i64,
) -> u64 {
    // SAFETY: the caller's contract.
    unsafe { &mut (*queues).queues }.collect(track_id(track), next_frag_pts)
}

fn table<T>(values: &[T]) -> Mp4Table {
    Mp4Table {
        array: values.as_ptr().cast(),
        num: values.len(),
    }
}

/// `void obs_outputs_mp4_queues_describe(...)`.
///
/// # Safety
///
/// As [`obs_outputs_mp4_queues_queued`]. `out` is writable, and its tables are
/// not read after the next call that changes the queues.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_queues_describe(
    queues: *const Mp4Queues,
    track: usize,
    out: *mut Mp4Track,
) {
    // SAFETY: the caller's contract.
    let (queues, out) = unsafe { (&(*queues).queues, &mut *out) };
    let Some(queue) = queues.get(track_id(track)) else {
        return;
    };
    out.kind = queue.info.kind as i32;
    out.codec = queue.info.codec as i32;
    out.id = queue.info.id;
    out.timebase_den = queue.info.timebase_den;
    out.timescale = queue.info.timescale;
    out.sample_size = queue.info.sample_size;
    out.samples = queue.samples;
    out.duration = queue.duration;
    out.first_pts = queue.first_pts;
    if let Some(offset) = queue.first_offset() {
        out.first_offset = offset;
    }
    out.needs_ctts = queue.needs_ctts;
    out.sample_sizes = table(&queue.sample_sizes);
    out.chunks = table(&queue.chunks);
    out.deltas = table(&queue.deltas);
    out.offsets = table(&queue.offsets);
    out.sync_samples = table(&queue.sync_samples);
    out.fragment_samples = table(&queue.fragment_samples);
}

/// `bool obs_outputs_mp4_queues_begin_chunk(...)`.
///
/// # Safety
///
/// As [`obs_outputs_mp4_queues_add_track`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_queues_begin_chunk(
    queues: *mut Mp4Queues,
    track: usize,
    pos: i64,
) -> bool {
    // SAFETY: the caller's contract.
    unsafe { &mut (*queues).queues }
        .get_mut(track_id(track))
        .is_some_and(|queue| queue.begin_chunk(pos as u64))
}

/// `bool obs_outputs_mp4_queues_take(...)`.
///
/// # Safety
///
/// As [`obs_outputs_mp4_queues_add_track`], and `out` is writable. If this
/// returns `true`, the caller owns the reference that `out.data` stands for.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_queues_take(
    queues: *mut Mp4Queues,
    track: usize,
    out: *mut Mp4Packet,
) -> bool {
    // SAFETY: the caller's contract.
    let (queues, out) = unsafe { (&mut (*queues).queues, &mut *out) };
    let packet = queues
        .get_mut(track_id(track))
        .and_then(|queue| queue.take());
    let Some(packet) = packet else { return false };
    *out = Mp4Packet {
        data: packet.data,
        size: packet.size,
        pts: packet.pts,
        dts: packet.dts,
        timebase_den: packet.timebase_den,
        keyframe: packet.keyframe,
    };
    true
}

/// `void obs_outputs_mp4_queues_end_chunk(...)`.
///
/// # Safety
///
/// As [`obs_outputs_mp4_queues_add_track`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_queues_end_chunk(
    queues: *mut Mp4Queues,
    track: usize,
    pos: i64,
) {
    // SAFETY: the caller's contract.
    if let Some(queue) = unsafe { &mut (*queues).queues }.get_mut(track_id(track)) {
        queue.end_chunk(pos as u64);
    }
}

/// `size_t obs_outputs_mp4_placeholder(...)`.
///
/// # Safety
///
/// `out` points to `OBS_OUTPUTS_MP4_HEADER_SIZE` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_placeholder(mov: bool, out: *mut u8) -> usize {
    let header = placeholder(mov);
    // SAFETY: the caller's contract.
    unsafe { out.copy_from_nonoverlapping(header.as_ptr(), header.len()) };
    header.len()
}

/// `size_t obs_outputs_mp4_mdat_header(...)`.
///
/// # Safety
///
/// As [`obs_outputs_mp4_placeholder`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_mp4_mdat_header(
    size: u64,
    large_size: u64,
    out: *mut u8,
) -> usize {
    let (header, len) = data_header(size, large_size);
    // SAFETY: the caller's contract.
    unsafe { out.copy_from_nonoverlapping(header.as_ptr(), len) };
    len
}
