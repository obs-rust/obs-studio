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

/// The bytes before the payload: 11 of tag header and at most 10 of body.
#[derive(Debug, Default)]
struct Head {
    bytes: [u8; 24],
    len: usize,
}

impl Head {
    fn put(&mut self, bytes: &[u8]) {
        self.bytes[self.len..][..bytes.len()].copy_from_slice(bytes);
        self.len += bytes.len();
    }

    /// The low 24 bits of `value`.
    fn put_24(&mut self, value: u32) {
        self.put(&value.to_be_bytes()[1..]);
    }

    fn as_slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

/// A finished tag, not yet copied.
#[derive(Debug)]
pub struct Tag<'a> {
    head: Head,
    payload: &'a [u8],
}

impl Tag<'_> {
    fn size_without_tail(&self) -> usize {
        self.head.len + self.payload.len()
    }

    pub fn size(&self) -> usize {
        self.size_without_tail() + 4
    }

    /// Copy the tag to the start of `out`; `false`, and nothing written, if
    /// it does not fit.
    pub fn write_to(&self, out: &mut [MaybeUninit<u8>]) -> bool {
        let Some(out) = out.get_mut(..self.size()) else {
            return false;
        };
        let (head, rest) = out.split_at_mut(self.head.len);
        let (payload, tail) = rest.split_at_mut(self.payload.len());
        head.write_copy_of_slice(self.head.as_slice());
        payload.write_copy_of_slice(self.payload);
        tail.write_copy_of_slice(&(self.size_without_tail() as u32).to_be_bytes());
        true
    }
}

/// `get_ms_time()`: milliseconds, cut to 32 bits. Where the C is undefined
/// (overflow, a time base of 0) this wraps, and has 0 for a division by 0.
fn milliseconds(value: i64, timebase_den: i32) -> i32 {
    match timebase_den {
        0 => 0,
        den => value.wrapping_mul(1000).wrapping_div(i64::from(den)) as i32,
    }
}

impl Packet<'_> {
    fn is_empty(&self) -> bool {
        self.payload.is_empty()
    }

    fn time(&self) -> i32 {
        milliseconds(self.dts, self.timebase_den).wrapping_sub(self.dts_offset)
    }

    fn composition_time(&self) -> i32 {
        milliseconds(self.pts, self.timebase_den)
            .wrapping_sub(milliseconds(self.dts, self.timebase_den))
    }

    fn frame_type(&self) -> u8 {
        if self.keyframe {
            FRAME_KEY
        } else {
            FRAME_INTER
        }
    }
}

/// The 11 bytes every tag starts with. The size keeps its low 24 bits, and
/// the time all but its sign bit, as in the C.
fn tag_head(tag_type: u8, data_size: usize, time: i32) -> Head {
    let mut head = Head::default();
    let time = time as u32;
    head.put(&[tag_type]);
    head.put_24(data_size as u32);
    head.put_24(time);
    head.put(&[(time >> 24) as u8 & 0x7f]);
    head.put_24(0); // stream id
    head
}

/// `flv_packet_mux()` for a video packet: H.264 as FLV version 1 has it.
pub fn video<'a>(packet: &Packet<'a>, is_header: bool) -> Option<Tag<'a>> {
    const AVC: u8 = 7;

    if packet.is_empty() {
        return None;
    }
    let mut head = tag_head(TAG_VIDEO, packet.size.wrapping_add(5), packet.time());
    head.put(&[packet.frame_type() | AVC, u8::from(!is_header)]);
    head.put_24(packet.composition_time() as u32);
    Some(Tag {
        head,
        payload: packet.payload,
    })
}

/// `flv_packet_mux()` for an audio packet: AAC.
pub fn audio<'a>(packet: &Packet<'a>, is_header: bool) -> Option<Tag<'a>> {
    /// AAC, 44 kHz, 16 bits, stereo: what FLV has for every AAC stream.
    const AAC: u8 = 0xaf;

    if packet.is_empty() {
        return None;
    }
    let mut head = tag_head(TAG_AUDIO, packet.size.wrapping_add(2), packet.time());
    head.put(&[AAC, u8::from(!is_header)]);
    Some(Tag {
        head,
        payload: packet.payload,
    })
}

impl VideoCodec {
    fn fourcc(self) -> &'static [u8] {
        match self {
            Self::H264 => b"avc1",
            Self::Av1 => b"av01",
            Self::Hevc => b"hvc1",
        }
    }

    fn has_composition_time(self) -> bool {
        matches!(self, Self::H264 | Self::Hevc)
    }
}

/// The FourCC of `codec`. The C writes none for a codec it does not know.
fn video_fourcc(codec: Option<VideoCodec>) -> &'static [u8] {
    codec.map_or(&[], VideoCodec::fourcc)
}

/// What an enhanced body starts with: the marks and packet type, the FourCC,
/// and for a track other than 0 the multitrack type (one track, which is 0)
/// and the track's index, cut to 8 bits.
fn enhanced_body(marks: u8, multitrack: u8, kind: u8, fourcc: &[u8], track: usize) -> Head {
    let mut body = Head::default();
    if track > 0 {
        body.put(&[marks | multitrack, kind]);
        body.put(fourcc);
        body.put(&[track as u8]);
    } else {
        body.put(&[marks | kind]);
        body.put(fourcc);
    }
    body
}

/// The size field of an enhanced tag counts a FourCC even if there is none.
fn enhanced_body_size(track: usize) -> usize {
    if track > 0 { 7 } else { 5 }
}

/// `flv_packet_start()`, `flv_packet_frames()` and `flv_packet_end()`.
///
/// An empty packet has a tag too: a sequence end is one. If the packet's data
/// is NULL but its size is not 0, the size field still counts it, as in the C.
pub fn video_ex<'a>(
    packet: &Packet<'a>,
    codec: Option<VideoCodec>,
    kind: Kind,
    track: usize,
) -> Tag<'a> {
    let mut kind = kind as u8;
    let mut size = packet.size.wrapping_add(enhanced_body_size(track));
    let mut composition_time = None;
    if kind == VIDEO_FRAMES && codec.is_some_and(VideoCodec::has_composition_time) {
        if packet.dts == packet.pts {
            kind = VIDEO_FRAMES_X;
        } else {
            composition_time = Some(packet.composition_time());
            size = size.wrapping_add(3);
        }
    }

    let marks = VIDEO_HEADER_EX | packet.frame_type();
    let mut head = tag_head(TAG_VIDEO, size, packet.time());
    let body = enhanced_body(marks, VIDEO_MULTITRACK, kind, video_fourcc(codec), track);
    head.put(body.as_slice());
    if let Some(time) = composition_time {
        head.put_24(time as u32);
    }
    Tag {
        head,
        payload: packet.payload,
    }
}

/// `flv_packet_audio_start()` and `flv_packet_audio_frames()`.
pub fn audio_ex<'a>(packet: &Packet<'a>, aac: bool, kind: Kind, track: usize) -> Option<Tag<'a>> {
    if packet.is_empty() {
        return None;
    }
    let fourcc: &[u8] = if aac { b"mp4a" } else { &[] };
    let size = packet.size.wrapping_add(enhanced_body_size(track));
    let mut head = tag_head(TAG_AUDIO, size, packet.time());
    let body = enhanced_body(AUDIO_HEADER_EX, AUDIO_MULTITRACK, kind as u8, fourcc, track);
    head.put(body.as_slice());
    Some(Tag {
        head,
        payload: packet.payload,
    })
}

/// A tag of its own bytes, as [`Tag`] is one of a packet's.
fn put_tag(out: &mut Vec<u8>, tag_type: u8, data_size: usize, body: &[u8]) {
    let start = out.len();
    out.extend_from_slice(tag_head(tag_type, data_size, 0).as_slice());
    out.extend_from_slice(body);
    let size = (out.len() - start) as u32;
    out.extend_from_slice(&size.to_be_bytes());
}

/// `flv_packet_metadata()`: the `colorInfo` of an enhanced video track.
pub fn color_metadata(codec: Option<VideoCodec>, color: &Color, track: usize) -> Vec<u8> {
    let head = enhanced_body(
        VIDEO_HEADER_EX,
        VIDEO_MULTITRACK,
        VIDEO_METADATA,
        video_fourcc(codec),
        track,
    );
    let mut body = head.as_slice().to_vec();
    amf::string(&mut body, b"colorInfo");
    body.push(amf::OBJECT);

    amf::named_object(&mut body, "colorConfig");
    for (key, value) in [
        ("bitDepth", color.bits_per_raw_sample),
        ("colorPrimaries", i32::from(color.primaries)),
        ("transferCharacteristics", color.transfer),
        ("matrixCoefficients", color.space),
    ] {
        amf::named_number(&mut body, key, f64::from(value));
    }
    amf::object_end(&mut body);

    if color.max_luminance != 0 {
        amf::named_object(&mut body, "hdrMdcv");
        amf::named_number(&mut body, "maxLuminance", f64::from(color.max_luminance));
        amf::named_number(&mut body, "minLuminance", f64::from(color.min_luminance));
        amf::object_end(&mut body);
    }
    amf::object_end(&mut body);

    let mut out = Vec::new();
    let data_size = enhanced_body_size(track) + body.len() - head.len;
    put_tag(&mut out, TAG_VIDEO, data_size, &body);
    out
}

/// `flv_meta_data()`: `onMetaData`, after the file header if there is one.
pub fn meta_data(meta: &Meta, write_header: bool) -> Vec<u8> {
    const AAC: f64 = 10.0;

    let mut body = Vec::with_capacity(512);
    amf::string(&mut body, b"@setDataFrame");
    amf::string(&mut body, b"onMetaData");
    body.push(amf::ECMA_ARRAY);
    body.extend_from_slice(&20u32.to_be_bytes());

    for (key, value) in [
        // file_info() replaces these two when the file ends
        ("duration", 0.0),
        ("fileSize", 0.0),
        ("width", meta.width),
        ("height", meta.height),
        ("videocodecid", meta.video_codec_id),
        ("videodatarate", meta.video_bitrate),
        ("framerate", meta.frame_rate),
        ("audiocodecid", AAC),
        ("audiodatarate", meta.audio_bitrate),
        ("audiosamplerate", meta.audio_sample_rate),
        ("audiosamplesize", 16.0),
        ("audiochannels", meta.audio_channels as f64),
    ] {
        amf::named_number(&mut body, key, value);
    }
    // four channels are both 3.1 and 4.0, as in the C
    for (key, channels) in [
        ("stereo", 2),
        ("2.1", 3),
        ("3.1", 4),
        ("4.0", 4),
        ("4.1", 5),
        ("5.1", 6),
        ("7.1", 8),
    ] {
        amf::named_boolean(&mut body, key, meta.audio_channels == channels);
    }
    amf::named_string(&mut body, "encoder", meta.encoder);
    amf::object_end(&mut body);

    let mut out = Vec::with_capacity(body.len() + 32);
    if write_header {
        out.extend_from_slice(&FILE_HEADER);
    }
    put_tag(&mut out, TAG_SCRIPT, body.len(), &body);
    out
}

/// `write_file_info()`: the `duration` and `fileSize` of [`meta_data`], as
/// they are 58 bytes into the file.
pub fn file_info(duration_ms: i64, size: i64) -> Vec<u8> {
    let mut out = Vec::new();
    amf::named_number(&mut out, "duration", duration_ms as f64 / 1000.0);
    amf::named_number(&mut out, "fileSize", size as f64);
    out
}
