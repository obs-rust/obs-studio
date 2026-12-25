//! Tier 3: the Rust protocol against the C structs of `ffmpeg-mux.h` and the
//! helper's original `safe_read()` (`obs-c-oracle/legacy/ffmpeg-mux-safe-read.h`).
//!
//! Intentional differences, all on input that no plugin sends. The property
//! test expects each one exactly there, and equality everywhere else:
//!
//! 1. A header cut off part way is an error. The C took it for the end of the
//!    recording and exited 0.
//! 2. A type other than 0, 1 and 2 is an error. The C took it for audio.
//! 3. A file name above `MAX_FILE_NAME` is an error. The C allocated
//!    `size + 1` bytes, which is 0 for `UINT32_MAX`, and wrote past them.
//! 4. An audio track of 2^31 or more is an error. The C compared it as a
//!    negative `int` and indexed far outside its stream array.
//! 5. A codec header for a track the recording does not have, or with the
//!    file change type, is an error. The C wrote outside its header array
//!    (Tier 1, `a_codec_header_must_name_a_track_of_the_recording`).
//! 6. A codec header above `MAX_PAYLOAD` is an error. The C stored its size
//!    as a negative `int`. Packets had this limit in C already, applied after
//!    the header read (`prepare_packet_buffer()`).
//! 7. A `keyframe` byte above 1 is a keyframe. Reading it as a C `bool` is
//!    undefined, so the oracle never sees one.

use super::Pipe;
use core::mem::{align_of, offset_of, size_of};
use obs_mux_protocol::message::{
    INFO_SIZE, MAX_FILE_NAME, MAX_PAYLOAD, PacketInfo, PacketType, ProtocolError,
};
use obs_mux_protocol::reader::{Fill, fill, read_packet};
use proptest::prelude::*;

/// `struct ffm_packet_info`, to compare with what the oracle read.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct FfmPacketInfo {
    pts: i64,
    dts: i64,
    size: u32,
    index: u32,
    kind: u32,
    keyframe: bool,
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

#[repr(C)]
struct OracleStream {
    data: *const u8,
    size: usize,
    pos: usize,
    chunk: usize,
}

unsafe extern "C" {
    fn oracle_mux_layout(out: *mut usize);
    fn oracle_mux_types(out: *mut usize);
    fn oracle_mux_encode(
        pts: i64,
        dts: i64,
        size: u32,
        index: u32,
        kind: u32,
        keyframe: bool,
        out: *mut u8,
    );
    fn oracle_mux_read_info(stream: *mut OracleStream, info: *mut FfmPacketInfo) -> bool;
    fn oracle_mux_read_payload(stream: *mut OracleStream, data: *mut u8, size: u32) -> bool;
}

#[test]
fn layout_matches_the_c_struct_on_this_platform() {
    let mut layout = [0usize; 8];
    let mut types = [0usize; 5];
    // SAFETY: the arrays hold the 8 and 5 values the oracle writes.
    unsafe {
        oracle_mux_layout(layout.as_mut_ptr());
        oracle_mux_types(types.as_mut_ptr());
    }
    assert_eq!(
        layout,
        [
            size_of::<FfmPacketInfo>(),
            align_of::<FfmPacketInfo>(),
            offset_of!(FfmPacketInfo, pts),
            offset_of!(FfmPacketInfo, dts),
            offset_of!(FfmPacketInfo, size),
            offset_of!(FfmPacketInfo, index),
            offset_of!(FfmPacketInfo, kind),
            offset_of!(FfmPacketInfo, keyframe),
        ]
    );
    // The wire format, the same on every supported platform.
    assert_eq!(layout, [INFO_SIZE, 8, 0, 8, 16, 20, 24, 28]);
    assert_eq!(types, [4, 1, 0, 1, 2]);
}

fn kind() -> impl Strategy<Value = PacketType> {
    prop::sample::select(vec![
        PacketType::Video,
        PacketType::Audio,
        PacketType::ChangeFile,
    ])
}

fn c_bytes(info: PacketInfo) -> [u8; INFO_SIZE] {
    let mut bytes = [0u8; INFO_SIZE];
    // SAFETY: the oracle writes sizeof(struct ffm_packet_info) bytes, which
    // `layout_matches_the_c_struct_on_this_platform` pins to INFO_SIZE.
    unsafe {
        oracle_mux_encode(
            info.pts,
            info.dts,
            info.size,
            info.index,
            info.kind.to_wire(),
            info.keyframe,
            bytes.as_mut_ptr(),
        );
    }
    bytes
}

/// One generated message: header fields as they go on the wire, and how many
/// payload bytes follow (not always `size`).
#[derive(Clone, Debug)]
struct Message {
    pts: i64,
    dts: i64,
    size: u32,
    index: u32,
    kind: u32,
    keyframe: bool,
}

fn message() -> impl Strategy<Value = Message> {
    let size = prop_oneof![
        16 => 0u32..48,
        1 => prop::sample::select(vec![
            MAX_FILE_NAME, MAX_FILE_NAME + 1, MAX_PAYLOAD, MAX_PAYLOAD + 1, u32::MAX,
        ]),
    ];
    let index = prop_oneof![
        16 => 0u32..8,
        1 => prop::sample::select(vec![i32::MAX as u32, 1 << 31, u32::MAX]),
    ];
    let kind = prop_oneof![16 => 0u32..3, 1 => prop::sample::select(vec![3, 256, u32::MAX])];
    (any::<i64>(), any::<i64>(), size, index, kind, any::<bool>()).prop_map(
        |(pts, dts, size, index, kind, keyframe)| Message {
            pts,
            dts,
            size,
            index,
            kind,
            keyframe,
        },
    )
}

/// Differences 2, 3, 4 and the packet limit the C applied after the read.
fn refused(message: &Message) -> bool {
    match message.kind {
        0 => message.size > MAX_PAYLOAD,
        1 => message.size > MAX_PAYLOAD || i32::try_from(message.index).is_err(),
        2 => message.size > MAX_FILE_NAME,
        _ => true,
    }
}

fn stream(messages: &[Message]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for message in messages {
        let mut header = [0u8; INFO_SIZE];
        // SAFETY: as in `c_bytes`; the enum is stored as its integer value.
        unsafe {
            oracle_mux_encode(
                message.pts,
                message.dts,
                message.size,
                message.index,
                message.kind,
                message.keyframe,
                header.as_mut_ptr(),
            );
        }
        bytes.extend_from_slice(&header);
        let sent = message.size.min(64);
        bytes.extend((0..sent).map(|i| i as u8 ^ message.pts as u8));
    }
    bytes
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(1024)))]

    /// The bytes a Rust writer sends are the C plugin's, and are read back.
    #[test]
    fn encode_matches_the_c_struct(
        pts in any::<i64>(), dts in any::<i64>(), size in 0..=MAX_FILE_NAME,
        index in 0..=i32::MAX as u32, kind in kind(), keyframe in any::<bool>(),
    ) {
        let info = PacketInfo { pts, dts, size, index, kind, keyframe };
        prop_assert_eq!(info.encode(), c_bytes(info));
        prop_assert_eq!(PacketInfo::decode(&c_bytes(info)), Ok(info));
    }

    /// A stream of messages, cut anywhere, read by both sides in step.
    #[test]
    fn a_stream_reads_as_in_c(
        messages in prop::collection::vec(message(), 0..6),
        cut in prop::option::of(any::<prop::sample::Index>()),
        chunk in 1usize..80,
    ) {
        let mut bytes = stream(&messages);
        if let Some(cut) = cut {
            bytes.truncate(cut.index(bytes.len() + 1));
        }
        let mut pipe = Pipe { data: &bytes, chunk };
        let mut c = OracleStream { data: bytes.as_ptr(), size: bytes.len(), pos: 0, chunk };

        for sent in messages.iter().map(Some).chain([None]) {
            let left = bytes.len() - c.pos;
            let mut c_info = FfmPacketInfo::default();
            // SAFETY: the streams and structs outlive the calls. The oracle
            // copies bytes into `c_info`, and every keyframe byte sent is 0
            // or 1, so its `bool` is valid.
            let c_ok = unsafe { oracle_mux_read_info(&raw mut c, &raw mut c_info) };
            let read = read_packet(|buffer| pipe.read(buffer));
            prop_assert_eq!(c.pos, bytes.len() - pipe.data.len());
            if !c_ok {
                // Difference 1: only a cut between messages is a normal end.
                prop_assert_eq!(read, if left == 0 { Ok(None) } else { Err(ProtocolError::CutOff) });
                break;
            }
            let sent = sent.expect("a header came from a message");
            if refused(sent) {
                prop_assert!(read.is_err());
                break;
            }
            let info: FfmPacketInfo = read.unwrap().expect("a header").into();
            prop_assert_eq!(info, c_info);

            // A payload that does not fit the buffer is tier 1's business.
            if info.size > 64 {
                break;
            }
            let mut c_data = [0u8; 64];
            let mut data = [0u8; 64];
            // SAFETY: the buffer holds 64 bytes and `size` is at most 64.
            let c_ok = unsafe {
                oracle_mux_read_payload(&raw mut c, c_data.as_mut_ptr(), info.size)
            };
            let payload = &mut data[..info.size as usize];
            let ok = fill(payload.len(), |at, _| pipe.read(&mut payload[at..])) == Fill::Full;
            prop_assert_eq!(ok, c_ok);
            prop_assert_eq!(data, c_data);
            if !ok {
                break;
            }
        }
    }
}
