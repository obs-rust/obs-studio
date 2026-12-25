//! Tier 3: the Rust FLV writer against the original `flv-mux.c.h`
//! (`obs-c-oracle/legacy/obs-outputs-flv-mux.c`) and librtmp's AMF encoders.
//! Every byte must be the same, on fixed and on generated packets.
//!
//! Not generated, because the C has undefined behavior or stops there:
//! - a time base of 0 (division by zero), and times whose product with 1000 or
//!   whose difference overflows;
//! - codec 0, and a codec the enum does not have (`assert(0)`);
//! - an encoder string that does not fit the C's 4096-byte buffer (it then
//!   writes through NULL).
//!
//! There are no intentional differences on the rest.

use super::collect::collect;
use core::ffi::{CStr, c_char};
use core::mem::{align_of, offset_of, size_of};
use core::ptr;
use obs_c_oracle::parity::cases;
use obs_outputs::ffi::{
    FlvColor, FlvMeta, FlvPacket, obs_outputs_flv_color_metadata, obs_outputs_flv_file_info,
    obs_outputs_flv_meta_data, obs_outputs_flv_tag, obs_outputs_flv_tag_ex,
};
use proptest::prelude::*;
use std::ffi::CString;
use std::sync::{Mutex, PoisonError};

unsafe extern "C" {
    fn oracle_outputs_flv_tag(
        packet: *const FlvPacket,
        is_header: bool,
        out: *mut u8,
        capacity: usize,
    ) -> usize;
    fn oracle_outputs_flv_tag_ex(
        packet: *const FlvPacket,
        codec: u32,
        kind: u32,
        track: usize,
        out: *mut u8,
        capacity: usize,
    ) -> usize;
    fn oracle_outputs_flv_color_metadata(
        codec: u32,
        color: *const FlvColor,
        track: usize,
        out: *mut u8,
        capacity: usize,
    ) -> usize;
    fn oracle_outputs_flv_meta_data(
        meta: *const FlvMeta,
        codec: *const c_char,
        fps_num: u32,
        fps_den: u32,
        write_header: bool,
        out: *mut u8,
        capacity: usize,
    ) -> usize;
    fn oracle_outputs_flv_file_info(path: *const c_char, duration_ms: i64, size: i64) -> bool;
    fn oracle_outputs_flv_layout(index: usize) -> usize;
}

/// The oracle's `onMetaData` fixture is one static.
static META_FIXTURE: Mutex<()> = Mutex::new(());

#[test]
fn struct_layouts_match_the_header() {
    let rust = [
        size_of::<FlvPacket>(),
        align_of::<FlvPacket>(),
        offset_of!(FlvPacket, data),
        offset_of!(FlvPacket, size),
        offset_of!(FlvPacket, pts),
        offset_of!(FlvPacket, dts),
        offset_of!(FlvPacket, timebase_den),
        offset_of!(FlvPacket, dts_offset),
        offset_of!(FlvPacket, video),
        offset_of!(FlvPacket, keyframe),
        size_of::<FlvColor>(),
        align_of::<FlvColor>(),
        offset_of!(FlvColor, bits_per_raw_sample),
        offset_of!(FlvColor, transfer),
        offset_of!(FlvColor, space),
        offset_of!(FlvColor, min_luminance),
        offset_of!(FlvColor, max_luminance),
        offset_of!(FlvColor, primaries),
        size_of::<FlvMeta>(),
        align_of::<FlvMeta>(),
        offset_of!(FlvMeta, width),
        offset_of!(FlvMeta, height),
        offset_of!(FlvMeta, video_codec_id),
        offset_of!(FlvMeta, video_bitrate),
        offset_of!(FlvMeta, frame_rate),
        offset_of!(FlvMeta, audio_bitrate),
        offset_of!(FlvMeta, audio_sample_rate),
        offset_of!(FlvMeta, audio_channels),
        offset_of!(FlvMeta, encoder),
    ];
    // SAFETY: the oracle only reads its table; past the end it returns SIZE_MAX.
    let original: Vec<usize> = (0..)
        .map(|index| unsafe { oracle_outputs_flv_layout(index) })
        .take_while(|&value| value != usize::MAX)
        .collect();
    assert_eq!(rust.as_slice(), original);
}

/// Both sides' tags of one packet.
fn tags(packet: &FlvPacket, is_header: bool) -> (Vec<u8>, Vec<u8>) {
    // SAFETY: `packet` borrows a live payload and `out` has `capacity` bytes.
    unsafe {
        (
            collect(|out, capacity| obs_outputs_flv_tag(packet, is_header, out, capacity)),
            collect(|out, capacity| oracle_outputs_flv_tag(packet, is_header, out, capacity)),
        )
    }
}

fn tags_ex(packet: &FlvPacket, codec: u32, kind: u32, track: usize) -> (Vec<u8>, Vec<u8>) {
    let mut packet = *packet;
    // a sequence start or end has no offset in the original's API
    if kind != 1 {
        packet.dts_offset = 0;
    }
    // SAFETY: `packet` borrows a live payload and `out` has `capacity` bytes.
    unsafe {
        (
            collect(|out, capacity| {
                obs_outputs_flv_tag_ex(&packet, codec, kind, track, out, capacity)
            }),
            collect(|out, capacity| {
                oracle_outputs_flv_tag_ex(&packet, codec, kind, track, out, capacity)
            }),
        )
    }
}

fn colors(codec: u32, color: &FlvColor, track: usize) -> (Vec<u8>, Vec<u8>) {
    // SAFETY: `color` is live and `out` has `capacity` bytes.
    unsafe {
        (
            collect(|out, capacity| {
                obs_outputs_flv_color_metadata(codec, color, track, out, capacity)
            }),
            collect(|out, capacity| {
                oracle_outputs_flv_color_metadata(codec, color, track, out, capacity)
            }),
        )
    }
}

/// Every kind of tag for every edge of the time, size and track fields.
#[test]
fn fixed_packets_match_oracle() {
    let payload: Vec<u8> = (0..=255).collect();
    let times = [
        0,
        1,
        -1,
        999,
        0xff_ffff,
        0x100_0000,
        0x7fff_ffff,
        -0x7fff_ffff,
    ];
    for video in [false, true] {
        for size in [0, 1, 250, 251, 256] {
            for dts in times {
                for ct_offset in [0, 1, -1, 0x80_0000] {
                    let packet = FlvPacket {
                        data: payload.as_ptr(),
                        size,
                        pts: dts + ct_offset,
                        dts,
                        timebase_den: 1000,
                        dts_offset: 0,
                        video,
                        keyframe: dts & 1 == 0,
                    };
                    for is_header in [false, true] {
                        let (rust, original) = tags(&packet, is_header);
                        assert_eq!(rust, original, "{packet:?} header {is_header}");
                    }
                    for codec in 1..=if video { 3 } else { 1 } {
                        for kind in 0..=if video { 2 } else { 1 } {
                            for track in [0, 1, 255, 256] {
                                let (rust, original) = tags_ex(&packet, codec, kind, track);
                                assert_eq!(rust, original, "{packet:?} {codec} {kind} {track}");
                            }
                        }
                    }
                }
            }
        }
    }
}

fn time() -> impl Strategy<Value = i64> {
    prop_oneof![
        4 => -5_000i64..5_000_000,
        2 => -0x3fff_ffffi64..0x3fff_ffff,
        // the milliseconds are cut to 32 bits
        1 => -(1i64 << 52)..(1i64 << 52),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases(2048)))]

    #[test]
    fn generated_packets_match_oracle(
        payload in prop::collection::vec(any::<u8>(), 0..600),
        null in prop::bool::weighted(0.05),
        dts in time(),
        ct_offset in prop_oneof![Just(0i64), -200_000i64..200_000],
        timebase_den in prop_oneof![
            Just(1000i32), Just(48000), Just(44100), Just(60000), 1i32..200_000,
        ],
        dts_offset in prop_oneof![Just(0i32), -10_000i32..10_000, -0x3fff_ffffi32..0x3fff_ffff],
        (video, keyframe, is_header) in any::<(bool, bool, bool)>(),
        (codec, kind) in (1u32..=3, 0u32..=2),
        track in prop_oneof![Just(0usize), 1usize..8, any::<usize>()],
    ) {
        let mut packet = FlvPacket {
            data: if null { ptr::null() } else { payload.as_ptr() },
            size: payload.len(),
            pts: dts + ct_offset,
            dts,
            timebase_den,
            dts_offset,
            video,
            keyframe,
        };
        // Only a time that stays in 32 bits has a defined difference in C.
        let ms = |value: i64| i64::from((value * 1000 / i64::from(timebase_den)) as i32);
        let in_range = |value: i64| i32::try_from(value).is_ok();
        prop_assume!(in_range(ms(packet.pts) - ms(dts)));
        if !in_range(ms(dts) - i64::from(dts_offset)) {
            packet.dts_offset = 0;
        }

        let (rust, original) = tags(&packet, is_header);
        prop_assert_eq!(rust, original);
        let (codec, kind) = if video { (codec, kind) } else { (1, kind.min(1)) };
        let (rust, original) = tags_ex(&packet, codec, kind, track);
        prop_assert_eq!(rust, original);
    }

    #[test]
    fn color_metadata_matches_oracle(
        codec in 1u32..=3,
        (bits_per_raw_sample, transfer, space) in any::<(i32, i32, i32)>(),
        primaries in any::<u8>(),
        min_luminance in any::<i32>(),
        max_luminance in prop_oneof![Just(0i32), any::<i32>()],
        track in prop_oneof![Just(0usize), 1usize..8, any::<usize>()],
    ) {
        let color = FlvColor {
            bits_per_raw_sample, transfer, space, min_luminance, max_luminance, primaries,
        };
        let (rust, original) = colors(codec, &color, track);
        prop_assert_eq!(rust, original);
    }

    #[test]
    fn meta_data_matches_oracle(
        (width, height, sample_rate) in any::<(u32, u32, u32)>(),
        codec in 0usize..4,
        (video_bitrate, audio_bitrate) in (any::<u64>(), any::<u64>()),
        (fps_num, fps_den) in (any::<u32>(), 1u32..),
        audio_channels in 0usize..=9,
        version in prop::collection::vec(1u8.., 0..300),
        write_header in any::<bool>(),
    ) {
        // the codec ids flv-mux.c.h's shim looks up; any other codec is 0
        let (codec, video_codec_id) = [
            (c"h264", 7.0),
            (c"av1", f64::from(u32::from_be_bytes(*b"av01"))),
            (c"hevc", f64::from(u32::from_be_bytes(*b"hvc1"))),
            (c"vp9", 0.0),
        ][codec];
        let encoder = [b"obs-output module (libobs version ", &version[..], b")"].concat();
        let encoder = CString::new(encoder).unwrap();
        let version = CString::new(version).unwrap();
        let mut meta = FlvMeta {
            width: f64::from(width),
            height: f64::from(height),
            video_codec_id,
            video_bitrate: f64::from_bits(video_bitrate),
            frame_rate: f64::from(fps_num) / f64::from(fps_den),
            audio_bitrate: f64::from_bits(audio_bitrate),
            audio_sample_rate: f64::from(sample_rate),
            audio_channels,
            encoder: encoder.as_ptr(),
        };
        // SAFETY: `meta` and its string are live and `out` has `capacity` bytes.
        let rust = collect(|out, capacity| unsafe {
            obs_outputs_flv_meta_data(&meta, write_header, out, capacity)
        });
        meta.encoder = version.as_ptr();
        let original = original_meta_data(&meta, codec, (fps_num, fps_den), write_header);
        prop_assert_eq!(rust, original);
    }
}

fn original_meta_data(
    meta: &FlvMeta,
    codec: &CStr,
    fps: (u32, u32),
    write_header: bool,
) -> Vec<u8> {
    let _fixture = META_FIXTURE.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: `meta` and its string are live, `out` has `capacity` bytes, and
    // the lock makes this the only user of the oracle's fixture.
    collect(|out, capacity| unsafe {
        oracle_outputs_flv_meta_data(
            meta,
            codec.as_ptr(),
            fps.0,
            fps.1,
            write_header,
            out,
            capacity,
        )
    })
}

/// The original patches a file; the shim writes the Rust bytes at the same
/// offset (`OBS_OUTPUTS_FLV_FILE_INFO_OFFSET`).
#[test]
fn file_info_matches_oracle() {
    const OFFSET: usize = 58;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("file_info.flv");
    let c_path = CString::new(path.to_str().unwrap()).unwrap();
    let edges = [0, 1, -1, 999, 12345, i64::MAX, i64::MIN, (1 << 53) + 1];
    for duration_ms in edges {
        for size in edges {
            let mut want = vec![0xeeu8; 128];
            std::fs::write(&path, &want).unwrap();
            // SAFETY: `out` has `capacity` bytes.
            let info = collect(|out, capacity| unsafe {
                obs_outputs_flv_file_info(duration_ms, size, out, capacity)
            });
            want[OFFSET..][..info.len()].copy_from_slice(&info);
            // SAFETY: `c_path` is a NUL-terminated path to a file of ours.
            assert!(unsafe { oracle_outputs_flv_file_info(c_path.as_ptr(), duration_ms, size) });
            assert_eq!(std::fs::read(&path).unwrap(), want);
        }
    }
}
