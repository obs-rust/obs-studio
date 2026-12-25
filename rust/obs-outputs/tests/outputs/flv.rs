//! Tier 1 for the FLV writer: the cases of the cmocka tests `test_flv_mux.c`
//! and `test_flv_mux_bytes.c`, through the C ABI, and the ABI's own rules.
//!
//! The empty-pointer, divisor and frame rate cases of `test_flv_mux.c` test
//! the C shim (`flv-mux.c.h`), which stays C. Cases named "odd" are
//! characterized, not endorsed.

use core::ffi::CStr;
use core::ptr;
use obs_outputs::ffi::{
    FlvColor, FlvMeta, FlvPacket, obs_outputs_flv_color_metadata, obs_outputs_flv_file_info,
    obs_outputs_flv_meta_data, obs_outputs_flv_tag, obs_outputs_flv_tag_ex,
};

/// `OBS_OUTPUTS_FLV_TAG_OVERHEAD`.
const TAG_OVERHEAD: usize = 32;

const AAC: u32 = 1;
const H264: u32 = 1;
const AV1: u32 = 2;
const HEVC: u32 = 3;

const START: u32 = 0;
const FRAMES: u32 = 1;
const END: u32 = 2;

/// What `call` writes, after checking that it returns the same size without a
/// buffer, and that it leaves a buffer one byte short alone.
pub fn collect(call: impl Fn(*mut u8, usize) -> usize) -> Vec<u8> {
    let size = call(ptr::null_mut(), 0);
    let mut out = vec![0xeeu8; size + 1];
    if size > 0 {
        assert_eq!(call(out.as_mut_ptr(), size - 1), size);
        assert!(out.iter().all(|&byte| byte == 0xee), "wrote a short buffer");
    }
    assert_eq!(call(out.as_mut_ptr(), size), size);
    assert_eq!(out.pop(), Some(0xee), "wrote past the buffer");
    out
}

fn packet(video: bool, payload: &[u8]) -> FlvPacket {
    FlvPacket {
        data: payload.as_ptr(),
        size: payload.len(),
        pts: 0,
        dts: 0,
        timebase_den: 1000,
        dts_offset: 0,
        video,
        keyframe: false,
    }
}

fn tag(packet: &FlvPacket, is_header: bool) -> Vec<u8> {
    // SAFETY: `packet` borrows a live payload and `out` has `capacity` bytes.
    collect(|out, capacity| unsafe { obs_outputs_flv_tag(packet, is_header, out, capacity) })
}

fn tag_ex(packet: &FlvPacket, codec: u32, kind: u32, track: usize) -> Vec<u8> {
    // SAFETY: `packet` borrows a live payload and `out` has `capacity` bytes.
    collect(|out, capacity| unsafe {
        obs_outputs_flv_tag_ex(packet, codec, kind, track, out, capacity)
    })
}

/// The bytes of `parts`, one after another.
fn join(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

#[test]
fn audio_frames_tag() {
    let mut packet = packet(false, &[0x21, 0x10, 0x05]);
    packet.dts = 1234;
    let want = join(&[
        &[8, 0, 0, 8, 0, 4, 0xd2, 0, 0, 0, 0, 0x91],
        b"mp4a",
        &[0x21, 0x10, 0x05, 0, 0, 0, 19],
    ]);
    assert_eq!(tag_ex(&packet, AAC, FRAMES, 0), want);
}

#[test]
fn audio_multitrack_start_tag() {
    let mut packet = packet(false, &[0x12, 0x10]);
    packet.dts = 1234;
    let want = join(&[
        &[8, 0, 0, 9, 0, 4, 0xd2, 0, 0, 0, 0, 0x95, 0],
        b"mp4a",
        &[2, 0x12, 0x10, 0, 0, 0, 20],
    ]);
    assert_eq!(tag_ex(&packet, AAC, START, 2), want);
}

/// An empty packet has no tag, except an enhanced video packet.
#[test]
fn empty_packet() {
    let mut null = packet(false, &[]);
    null.data = ptr::null();
    null.size = 7;
    let empty = packet(false, &[]);
    for mut packet in [null, empty] {
        assert!(tag_ex(&packet, AAC, FRAMES, 1).is_empty());
        assert!(tag_ex(&packet, AAC, START, 0).is_empty());
        assert!(tag(&packet, false).is_empty());
        packet.video = true;
        assert!(tag(&packet, true).is_empty());
    }
}

#[test]
fn legacy_video() {
    let mut packet = packet(true, &[0xaa, 0xbb, 0xcc]);
    packet.keyframe = true;
    let tail = [0xaa, 0xbb, 0xcc, 0, 0, 0, 19];
    let head = [9, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0x17, 0, 0, 0, 0];
    assert_eq!(tag(&packet, true), join(&[&head, &tail]));

    packet.dts = 0x1234;
    packet.pts = 0x1255;
    packet.dts_offset = 0x34;
    let head = [9, 0, 0, 8, 0, 0x12, 0, 0, 0, 0, 0, 0x17, 1, 0, 0, 0x21];
    assert_eq!(tag(&packet, false), join(&[&head, &tail]));

    packet.keyframe = false;
    packet.pts = 0x1233;
    packet.dts_offset = 0;
    let head = [
        9, 0, 0, 8, 0, 0x12, 0x34, 0, 0, 0, 0, 0x27, 1, 0xff, 0xff, 0xff,
    ];
    assert_eq!(tag(&packet, false), join(&[&head, &tail]));
}

#[test]
fn legacy_audio() {
    let mut packet = packet(false, &[0x21, 0x10]);
    packet.dts = 5;
    assert_eq!(
        tag(&packet, true),
        [
            8, 0, 0, 4, 0, 0, 5, 0, 0, 0, 0, 0xaf, 0, 0x21, 0x10, 0, 0, 0, 15
        ]
    );
    packet.dts_offset = 2;
    assert_eq!(
        tag(&packet, false),
        [
            8, 0, 0, 4, 0, 0, 3, 0, 0, 0, 0, 0xaf, 1, 0x21, 0x10, 0, 0, 0, 15
        ]
    );
}

/// Bits 24 to 30 of the time go in the extended byte; bit 31 is dropped, so a
/// negative time (odd) reads back as a large positive one.
#[test]
fn timestamps() {
    let mut packet = packet(false, &[0x55]);
    let head =
        |time: [u8; 4]| join(&[&[8, 0, 0, 3], &time, &[0, 0, 0, 0xaf, 1, 0x55, 0, 0, 0, 14]]);

    packet.dts = 0x1234_5678;
    assert_eq!(tag(&packet, false), head([0x34, 0x56, 0x78, 0x12]));
    let ex = join(&[
        &[8, 0, 0, 6, 0x34, 0x56, 0x78, 0x12, 0, 0, 0, 0x91],
        b"mp4a",
        &[0x55, 0, 0, 0, 17],
    ]);
    assert_eq!(tag_ex(&packet, AAC, FRAMES, 0), ex);

    packet.dts = 1;
    packet.dts_offset = 3;
    assert_eq!(tag(&packet, false), head([0xff, 0xff, 0xfe, 0x7f]));
    packet.video = true;
    let ex = join(&[
        &[9, 0, 0, 6, 0xff, 0xff, 0xfe, 0x7f, 0, 0, 0, 0xa1],
        b"av01",
        &[0x55, 0, 0, 0, 17],
    ]);
    assert_eq!(tag_ex(&packet, AV1, FRAMES, 0), ex);

    // a 48 kHz time base; the division rounds to zero
    packet.video = false;
    packet.dts_offset = 0;
    packet.timebase_den = 48000;
    packet.dts = 2047;
    assert_eq!(tag(&packet, false), head([0, 0, 42, 0]));
    packet.dts = -47;
    assert_eq!(tag(&packet, false), head([0, 0, 0, 0]));
}

/// Values the C has undefined behavior for must not stop the program: a time
/// base of 0, and times that overflow. Their bytes are not compared.
#[test]
fn times_out_of_range_do_not_panic() {
    let mut packet = packet(true, &[0x55]);
    for (dts, timebase_den, dts_offset) in [
        (5, 0, 0),
        (i64::MIN, -1, 1),
        (i64::MAX, 1, i32::MIN),
        (i64::from(i32::MIN), 1000, i32::MAX),
    ] {
        packet.dts = dts;
        packet.pts = dts.wrapping_sub(1);
        packet.timebase_den = timebase_den;
        packet.dts_offset = dts_offset;
        assert_eq!(tag(&packet, false).len(), 21);
        assert_eq!(tag_ex(&packet, H264, FRAMES, 0).len(), 24);
    }
}

#[test]
fn enhanced_video() {
    let mut packet = packet(true, &[0xaa, 0xbb]);
    packet.keyframe = true;
    packet.pts = 7;
    packet.dts = 4;
    let ex = |size: u8, time: u8, head: u8, fourcc: &[u8], body: &[u8]| {
        let start = [9, 0, 0, size, 0, 0, time, 0, 0, 0, 0, head];
        join(&[&start, fourcc, body, &[0, 0, 0, size + 11]])
    };

    let want = ex(7, 4, 0x90, b"avc1", &[0xaa, 0xbb]);
    assert_eq!(tag_ex(&packet, H264, START, 0), want);

    // a composition time ...
    packet.dts_offset = 1;
    let want = ex(10, 3, 0x91, b"avc1", &[0, 0, 3, 0xaa, 0xbb]);
    assert_eq!(tag_ex(&packet, H264, FRAMES, 0), want);
    packet.keyframe = false;
    let want = ex(10, 3, 0xa1, b"hvc1", &[0, 0, 3, 0xaa, 0xbb]);
    assert_eq!(tag_ex(&packet, HEVC, FRAMES, 0), want);

    // ... unless it is 0, or the codec is AV1
    let want = ex(7, 3, 0xa1, b"av01", &[0xaa, 0xbb]);
    assert_eq!(tag_ex(&packet, AV1, FRAMES, 0), want);
    packet.pts = 4;
    assert_eq!(tag_ex(&packet, AV1, FRAMES, 0), want);
    let want = ex(7, 3, 0xa3, b"avc1", &[0xaa, 0xbb]);
    assert_eq!(tag_ex(&packet, H264, FRAMES, 0), want);
    let want = ex(7, 3, 0xa3, b"hvc1", &[0xaa, 0xbb]);
    assert_eq!(tag_ex(&packet, HEVC, FRAMES, 0), want);

    // a sequence end has no payload, and still is a tag
    packet.data = ptr::null();
    packet.size = 0;
    packet.dts_offset = 0;
    assert_eq!(tag_ex(&packet, AV1, END, 0), ex(5, 4, 0xa2, b"av01", &[]));
}

#[test]
fn enhanced_multitrack() {
    let mut packet = packet(true, &[0xaa, 0xbb]);
    packet.keyframe = true;
    packet.pts = 7;
    packet.dts = 4;
    let want = join(&[
        &[9, 0, 0, 9, 0, 0, 4, 0, 0, 0, 0, 0x96, 0],
        b"av01",
        &[1, 0xaa, 0xbb, 0, 0, 0, 20],
    ]);
    assert_eq!(tag_ex(&packet, AV1, START, 1), want);
    let want = join(&[
        &[9, 0, 0, 12, 0, 0, 4, 0, 0, 0, 0, 0x96, 1],
        b"avc1",
        &[2, 0, 0, 3, 0xaa, 0xbb, 0, 0, 0, 23],
    ]);
    assert_eq!(tag_ex(&packet, H264, FRAMES, 2), want);
    let want = join(&[
        &[9, 0, 0, 9, 0, 0, 4, 0, 0, 0, 0, 0x96, 2],
        b"avc1",
        &[5, 0xaa, 0xbb, 0, 0, 0, 20],
    ]);
    assert_eq!(tag_ex(&packet, H264, END, 5), want);

    // odd: the track index is one byte, so 256 is a multitrack tag for track 0
    packet.video = false;
    let want = join(&[
        &[8, 0, 0, 9, 0, 0, 4, 0, 0, 0, 0, 0x95, 0],
        b"mp4a",
        &[0, 0xaa, 0xbb, 0, 0, 0, 20],
    ]);
    assert_eq!(tag_ex(&packet, AAC, START, 256), want);
}

/// odd: the data size of an enhanced video packet with NULL data counts bytes
/// that are not there.
#[test]
fn enhanced_video_null_data() {
    let mut packet = packet(true, &[]);
    packet.data = ptr::null();
    packet.size = 3;
    let want = join(&[
        &[9, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0xa0],
        b"av01",
        &[0, 0, 0, 16],
    ]);
    assert_eq!(tag_ex(&packet, AV1, START, 0), want);
}

/// odd: the data size field has 24 bits, so 16 MiB wraps it.
#[test]
fn data_size_wraps() {
    let payload = vec![0u8; 0x100_0000];
    let packet = packet(true, &payload);
    for (tag, first) in [
        (tag(&packet, false), 0x27),
        (tag_ex(&packet, AV1, START, 0), 0xa0),
    ] {
        assert_eq!(tag.len(), payload.len() + 20);
        assert_eq!(tag[..12], [9, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0, first]);
        assert_eq!(tag[tag.len() - 4..], [1, 0, 0, 16]);
    }
}

/// `flv-mux.c.h` allocates the payload plus `OBS_OUTPUTS_FLV_TAG_OVERHEAD`
/// for the widest tag, and calls once.
#[test]
fn widest_tag_fits_the_overhead() {
    let mut packet = packet(true, &[1]);
    packet.pts = 1;
    let widest = tag_ex(&packet, H264, FRAMES, 1);
    assert_eq!(widest.len(), 1 + 25);
    assert!(widest.len() <= 1 + TAG_OVERHEAD);
}

#[test]
fn unknown_kind_writes_nothing() {
    assert!(tag_ex(&packet(true, &[1]), AV1, 3, 0).is_empty());
    assert!(tag_ex(&packet(false, &[1]), AAC, 3, 0).is_empty());
}

// AMF0, written from its specification.

fn name(name: &str) -> Vec<u8> {
    join(&[&[0, name.len() as u8], name.as_bytes()])
}

fn number(key: &str, value: f64) -> Vec<u8> {
    join(&[&name(key), &[0], &value.to_be_bytes()])
}

fn boolean(key: &str, value: bool) -> Vec<u8> {
    join(&[&name(key), &[1, u8::from(value)]])
}

const OBJECT_END: [u8; 3] = [0, 0, 9];

#[test]
fn color_metadata() {
    for (codec, fourcc, min_luminance, max_luminance, track) in [
        (AV1, b"av01", 0, 1000, 0usize),
        (H264, b"avc1", 0, 1000, 3),
        // no mastering display without a maximum
        (AV1, b"av01", 5, 0, 0),
        (AV1, b"av01", -1, -2, 1),
        (HEVC, b"hvc1", 1, 400, 0),
    ] {
        let color = FlvColor {
            bits_per_raw_sample: 10,
            transfer: 16,
            space: 2,
            min_luminance,
            max_luminance,
            primaries: 9,
        };
        let mut body = join(&[
            &[2],
            &name("colorInfo"),
            &[3],
            &name("colorConfig"),
            &[3],
            &number("bitDepth", 10.0),
            &number("colorPrimaries", 9.0),
            &number("transferCharacteristics", 16.0),
            &number("matrixCoefficients", 2.0),
            &OBJECT_END,
        ]);
        if max_luminance != 0 {
            body.extend(join(&[
                &name("hdrMdcv"),
                &[3],
                &number("maxLuminance", f64::from(max_luminance)),
                &number("minLuminance", f64::from(min_luminance)),
                &OBJECT_END,
            ]));
        }
        body.extend(OBJECT_END);

        let head = if track > 0 {
            join(&[&[0x86, 4], fourcc, &[track as u8]])
        } else {
            join(&[&[0x84], fourcc])
        };
        let data_size = ((head.len() + body.len()) as u32).to_be_bytes();
        let mut want = join(&[&[9], &data_size[1..], &[0; 7], &head, &body]);
        want.extend((want.len() as u32).to_be_bytes());

        // SAFETY: `color` is live and `out` has `capacity` bytes.
        let got = collect(|out, capacity| unsafe {
            obs_outputs_flv_color_metadata(codec, &color, track, out, capacity)
        });
        assert_eq!(got, want);
    }
}

fn meta(audio_channels: usize, encoder: &CStr) -> FlvMeta {
    FlvMeta {
        width: 64.0,
        height: 48.0,
        video_codec_id: 7.0,
        video_bitrate: 2500.0,
        frame_rate: 30.0,
        audio_bitrate: 160.0,
        audio_sample_rate: 48000.0,
        audio_channels,
        encoder: encoder.as_ptr(),
    }
}

#[test]
fn meta_data() {
    let encoder = c"obs-output module (libobs version 1.2.3)";
    for channels in 0..=8usize {
        let meta = meta(channels, encoder);
        let body = join(&[
            &[2],
            &name("@setDataFrame"),
            &[2],
            &name("onMetaData"),
            &[8, 0, 0, 0, 20],
            &number("duration", 0.0),
            &number("fileSize", 0.0),
            &number("width", 64.0),
            &number("height", 48.0),
            &number("videocodecid", 7.0),
            &number("videodatarate", 2500.0),
            &number("framerate", 30.0),
            &number("audiocodecid", 10.0),
            &number("audiodatarate", 160.0),
            &number("audiosamplerate", 48000.0),
            &number("audiosamplesize", 16.0),
            &number("audiochannels", channels as f64),
            &boolean("stereo", channels == 2),
            &boolean("2.1", channels == 3),
            // odd: four channels are both
            &boolean("3.1", channels == 4),
            &boolean("4.0", channels == 4),
            &boolean("4.1", channels == 5),
            &boolean("5.1", channels == 6),
            &boolean("7.1", channels == 8),
            &name("encoder"),
            &[2],
            &name(encoder.to_str().unwrap()),
            &OBJECT_END,
        ]);
        let size = (body.len() as u32).to_be_bytes();
        let tag_size = (body.len() as u32 + 11).to_be_bytes();
        let want = join(&[&[18], &size[1..], &[0; 7], &body, &tag_size]);

        for write_header in [false, true] {
            // SAFETY: `meta` is live and `out` has `capacity` bytes.
            let got = collect(|out, capacity| unsafe {
                obs_outputs_flv_meta_data(&meta, write_header, out, capacity)
            });
            let header: &[u8] = if write_header {
                b"FLV\x01\x05\0\0\0\x09\0\0\0\0"
            } else {
                b""
            };
            assert_eq!(got, join(&[header, &want]));
        }
    }
}

/// The two values are where `meta_data` has them in a file, 58 bytes in.
#[test]
fn file_info_replaces_the_first_two_values() {
    // SAFETY: `out` has `capacity` bytes.
    let info = |duration_ms, size| {
        collect(|out, capacity| unsafe {
            obs_outputs_flv_file_info(duration_ms, size, out, capacity)
        })
    };
    let want = join(&[
        &number("duration", 12.345),
        &number("fileSize", 4_886_718_345.0),
    ]);
    assert_eq!(info(12345, 0x1_2345_6789), want);

    let meta = meta(2, c"encoder");
    // SAFETY: `meta` is live and `out` has `capacity` bytes.
    let file =
        collect(|out, capacity| unsafe { obs_outputs_flv_meta_data(&meta, true, out, capacity) });
    assert_eq!(file[58..][..want.len()], info(0, 0));
}
