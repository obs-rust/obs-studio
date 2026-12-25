//! Tier 1 for the AV1 record and packet rewriting: the cases of the cmocka
//! test `test_rtmp_codec_bytes.c`, through the C ABI, and the ABI's own rules.
//!
//! Cases named "odd" are characterized, not endorsed.

use super::collect::{collect_av1_header, collect_av1_packet};
use core::ptr;
use obs_outputs::ffi::{obs_outputs_av1_header, obs_outputs_av1_packet};

/// The first frames of a 128x128 test pattern from six encoder setups:
/// SVT-AV1 main, rav1e with HDR10 colors, and libaom high 4:4:4 10-bit,
/// professional 4:2:2 12-bit, monochrome, and an sRGB still picture.
pub const STREAMS: [(&str, &[u8]); 6] = [
    ("main", include_bytes!("streams/svt_main.obu")),
    ("hdr10", include_bytes!("streams/rav1e_hdr.obu")),
    ("4:4:4 10", include_bytes!("streams/aom_high_444_10.obu")),
    ("4:2:2 12", include_bytes!("streams/aom_pro_422_12.obu")),
    ("mono", include_bytes!("streams/aom_mono.obu")),
    ("srgb still", include_bytes!("streams/aom_srgb_still.obu")),
];

/// The sequence header OBU of the first stream.
const SEQUENCE: [u8; 12] = [0x0a, 0x0a, 0, 0, 0, 3, 0x37, 0xff, 0xe2, 0x57, 0xc8, 0x02];
/// Its record: main profile, level 2.0, 4:2:0.
const RECORD: [u8; 4] = [0x81, 0, 0x0c, 0];

fn header(data: &[u8]) -> Option<Vec<u8>> {
    collect_av1_header(data, obs_outputs_av1_header)
}

fn packet(data: &[u8]) -> (Vec<u8>, bool, i32) {
    collect_av1_packet(data, false, 0, obs_outputs_av1_packet)
}

/// An OBU. The low 2 bits of `size_field` pick its size field: none, as short
/// as possible, one byte longer, or 8 bytes. Bit 2 adds an extension byte.
pub fn obu(kind: u8, payload: &[u8], size_field: u8) -> Vec<u8> {
    let has_extension = size_field & 4 != 0;
    let has_size = size_field & 3 != 0;
    let mut out = vec![kind << 3 | u8::from(has_extension) << 2 | u8::from(has_size) << 1];
    out.extend(has_extension.then_some(0x48));
    let mut size = payload.len();
    let shortest = 1 + (size.max(1).ilog2() / 7) as usize;
    let bytes = [0, shortest, shortest + 1, 8][usize::from(size_field & 3)];
    for i in 0..bytes {
        out.push((size & 0x7f) as u8 | u8::from(i + 1 < bytes) << 7);
        size >>= 7;
    }
    out.extend_from_slice(payload);
    out
}

/// `stream` cut before each temporal delimiter: the packets of an encoder.
pub fn temporal_units(stream: &[u8]) -> Vec<&[u8]> {
    const DELIMITER: [u8; 2] = [0x12, 0];
    let mut starts = Vec::new();
    let mut at = 0;
    while at < stream.len() {
        if stream[at..].starts_with(&DELIMITER) {
            starts.push(at);
        }
        // every OBU here has a size field and no extension
        let mut size = 0;
        let mut shift = 0;
        loop {
            at += 1;
            size |= usize::from(stream[at] & 0x7f) << shift;
            shift += 7;
            if stream[at] & 0x80 == 0 {
                break;
            }
        }
        at += 1 + size;
    }
    starts.push(stream.len());
    starts
        .windows(2)
        .map(|pair| &stream[pair[0]..pair[1]])
        .collect()
}

/// The records are the ones FFmpeg 7's MP4 muxer writes for the same streams.
#[test]
fn recorded_stream_headers() {
    let records = [
        RECORD,
        [0x81, 0x1f, 0x4c, 0],
        [0x81, 0x20, 0x40, 0],
        [0x81, 0x40, 0x68, 0],
        [0x81, 0, 0x1c, 0],
        [0x81, 0x20, 0, 0],
    ];
    for ((name, stream), record) in STREAMS.iter().zip(records) {
        let sequence = &stream[2..][..2 + usize::from(stream[3])];
        let want = [&record[..], sequence].concat();
        assert_eq!(header(sequence).as_ref(), Some(&want), "{name}");
        assert_eq!(header(temporal_units(stream)[0]), Some(want), "{name}");
    }
}

/// An output drops the temporal delimiter and rates the packet.
#[test]
fn recorded_stream_packets() {
    let (still, video) = STREAMS.split_last().unwrap();
    // odd: its frame header does not have the bits that are read as the type
    let kept = &still.1[2..];
    assert_eq!(packet(still.1), (kept.to_vec(), false, 3));

    for (name, stream) in video {
        for (i, unit) in temporal_units(stream).into_iter().enumerate() {
            let (kept, keyframe, priority) = packet(unit);
            assert_eq!(kept, unit[2..], "{name} {i}");
            assert_eq!(keyframe, i == 0, "{name} {i}");
            // 0: the unit only shows a frame that an earlier one has
            let first = kept[0] >> 3 & 15;
            let shows_existing = first == 3 && kept[2] & 0x80 != 0;
            let rated = if keyframe { 3..=3 } else { 1..=2 };
            if shows_existing {
                assert_eq!(priority, 0, "{name} {i}");
            } else {
                assert!(rated.contains(&priority), "{name} {i}: {priority}");
            }
        }
    }
}

/// A version 1 record is copied; one that is too short or of another version
/// is refused.
#[test]
fn record_is_copied() {
    let record = [&RECORD[..], &SEQUENCE].concat();
    assert_eq!(header(&record), Some(record.clone()));
    assert_eq!(header(&RECORD), Some(RECORD.to_vec()));
    assert_eq!(header(&RECORD[..3]), None);
    assert_eq!(header(&[0x82, 0, 0x0c, 0]), None);
}

/// The last metadata OBU goes behind the sequence header, wherever it was.
#[test]
fn metadata_follows_the_sequence_header() {
    let first = obu(5, &[1, 2, 3], 1);
    let last = obu(5, &[4, 5], 2);
    let data = [&first, &SEQUENCE[..], &obu(15, &[0; 5], 1), &last].concat();
    let want = [&RECORD[..], &SEQUENCE, &last].concat();
    assert_eq!(header(&data), Some(want));
}

#[test]
fn invalid_data_has_no_header() {
    let sequence = &SEQUENCE[..];
    let empty_metadata = obu(5, &[], 1);
    let empty_sequence = obu(1, &[], 1);
    let zeros = obu(1, &[0; 10], 1);
    let mut longer = SEQUENCE;
    longer[11] = 0x01; // the trailing bit one bit later
    let mut shorter = SEQUENCE;
    shorter[11] = 0x04;
    let mut forbidden = SEQUENCE;
    forbidden[0] = 0x8a; // bit 7 makes it a record of version 10
    for data in [
        &[],
        &empty_metadata,
        &empty_sequence,
        &zeros,
        &longer,
        &shorter,
        &forbidden,
        &SEQUENCE[..11],
        &obu(6, &[0x10], 1),
        &[sequence, sequence].concat(),
        &[sequence, &empty_metadata].concat(),
        // an OBU that is not all there
        &[sequence, &[0x32, 5, 0]].concat(),
        &[sequence, &[0x32]].concat(),
        &[sequence, &[0x36]].concat(),
        &[sequence, &[0xb2, 0]].concat(),
    ] as [&[u8]; 15]
    {
        assert_eq!(header(data), None, "{data:02x?}");
    }
}

/// The C does not return from this one (#7865).
#[test]
fn sequence_header_cut_in_the_timing_info() {
    let mut payload = vec![0x04, 0, 0, 0, 0, 0, 0, 0, 0x02];
    assert_eq!(header(&obu(1, &payload, 1)), None);
    payload.extend([0; 4]);
    assert_eq!(header(&obu(1, &payload, 1)), None);
}

/// Temporal delimiters, redundant frame headers and tile lists are dropped.
#[test]
fn dropped_obus() {
    let payload = [0x10, 1, 2];
    for kind in 0..16 {
        let obu = obu(kind, &payload, 5);
        let kept = !matches!(kind, 2 | 7 | 8);
        assert_eq!(packet(&obu).0.is_empty(), !kept, "{kind}");
        let around = [&SEQUENCE[..], &obu, &SEQUENCE].concat();
        let want = if kept {
            around.clone()
        } else {
            SEQUENCE.repeat(2)
        };
        assert_eq!(packet(&around).0, want, "{kind}");
    }
    assert_eq!(packet(&[]), (vec![], false, 0));
}

/// Everything from the first OBU that is not all there is dropped.
#[test]
fn cut_packet() {
    let frame = obu(6, &[0x10, 1, 2, 3], 1);
    for len in 0..frame.len() {
        let data = [&SEQUENCE[..], &frame[..len]].concat();
        assert_eq!(packet(&data), (SEQUENCE.to_vec(), false, 0), "{len}");
    }
    let invalid = [&frame[..], &[0x80], &frame].concat();
    assert_eq!(packet(&invalid), (frame, true, 3));
}

/// `show_existing_frame`, `frame_type` and `show_frame`.
#[test]
fn frame_priorities() {
    let rated = [
        (0x00, true, 3), // key frame
        (0x10, true, 3),
        (0x20, false, 2), // inter frame, not shown
        (0x30, false, 1), // inter frame, shown
        (0x40, false, 3), // intra-only frame
        (0x50, false, 3),
        (0x60, false, 2), // switch frame
        (0x70, false, 2),
        (0x80, false, 0), // an existing frame again
        (0xff, false, 0),
    ];
    for (byte, keyframe, priority) in rated {
        for kind in [3, 6] {
            let data = obu(kind, &[byte, 0xff], 1);
            assert_eq!(
                packet(&data),
                (data.clone(), keyframe, priority),
                "{byte:#x}"
            );
        }
        // a tile group has no frame header
        assert_eq!(packet(&obu(4, &[byte], 1)).2, 0);
    }
    // the first rated frame decides
    let two = [obu(6, &[0x80], 1), obu(6, &[0x30], 1), obu(6, &[0x10], 1)].concat();
    assert_eq!(packet(&two), (two.clone(), false, 1));
}

/// Odd: a priority from the encoder stays, and then a key frame does not set
/// `keyframe` either.
#[test]
fn encoder_priority_stays() {
    let key = obu(6, &[0x10], 1);
    for (keyframe, priority) in [(false, 2), (true, 2), (false, -1)] {
        assert_eq!(
            collect_av1_packet(&key, keyframe, priority, obs_outputs_av1_packet),
            (key.clone(), keyframe, priority)
        );
    }
}

/// Odd: a frame without a payload is rated by the first byte behind it.
#[test]
fn empty_frame() {
    let empty = obu(6, &[], 1);
    // 0x22: inter frame, not shown
    let data = [&empty[..], &obu(4, &[0xff], 1)].concat();
    assert_eq!(packet(&data), (data.clone(), false, 2));
    assert_eq!(packet(&empty), (empty, false, 0));
}

#[test]
fn null_data() {
    let (mut keyframe, mut priority) = (true, 0);
    let out = ptr::null_mut();
    // SAFETY: NULL is allowed for no data and no buffer.
    unsafe {
        assert_eq!(obs_outputs_av1_header(ptr::null(), 0, out, 0), 0);
        let size =
            obs_outputs_av1_packet(ptr::null(), 0, &raw mut keyframe, &raw mut priority, out, 0);
        assert_eq!((size, keyframe, priority), (0, true, 0));
    }
}
