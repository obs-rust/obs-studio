//! Tier 1 for `obs-mux-protocol` (#7693): the ffmpeg-mux pipe protocol.
//!
//! The helper's end-to-end cases, with the file it must keep, are in
//! `test/cmocka/test_ffmpeg_mux_protocol.c`.

mod parity;

use core::ffi::{c_int, c_void};
use obs_mux_protocol::ffi::{
    FfmPacketInfo, READ_END, READ_ERROR, READ_OK, obs_mux_read_header, obs_mux_read_packet,
    obs_mux_read_payload,
};
use obs_mux_protocol::message::{
    INFO_SIZE, MAX_FILE_NAME, MAX_PAYLOAD, PacketInfo, PacketType, ProtocolError,
};
use obs_mux_protocol::reader::{Fill, fill, read_header, read_packet};

const PACKET: PacketInfo = PacketInfo {
    pts: -3,
    dts: 0x0102_0304_0506_0708,
    size: 64,
    index: 1,
    kind: PacketType::Audio,
    keyframe: true,
};

/// A pipe that returns at most `chunk` bytes per read, as `fread` may.
struct Pipe<'a> {
    data: &'a [u8],
    chunk: usize,
}

impl Pipe<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> usize {
        let count = buffer.len().min(self.chunk).min(self.data.len());
        let (now, later) = self.data.split_at(count);
        buffer[..count].copy_from_slice(now);
        self.data = later;
        count
    }
}

fn packet(bytes: &[u8]) -> Result<Option<PacketInfo>, ProtocolError> {
    let mut pipe = Pipe {
        data: bytes,
        chunk: 7,
    };
    read_packet(|buffer| pipe.read(buffer))
}

fn header(info: PacketInfo, tracks: u32) -> Result<Option<PacketInfo>, ProtocolError> {
    let bytes = info.encode();
    let mut pipe = Pipe {
        data: &bytes,
        chunk: 32,
    };
    read_header(|buffer| pipe.read(buffer), tracks)
}

/// `PACKET`'s bytes with the word at `at` replaced.
fn with_word(at: usize, value: u32) -> [u8; INFO_SIZE] {
    let mut bytes = PACKET.encode();
    bytes[at..at + 4].copy_from_slice(&value.to_ne_bytes());
    bytes
}

#[test]
fn a_header_round_trips_in_pieces() {
    assert_eq!(packet(&PACKET.encode()), Ok(Some(PACKET)));
}

#[test]
fn the_pipe_may_only_end_between_messages() {
    let bytes = PACKET.encode();
    assert_eq!(packet(&[]), Ok(None));
    for cut in 1..INFO_SIZE {
        assert_eq!(packet(&bytes[..cut]), Err(ProtocolError::CutOff), "{cut}");
    }
}

#[test]
fn an_unknown_type_is_refused() {
    for value in [3, 7, 0x0100_0000, u32::MAX] {
        assert_eq!(
            packet(&with_word(24, value)),
            Err(ProtocolError::UnexpectedType(value))
        );
    }
}

#[test]
fn an_oversized_message_is_refused() {
    // `INT_MAX` less FFmpeg's padding, and 128 KiB.
    assert_eq!((MAX_PAYLOAD, MAX_FILE_NAME), (2_147_483_583, 131_072));
    for kind in [PacketType::Video, PacketType::Audio, PacketType::ChangeFile] {
        let limit = if kind == PacketType::ChangeFile {
            MAX_FILE_NAME
        } else {
            MAX_PAYLOAD
        };
        let largest = PacketInfo {
            size: limit,
            kind,
            ..PACKET
        };
        assert_eq!(packet(&largest.encode()), Ok(Some(largest)));
        for size in [limit + 1, u32::MAX] {
            let info = PacketInfo { size, ..largest };
            assert_eq!(packet(&info.encode()), Err(ProtocolError::TooLarge(size)));
        }
    }
}

#[test]
fn a_track_that_is_negative_as_an_int_is_refused() {
    let last = PacketInfo {
        index: i32::MAX as u32,
        ..PACKET
    };
    assert_eq!(packet(&last.encode()), Ok(Some(last)));
    for index in [1 << 31, u32::MAX] {
        assert_eq!(
            packet(&with_word(20, index)),
            Err(ProtocolError::BadTrack(index))
        );
    }
    // The helper ignores the track of video and file messages.
    for kind in [PacketType::Video, PacketType::ChangeFile] {
        let info = PacketInfo {
            index: u32::MAX,
            kind,
            ..PACKET
        };
        assert_eq!(packet(&info.encode()), Ok(Some(info)));
    }
}

#[test]
fn any_nonzero_keyframe_byte_is_a_keyframe_and_padding_is_ignored() {
    let mut bytes = PACKET.encode();
    bytes[29..].fill(0xa5);
    for byte in [1, 2, 0x80, 0xff] {
        bytes[28] = byte;
        assert_eq!(packet(&bytes), Ok(Some(PACKET)));
    }
    bytes[28] = 0;
    let delta = PacketInfo {
        keyframe: false,
        ..PACKET
    };
    assert_eq!(packet(&bytes), Ok(Some(delta)));
}

#[test]
fn a_codec_header_must_name_a_track_of_the_recording() {
    let video = PacketInfo {
        kind: PacketType::Video,
        index: 9,
        ..PACKET
    };
    assert_eq!(header(video, 0), Ok(Some(video)));
    assert_eq!(header(PACKET, 2), Ok(Some(PACKET)));
    assert_eq!(header(PACKET, 1), Err(ProtocolError::BadTrack(1)));
    let file = PacketInfo {
        kind: PacketType::ChangeFile,
        ..PACKET
    };
    assert_eq!(header(file, 2), Err(ProtocolError::UnexpectedType(2)));
}

#[test]
fn fill_reports_how_a_read_ended() {
    assert_eq!(fill(0, |_, _| panic!("nothing to read")), Fill::Full);
    assert_eq!(fill(4, |_, _| 0), Fill::Empty);
    assert_eq!(fill(4, |at, _| usize::from(at < 3)), Fill::CutOff);
    let mut asked = Vec::new();
    let end = fill(5, |at, left| {
        asked.push((at, left));
        left.min(2)
    });
    assert_eq!(end, Fill::Full);
    assert_eq!(asked, [(0, 5), (2, 3), (4, 1)]);
    // A callback that claims more than it was asked for.
    assert_eq!(fill(4, |_, left| left + 1), Fill::CutOff);
    assert_eq!(fill(4, |_, _| usize::MAX), Fill::CutOff);
}

/// `obs_mux_read_t` over a `Pipe`.
unsafe extern "C" fn read_pipe(opaque: *mut c_void, data: *mut c_void, size: usize) -> usize {
    // SAFETY: every test passes a live `Pipe` that nothing else uses.
    let pipe = unsafe { &mut *opaque.cast::<Pipe>() };
    let count = size.min(pipe.chunk).min(pipe.data.len());
    let (now, later) = pipe.data.split_at(count);
    // SAFETY: `data` holds `size` writable bytes, and `count <= size`.
    unsafe {
        data.cast::<u8>()
            .copy_from_nonoverlapping(now.as_ptr(), count)
    };
    pipe.data = later;
    count
}

fn ffi_packet(bytes: &[u8]) -> (c_int, FfmPacketInfo) {
    let mut pipe = Pipe {
        data: bytes,
        chunk: 5,
    };
    let mut info = FfmPacketInfo::default();
    // SAFETY: `pipe` and `info` outlive the call.
    let ret =
        unsafe { obs_mux_read_packet(Some(read_pipe), (&raw mut pipe).cast(), &raw mut info) };
    (ret, info)
}

#[test]
fn ffi_writes_the_header_only_when_it_is_valid() {
    let untouched = FfmPacketInfo::default();
    let bytes = PACKET.encode();
    assert_eq!(ffi_packet(&bytes), (READ_OK, PACKET.into()));
    assert_eq!(ffi_packet(&[]), (READ_END, untouched));
    assert_eq!(ffi_packet(&bytes[..31]), (READ_ERROR, untouched));
    assert_eq!(ffi_packet(&with_word(24, 3)), (READ_ERROR, untouched));

    let mut info = untouched;
    let mut pipe = Pipe {
        data: &bytes,
        chunk: 32,
    };
    let opaque = (&raw mut pipe).cast();
    // SAFETY: `pipe` and `info` outlive the calls; NULLs are allowed.
    unsafe {
        assert_eq!(obs_mux_read_packet(None, opaque, &raw mut info), READ_ERROR);
        let null = core::ptr::null_mut();
        assert_eq!(
            obs_mux_read_packet(Some(read_pipe), opaque, null),
            READ_ERROR
        );
        // Index 1 is not a track of a one-track recording.
        let ret = obs_mux_read_header(Some(read_pipe), opaque, 1, &raw mut info);
        assert_eq!(ret, READ_ERROR);
    }
    assert_eq!(info, untouched);
}

#[test]
fn ffi_payload_never_writes_past_the_buffer() {
    let source: Vec<u8> = (1..=9).collect();
    let run = |capacity: usize, size: u32| {
        let mut pipe = Pipe {
            data: &source,
            chunk: 4,
        };
        let mut data = [0u8; 12];
        let opaque = (&raw mut pipe).cast();
        // SAFETY: every `capacity` used below is at most `data.len()`.
        let ok = unsafe {
            obs_mux_read_payload(
                Some(read_pipe),
                opaque,
                data.as_mut_ptr().cast(),
                capacity,
                size,
            )
        };
        (ok, data, pipe.data.len())
    };
    assert_eq!(run(9, 9), (true, [1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 0, 0], 0));
    assert_eq!(run(12, 0), (true, [0; 12], 9));
    // The pipe ends inside the payload.
    assert!(!run(12, 10).0);
    // Too long for the buffer: nothing is read.
    assert_eq!(run(8, 9), (false, [0; 12], 9));
    assert_eq!(run(8, u32::MAX), (false, [0; 12], 9));
    let null = core::ptr::null_mut();
    // SAFETY: a NULL buffer is allowed for an empty payload, and refused for
    // any other; `read_pipe` is never called.
    unsafe {
        assert!(obs_mux_read_payload(Some(read_pipe), null, null, 0, 0));
        assert!(!obs_mux_read_payload(Some(read_pipe), null, null, 4, 4));
        assert!(!obs_mux_read_payload(None, null, null, 0, 0));
    }
}
