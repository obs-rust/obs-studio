//! Tier 1 for the HEVC decoder configuration record: the cases of the cmocka
//! test `test_rtmp_codec_bytes.c`, through the C ABI, and the ABI's own rules.
//!
//! Cases named "odd" are characterized, not endorsed.

use super::bit_writer::BitWriter;
use super::collect::{HEADER_OVERHEAD, collect_hevc_header};
use core::ptr;
use obs_outputs::ffi::obs_outputs_hevc_header;
use obs_outputs::hevc::{NoRecord, OVERHEAD, Refusal, configuration_record};

/// The first frames of a 128x128 test pattern from four encoder setups: x265
/// main, x265 main 10 with HDR10 metadata and HRD parameters, x265 4:4:4 with
/// default scaling lists, and Kvazaar with tiles.
pub const STREAMS: [(&str, &[u8]); 4] = [
    ("main", include_bytes!("streams/x265_main.hevc")),
    ("hrd hdr10", include_bytes!("streams/x265_hrd_hdr10.hevc")),
    ("4:4:4", include_bytes!("streams/x265_444_scaling.hevc")),
    ("tiles", include_bytes!("streams/kvazaar_tiles.hevc")),
];

fn record(data: &[u8]) -> (usize, Option<Vec<u8>>) {
    collect_hevc_header(data, obs_outputs_hevc_header)
}

/// The units of a stream, each with its start code.
fn all_units(stream: &[u8]) -> Vec<&[u8]> {
    let mut starts: Vec<usize> = (0..stream.len() - 3)
        .filter(|&at| stream[at..].starts_with(&[0, 0, 1]))
        // a zero in front belongs to the start code
        .map(|at| at - usize::from(at > 0 && stream[at - 1] == 0))
        .collect();
    starts.push(stream.len());
    starts
        .windows(2)
        .map(|pair| &stream[pair[0]..pair[1]])
        .collect()
}

/// The units before the first slice, each with its start code.
pub fn header_units(stream: &[u8]) -> Vec<&[u8]> {
    let mut units = all_units(stream);
    let slice = units.iter().position(|unit| kind(unit) < 32).unwrap();
    units.truncate(slice);
    units
}

/// A unit without its start code.
fn bare(unit: &[u8]) -> &[u8] {
    let one = unit.iter().position(|&byte| byte == 1).unwrap();
    &unit[one + 1..]
}

fn kind(unit: &[u8]) -> u8 {
    bare(unit)[0] >> 1
}

/// The record of `units` behind the fields `head`, as ISO/IEC 14496-15 has it.
fn expected(head: &[u8], units: &[&[u8]]) -> Vec<u8> {
    let mut out = head.to_vec();
    out.push(0);
    for (wanted, complete) in [(32, 0x80), (33, 0x80), (34, 0x80), (39, 0), (40, 0)] {
        let of_kind: Vec<_> = units.iter().filter(|unit| kind(unit) == wanted).collect();
        if of_kind.is_empty() {
            continue;
        }
        out[head.len()] += 1;
        out.push(complete | wanted);
        out.extend_from_slice(&(of_kind.len() as u16).to_be_bytes());
        for unit in of_kind {
            out.extend_from_slice(&(bare(unit).len() as u16).to_be_bytes());
            out.extend_from_slice(bare(unit));
        }
    }
    out
}

const MAIN: [u8; 22] = [
    1, 0x01, 0x60, 0, 0, 0, 0x90, 0, 0, 0, 0, 0, 0x1e, 0xf0, 0, 0xfc, 0xfd, 0xf8, 0xf8, 0, 0, 0x0f,
];

/// The fields are the ones FFmpeg 7's MP4 muxer writes for the same streams.
#[test]
fn recorded_streams() {
    let mut hdr10 = MAIN;
    hdr10[1..3].copy_from_slice(&[0x02, 0x20]);
    hdr10[12] = 0x3c;
    hdr10[17..19].copy_from_slice(&[0xfa, 0xfa]);
    let mut range_extensions = MAIN;
    range_extensions[1..3].copy_from_slice(&[0x04, 0x08]);
    range_extensions[6..8].copy_from_slice(&[0x9e, 0x08]);
    range_extensions[16] = 0xff;
    range_extensions[21] = 0x13;
    let mut tiles = MAIN;
    tiles[6] = 0x80;
    tiles[12] = 0xba;
    tiles[21] = 0x13;

    for ((name, stream), head) in STREAMS.iter().zip([MAIN, hdr10, range_extensions, tiles]) {
        let units = header_units(stream);
        let want = expected(&head, &units);
        assert_eq!(record(&units.concat()).1, Some(want), "{name}");
        // slices are left out; a later key frame repeats the parameter sets
        let want = expected(&head, &all_units(stream));
        assert_eq!(record(stream).1, Some(want), "{name}");
    }
}

/// Data without a start code is a record already, whatever it is.
#[test]
fn data_without_start_code_is_copied() {
    for data in [
        &[][..],
        &[1],
        &MAIN,
        &[0, 0, 1],
        &[0, 0, 0, 1],
        &[0, 0, 2, 1, 1, 1],
    ] {
        assert_eq!(record(data), (data.len(), Some(data.to_vec())), "{data:?}");
    }
    let mut has_header = false;
    // SAFETY: NULL is allowed for no data and no buffer.
    let size =
        unsafe { obs_outputs_hevc_header(ptr::null(), 0, ptr::null_mut(), 0, &raw mut has_header) };
    assert_eq!((size, has_header), (0, true));
}

/// 4 or 5 bytes with a start code hold no unit.
#[test]
fn short_data_has_no_record() {
    assert_eq!(record(&[0, 0, 1, 0x40]), (0, None));
    assert_eq!(record(&[0, 0, 1, 0x40, 1]), (0, None));
    assert_eq!(record(&[0, 0, 0, 1, 0x40]), (0, None));
}

/// Odd: without a record, the result is the size of the units with a 4-byte
/// length each, not 0.
#[test]
fn missing_parameter_set_has_no_record() {
    let units = header_units(STREAMS[0].1);
    for left_out in 32..=34 {
        let rest: Vec<_> = units
            .iter()
            .copied()
            .filter(|unit| kind(unit) != left_out)
            .collect();
        let size = rest.iter().map(|unit| 4 + bare(unit).len()).sum();
        assert_eq!(record(&rest.concat()), (size, None));
    }
}

/// 16 VPS, 16 SPS and 64 PPS are the most a record can have.
#[test]
fn parameter_set_counts() {
    let units = header_units(STREAMS[0].1);
    for (index, max) in [16, 16, 64].into_iter().enumerate() {
        let mut many = units.clone();
        many.splice(index..index, vec![units[index]; max - 1]);
        assert_eq!(record(&many.concat()).1, Some(expected(&MAIN, &many)));
        many.insert(index, units[index]);
        assert_eq!(record(&many.concat()).1, None);
    }
}

/// Units come out by type; within a type they keep their order.
#[test]
fn units_are_sorted_by_type() {
    let units = header_units(STREAMS[0].1);
    let suffix_sei = [0, 0, 1, 40 << 1, 1, 7, 8, 9];
    let other = [0, 0, 1, 35 << 1, 1, 0x50];
    let shuffled = [&suffix_sei, units[2], &other, units[1], units[0]];
    let want = expected(&MAIN, &shuffled);
    assert_eq!(record(&shuffled.concat()).1, Some(want));
}

/// A minimal SPS by hand, with a VUI that has only bitstream restrictions, and
/// optional HRD parameters.
fn sps(short_term_sets: u32, hrd: &[u32], segmentation: u32) -> Vec<u8> {
    let write_hrd = |w: &mut BitWriter| hrd.iter().for_each(|&bit| w.bits(1, bit));
    let write_hrd: Option<&dyn Fn(&mut BitWriter)> = match hrd {
        [] => None,
        _ => Some(&write_hrd),
    };
    sps_with_hrd(0, short_term_sets, write_hrd, segmentation)
}

/// The same for `sub_layers` more than one. Only an HRD can need escapes.
pub fn sps_with_hrd(
    sub_layers: u32,
    short_term_sets: u32,
    hrd: Option<&dyn Fn(&mut BitWriter)>,
    segmentation: u32,
) -> Vec<u8> {
    let mut w = BitWriter::default();
    w.bytes = vec![0, 0, 1, 33 << 1, 1];
    w.bits(8, sub_layers << 1 | 1); // nested
    w.bits(8, 0x01);
    w.bits(32, 0x6000_0000);
    w.bits(32, 0x9000_0000);
    w.bits(24, 93);
    if sub_layers > 0 {
        w.bits(16, 0); // no profile or level of their own
    }
    for value in [0, 1, 128, 128] {
        w.ue(value); // id, chroma format, width, height
    }
    w.flag(false);
    for value in [0, 0, 4] {
        w.ue(value); // bit depths, picture order count
    }
    w.flag(sub_layers == 0); // else one ordering for all layers
    for value in [1, 0, 0, 0, 3, 0, 3, 0, 0] {
        w.ue(value); // reordering and block sizes
    }
    w.bits(4, 0); // scaling list, amp, sao, pcm
    w.ue(short_term_sets);
    for _ in 0..short_term_sets.min(1) {
        w.ue(0);
        w.ue(0);
    }
    w.bits(3, 0); // long-term pictures, temporal mvp, smoothing
    w.flag(true); // vui
    w.bits(8, 0);
    w.flag(hrd.is_some());
    if let Some(write_hrd) = hrd {
        // no zeros that would look like an escaped start code
        w.bits(32, 0x5555_5555);
        w.bits(32, 0x5555_5555);
        w.flag(false);
        w.flag(true);
        write_hrd(&mut w);
    }
    w.flag(true);
    w.bits(3, 0);
    for value in [segmentation, 0, 0, 0, 0] {
        w.ue(value);
    }
    w.flag(false);
    w.trailing_bits();
    w.bytes
}

fn pps(tiles: bool, entropy_coding_sync: bool) -> Vec<u8> {
    let mut w = BitWriter::default();
    w.bytes = vec![0, 0, 1, 34 << 1, 1];
    w.bits(2, 3); // ids
    w.bits(7, 0);
    w.bits(3, 7); // reference counts, qp
    w.bits(3, 0);
    w.bits(2, 3); // chroma qp offsets
    w.bits(4, 0);
    w.flag(tiles);
    w.flag(entropy_coding_sync);
    w.trailing_bits();
    w.bytes
}

/// `min_spatial_segmentation_idc` and the parallelism type of a record.
fn parallelism(sps: &[u8], pps: &[u8]) -> (u16, u8) {
    let vps = header_units(STREAMS[0].1)[0];
    let record = record(&[vps, sps, pps].concat()).1.unwrap();
    (
        u16::from_be_bytes([record[13], record[14]]) & 0xfff,
        record[15] & 3,
    )
}

/// The parallelism type counts only with a spatial segmentation. It is written
/// into 12 bits, and 4096 is the largest, so 4096 looks like none.
#[test]
fn parallelism_type() {
    let types = [
        (false, false, 1),
        (true, false, 2),
        (false, true, 3),
        (true, true, 0),
    ];
    for (tiles, entropy_coding_sync, want) in types {
        let pps = pps(tiles, entropy_coding_sync);
        assert_eq!(parallelism(&sps(1, &[], 5), &pps), (5, want));
        assert_eq!(parallelism(&sps(1, &[], 4096), &pps), (0, want));
        assert_eq!(parallelism(&sps(1, &[], 4097), &pps), (0, 0));
        assert_eq!(parallelism(&sps(1, &[], 0), &pps), (0, 0));
    }
}

/// `fixed_pic_rate_general_flag` implies the flag within the coded video
/// sequence (H.265 E.3.2), so `elemental_duration` follows it. The C reads
/// `low_delay_hrd_flag` there, and everything behind it is off (#7863).
#[test]
fn general_picture_rate() {
    let pps = pps(false, false);
    // no NAL or VCL parameters; the flag within the sequence set, duration 1,
    // one buffer
    let within = [0, 0, 0, 1, 1, 1];
    assert_eq!(parallelism(&sps(1, &within, 5), &pps), (5, 1));
    // the general flag, duration 2 (010), one buffer
    let general = [0, 0, 1, 0, 1, 0, 1];
    assert_eq!(parallelism(&sps(1, &general, 5), &pps), (5, 1));
}

/// A value out of range refuses the whole header.
#[test]
fn malformed_sps_has_no_record() {
    let units = header_units(STREAMS[0].1);
    let sps = sps(65, &[], 0);
    let data = [units[0], &sps, units[2]].concat();
    let size = 12 + bare(units[0]).len() + bare(&sps).len() + bare(units[2]).len();
    assert_eq!(record(&data), (size, None));
    assert_eq!(
        configuration_record(&data),
        Err(NoRecord {
            size,
            refusal: Refusal::Malformed
        })
    );
}

/// A cut SPS makes the C read past its buffer. The Rust refuses it, and always
/// comes to an end.
#[test]
fn cut_sps_is_refused() {
    let units = header_units(STREAMS[0].1);
    let sps = &units[1][..20];
    let data = [units[0], sps, units[2]].concat();
    let refused = configuration_record(&data).unwrap_err();
    assert_eq!(refused.refusal, Refusal::Undefined);
    assert_eq!(record(&data).0, refused.size);
}

#[test]
fn overhead_is_enough() {
    const { assert!(OVERHEAD <= HEADER_OVERHEAD) };
    // all five arrays, with 3-byte start codes
    let units: Vec<_> = header_units(STREAMS[0].1)[..3]
        .iter()
        .flat_map(|unit| [&[0, 0, 1], bare(unit)].concat())
        .chain([0, 0, 1, 39 << 1, 1, 9, 0, 0, 1, 40 << 1, 1, 9])
        .collect();
    let size = record(&units).1.unwrap().len();
    assert_eq!(size, units.len() - 5 + OVERHEAD);
}
