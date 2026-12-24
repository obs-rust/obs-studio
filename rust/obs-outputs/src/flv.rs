//! FLV tags: `plugins/obs-outputs/flv-mux.c.h`.
//!
//! A tag is an 11-byte header, a body and the 32-bit size of both. Every
//! function here returns a [`Tag`] that borrows the packet's payload, so the
//! payload is copied once, into the caller's buffer.

use crate::amf;
use core::mem::MaybeUninit;

/// `RTMP_PACKET_TYPE_*` (librtmp/rtmp.h), the FLV tag types.
const TAG_AUDIO: u8 = 8;
const TAG_VIDEO: u8 = 9;
const TAG_SCRIPT: u8 = 18;

/// The high bits of the first body byte: the frame type of a video tag, and
/// the marks of an enhanced (Y2023) tag.
const FRAME_KEY: u8 = 1 << 4;
const FRAME_INTER: u8 = 2 << 4;
const VIDEO_HEADER_EX: u8 = 8 << 4;
const AUDIO_HEADER_EX: u8 = 9 << 4;

const VIDEO_FRAMES: u8 = 1;
/// Frames whose composition time is 0, which the tag then leaves out.
const VIDEO_FRAMES_X: u8 = 3;
const VIDEO_METADATA: u8 = 4;
const VIDEO_MULTITRACK: u8 = 6;
const AUDIO_MULTITRACK: u8 = 5;

/// The file header and the empty tag size after it.
const FILE_HEADER: [u8; 13] = *b"FLV\x01\x05\0\0\0\x09\0\0\0\0";

/// `struct encoder_packet`, as far as a tag needs it.
#[derive(Clone, Copy, Debug)]
pub struct Packet<'a> {
    pub payload: &'a [u8],
    /// `encoder_packet::size`. It differs from the payload's length only for
    /// a packet whose data is NULL, see [`video_ex`].
    pub size: usize,
    pub pts: i64,
    pub dts: i64,
    pub timebase_den: i32,
    /// Subtracted from the packet's time, in milliseconds.
    pub dts_offset: i32,
    pub keyframe: bool,
}

/// `enum video_id_t` (flv-mux.h).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoCodec {
    H264,
    Av1,
    Hevc,
}

/// `PACKETTYPE_*` and `AUDIO_PACKETTYPE_*`: the packets the callers write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    SequenceStart = 0,
    Frames = 1,
    SequenceEnd = 2,
}

#[derive(Clone, Copy, Debug)]
pub struct Color {
    pub bits_per_raw_sample: i32,
    pub primaries: u8,
    pub transfer: i32,
    pub space: i32,
    pub min_luminance: i32,
    pub max_luminance: i32,
}

/// The `onMetaData` values that come from the encoders.
#[derive(Clone, Copy, Debug)]
pub struct Meta<'a> {
    pub width: f64,
    pub height: f64,
    pub video_codec_id: f64,
    pub video_bitrate: f64,
    pub frame_rate: f64,
    pub audio_bitrate: f64,
    pub audio_sample_rate: f64,
    pub audio_channels: usize,
    pub encoder: &'a [u8],
}

/// A finished tag, not yet copied.
#[derive(Debug)]
pub struct Tag<'a> {
    payload: &'a [u8],
}

impl Tag<'_> {
    pub fn size(&self) -> usize {
        0
    }

    /// Copy the tag to the start of `out`; `false`, and nothing written, if
    /// it does not fit.
    pub fn write_to(&self, _out: &mut [MaybeUninit<u8>]) -> bool {
        false
    }
}

/// `flv_packet_mux()` for a video packet: H.264 as FLV version 1 has it.
pub fn video<'a>(_packet: &Packet<'a>, _is_header: bool) -> Option<Tag<'a>> {
    None
}

/// `flv_packet_mux()` for an audio packet: AAC.
pub fn audio<'a>(_packet: &Packet<'a>, _is_header: bool) -> Option<Tag<'a>> {
    None
}

/// `flv_packet_start()`, `flv_packet_frames()` and `flv_packet_end()`.
pub fn video_ex<'a>(
    packet: &Packet<'a>,
    _codec: Option<VideoCodec>,
    _kind: Kind,
    _track: usize,
) -> Tag<'a> {
    Tag {
        payload: packet.payload,
    }
}

/// `flv_packet_audio_start()` and `flv_packet_audio_frames()`.
pub fn audio_ex<'a>(
    _packet: &Packet<'a>,
    _aac: bool,
    _kind: Kind,
    _track: usize,
) -> Option<Tag<'a>> {
    None
}

/// `flv_packet_metadata()`: the `colorInfo` of an enhanced video track.
pub fn color_metadata(_codec: Option<VideoCodec>, _color: &Color, _track: usize) -> Vec<u8> {
    Vec::new()
}

/// `flv_meta_data()`: `onMetaData`, after the file header if there is one.
pub fn meta_data(_meta: &Meta, _write_header: bool) -> Vec<u8> {
    Vec::new()
}

/// `write_file_info()`: the `duration` and `fileSize` of [`meta_data`], as
/// they are 58 bytes into the file.
pub fn file_info(_duration_ms: i64, _size: i64) -> Vec<u8> {
    Vec::new()
}
