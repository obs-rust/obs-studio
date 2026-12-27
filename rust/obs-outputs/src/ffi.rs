//! The C ABI of `plugins/obs-outputs/outputs-mux.h`, which `flv-mux.c.h`,
//! `rtmp-hevc.c.h` and `rtmp-av1.c.h` call in the hybrid build.

pub mod mp4;
pub mod mp4_queues;

use crate::av1::{self, Rating};
use crate::flv::{self, Color, Kind, Meta, Packet, Tag, VideoCodec};
use crate::hevc::{self, NoRecord};
use core::ffi::{CStr, c_char};
use core::mem::MaybeUninit;

/// `struct obs_outputs_flv_packet`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FlvPacket {
    pub data: *const u8,
    pub size: usize,
    pub pts: i64,
    pub dts: i64,
    pub timebase_den: i32,
    pub dts_offset: i32,
    pub video: bool,
    pub keyframe: bool,
}

/// `struct obs_outputs_flv_color`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FlvColor {
    pub bits_per_raw_sample: i32,
    pub transfer: i32,
    pub space: i32,
    pub min_luminance: i32,
    pub max_luminance: i32,
    pub primaries: u8,
}

/// `struct obs_outputs_flv_meta`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FlvMeta {
    pub width: f64,
    pub height: f64,
    pub video_codec_id: f64,
    pub video_bitrate: f64,
    pub frame_rate: f64,
    pub audio_bitrate: f64,
    pub audio_sample_rate: f64,
    pub audio_channels: usize,
    pub encoder: *const c_char,
}

/// The caller's buffer.
///
/// # Safety
///
/// `out` is NULL, or points to `capacity` writable bytes that nothing else
/// accesses during `'a`.
unsafe fn buffer<'a>(out: *mut u8, capacity: usize) -> &'a mut [MaybeUninit<u8>] {
    if out.is_null() {
        return &mut [];
    }
    // SAFETY: the caller's contract; the bytes may be uninitialized.
    unsafe { core::slice::from_raw_parts_mut(out.cast(), capacity) }
}

/// # Safety
///
/// `packet.data` is NULL or points to `packet.size` bytes that stay readable
/// and unchanged during `'a`.
unsafe fn borrow<'a>(packet: &FlvPacket) -> Packet<'a> {
    Packet {
        // SAFETY: the caller's contract.
        payload: unsafe { input(packet.data, packet.size) },
        size: packet.size,
        pts: packet.pts,
        dts: packet.dts,
        timebase_den: packet.timebase_den,
        dts_offset: packet.dts_offset,
        keyframe: packet.keyframe,
    }
}

fn write_tag(tag: Option<Tag>, out: &mut [MaybeUninit<u8>]) -> usize {
    let Some(tag) = tag else { return 0 };
    tag.write_to(out);
    tag.size()
}

fn write_bytes(bytes: &[u8], out: &mut [MaybeUninit<u8>]) -> usize {
    write_parts(|| [bytes].into_iter(), out)
}

/// The `parts` one after the other, or nothing if they do not all fit.
fn write_parts<'a, I: Iterator<Item = &'a [u8]>>(
    parts: impl Fn() -> I,
    out: &mut [MaybeUninit<u8>],
) -> usize {
    let size = parts().map(<[u8]>::len).sum();
    if size <= out.len() {
        let mut rest = out;
        for part in parts() {
            let (head, tail) = rest.split_at_mut(part.len());
            head.write_copy_of_slice(part);
            rest = tail;
        }
    }
    size
}

/// # Safety
///
/// `data` is NULL or points to `size` bytes that stay readable and unchanged
/// during `'a`.
unsafe fn input<'a>(data: *const u8, size: usize) -> &'a [u8] {
    if data.is_null() {
        return &[];
    }
    // SAFETY: the caller's contract.
    unsafe { core::slice::from_raw_parts(data, size) }
}

fn video_codec(codec: u32) -> Option<VideoCodec> {
    match codec {
        1 => Some(VideoCodec::H264),
        2 => Some(VideoCodec::Av1),
        3 => Some(VideoCodec::Hevc),
        _ => None,
    }
}

/// `size_t obs_outputs_flv_tag(...)`.
///
/// # Safety
///
/// `packet` is valid, its `data` is NULL or points to `size` readable bytes,
/// and `out` is NULL or points to `capacity` writable bytes that do not
/// overlap them.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_flv_tag(
    packet: *const FlvPacket,
    is_header: bool,
    out: *mut u8,
    capacity: usize,
) -> usize {
    // SAFETY: the caller's contract.
    let (raw, out) = unsafe { (&*packet, buffer(out, capacity)) };
    // SAFETY: the caller's contract; the tag does not outlive this call.
    let packet = unsafe { borrow(raw) };
    let tag = if raw.video {
        flv::video(&packet, is_header)
    } else {
        flv::audio(&packet, is_header)
    };
    write_tag(tag, out)
}

/// `size_t obs_outputs_flv_tag_ex(...)`. A `kind` the header does not name
/// writes nothing.
///
/// # Safety
///
/// As [`obs_outputs_flv_tag`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_flv_tag_ex(
    packet: *const FlvPacket,
    codec: u32,
    kind: u32,
    track: usize,
    out: *mut u8,
    capacity: usize,
) -> usize {
    // SAFETY: the caller's contract.
    let (raw, out) = unsafe { (&*packet, buffer(out, capacity)) };
    // SAFETY: the caller's contract; the tag does not outlive this call.
    let packet = unsafe { borrow(raw) };
    let kind = match kind {
        0 => Kind::SequenceStart,
        1 => Kind::Frames,
        2 => Kind::SequenceEnd,
        _ => return 0,
    };
    let tag = if raw.video {
        Some(flv::video_ex(&packet, video_codec(codec), kind, track))
    } else {
        flv::audio_ex(&packet, codec == 1, kind, track)
    };
    write_tag(tag, out)
}

/// `size_t obs_outputs_flv_color_metadata(...)`.
///
/// # Safety
///
/// `color` is valid, and `out` is NULL or points to `capacity` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_flv_color_metadata(
    codec: u32,
    color: *const FlvColor,
    track: usize,
    out: *mut u8,
    capacity: usize,
) -> usize {
    // SAFETY: the caller's contract.
    let (raw, out) = unsafe { (&*color, buffer(out, capacity)) };
    let color = Color {
        bits_per_raw_sample: raw.bits_per_raw_sample,
        primaries: raw.primaries,
        transfer: raw.transfer,
        space: raw.space,
        min_luminance: raw.min_luminance,
        max_luminance: raw.max_luminance,
    };
    write_bytes(&flv::color_metadata(video_codec(codec), &color, track), out)
}

/// `size_t obs_outputs_flv_meta_data(...)`.
///
/// # Safety
///
/// `meta` is valid, its `encoder` is a NUL-terminated string, and `out` is
/// NULL or points to `capacity` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_flv_meta_data(
    meta: *const FlvMeta,
    write_header: bool,
    out: *mut u8,
    capacity: usize,
) -> usize {
    // SAFETY: the caller's contract.
    let (raw, out) = unsafe { (&*meta, buffer(out, capacity)) };
    // SAFETY: the caller's contract.
    let encoder = unsafe { CStr::from_ptr(raw.encoder) };
    let meta = Meta {
        width: raw.width,
        height: raw.height,
        video_codec_id: raw.video_codec_id,
        video_bitrate: raw.video_bitrate,
        frame_rate: raw.frame_rate,
        audio_bitrate: raw.audio_bitrate,
        audio_sample_rate: raw.audio_sample_rate,
        audio_channels: raw.audio_channels,
        encoder: encoder.to_bytes(),
    };
    write_bytes(&flv::meta_data(&meta, write_header), out)
}

/// `size_t obs_outputs_flv_file_info(...)`.
///
/// # Safety
///
/// `out` is NULL or points to `capacity` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_flv_file_info(
    duration_ms: i64,
    size: i64,
    out: *mut u8,
    capacity: usize,
) -> usize {
    // SAFETY: the caller's contract.
    let out = unsafe { buffer(out, capacity) };
    write_bytes(&flv::file_info(duration_ms, size), out)
}

/// `size_t obs_outputs_hevc_header(...)`.
///
/// # Safety
///
/// `data` is NULL or points to `size` readable bytes, `has_header` is valid,
/// and `out` is NULL or points to `capacity` writable bytes that do not
/// overlap them.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_hevc_header(
    data: *const u8,
    size: usize,
    out: *mut u8,
    capacity: usize,
    has_header: *mut bool,
) -> usize {
    // SAFETY: the caller's contract.
    let (data, out) = unsafe { (input(data, size), buffer(out, capacity)) };
    let header = hevc::configuration_record(data);
    // SAFETY: the caller's contract.
    unsafe { has_header.write(header.is_ok()) };
    match header {
        Ok(header) => write_bytes(&header, out),
        Err(NoRecord { size, .. }) => size,
    }
}

/// `size_t obs_outputs_av1_header(...)`.
///
/// # Safety
///
/// `data` is NULL or points to `size` readable bytes, and `out` is NULL or
/// points to `capacity` writable bytes that do not overlap them.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_av1_header(
    data: *const u8,
    size: usize,
    out: *mut u8,
    capacity: usize,
) -> usize {
    // SAFETY: the caller's contract.
    let (data, out) = unsafe { (input(data, size), buffer(out, capacity)) };
    av1::configuration_record(data)
        .map_or(0, |record| write_parts(|| record.parts().into_iter(), out))
}

/// `size_t obs_outputs_av1_packet(...)`.
///
/// # Safety
///
/// `data` is NULL or points to `size` readable bytes, `keyframe` and
/// `priority` are valid, and `out` is NULL or points to `capacity` writable
/// bytes that do not overlap them.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_outputs_av1_packet(
    data: *const u8,
    size: usize,
    keyframe: *mut bool,
    priority: *mut i32,
    out: *mut u8,
    capacity: usize,
) -> usize {
    // SAFETY: the caller's contract.
    let (data, out) = unsafe { (input(data, size), buffer(out, capacity)) };
    // SAFETY: the caller's contract.
    let rating = unsafe {
        Rating {
            keyframe: keyframe.read(),
            priority: priority.read(),
        }
    };
    // The OBUs are at most as long as the packet: with room for that, as the
    // plugin has, one walk is enough.
    let fits = data.len() <= out.len();
    let mut len = 0;
    let rating = av1::packet(data, rating, |obu| {
        if fits {
            out[len..len + obu.len()].write_copy_of_slice(obu);
        }
        len += obu.len();
    });
    if !fits && len <= out.len() {
        let mut at = 0;
        let _ = av1::packet(data, rating, |obu| {
            out[at..at + obu.len()].write_copy_of_slice(obu);
            at += obu.len();
        });
    }
    // SAFETY: the caller's contract.
    unsafe {
        keyframe.write(rating.keyframe);
        priority.write(rating.priority);
    }
    len
}
