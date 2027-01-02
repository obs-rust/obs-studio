use obs_mux_helper::args::{Params, parse};
use obs_mux_helper::host::{Container, INVALID_ARGUMENT, INVALID_DATA, Rational, StreamError};
use obs_mux_helper::recording::{Headers, Recording, prepare_buffer};
use obs_mux_helper::run::{ERROR, UNSUPPORTED};
use obs_mux_protocol::message::{PacketInfo, PacketType};

use super::stand_in::{AUDIO, Fault, StandIn, VIDEO, arguments};

fn params(line: &str) -> Params {
    parse(&arguments(line)[1..], &mut |_| {}).unwrap()
}

fn open(host: &StandIn, line: &str) -> Result<Recording<StandIn>, i32> {
    let params = params(line);
    let headers = Headers {
        video: b"V".to_vec(),
        audio: vec![b"A".to_vec(), Vec::new()],
    };
    Recording::open(host, &params, &headers)
}

/// Retired C case `test_failed_open_cleanup` (split from #1464), for every
/// step that can fail: the output is freed and the file closed.
#[test]
fn a_failed_open_frees_the_output() {
    for (fault, code, message) in [
        (
            Fault::NoMuxer,
            ERROR,
            "Couldn't find an appropriate muxer for 'out.mkv'\n",
        ),
        (
            Fault::OutputFails,
            ERROR,
            "Couldn't initialize output context: error -12\n",
        ),
        (
            Fault::CreateFails,
            ERROR,
            "Couldn't open 'out.mkv', No such file or directory\n",
        ),
        (
            Fault::SpawnFails,
            ERROR,
            "Couldn't start the writer for 'out.mkv'\n",
        ),
        (
            Fault::SetWriterFails,
            ERROR,
            "Couldn't start the writer for 'out.mkv'\n",
        ),
        (
            Fault::HeaderFails(-5),
            ERROR,
            "Error opening 'out.mkv': error -5",
        ),
        (
            Fault::HeaderFails(INVALID_ARGUMENT),
            UNSUPPORTED,
            "Error opening 'out.mkv': error -22",
        ),
    ] {
        let host = StandIn::with(fault);
        assert_eq!(open(&host, AUDIO).err(), Some(code), "{fault:?}");
        assert_eq!(host.errors(), message);
        let made = !matches!(fault, Fault::NoMuxer | Fault::OutputFails);
        assert_eq!(host.seen.outputs_made.get(), usize::from(made));
        host.assert_nothing_left();
    }
}

#[test]
fn the_streams_get_their_options_and_extradata() {
    let host = StandIn::default();
    let recording = open(&host, VIDEO).unwrap();
    let params = params(VIDEO);
    let videos = host.seen.videos.borrow();
    assert_eq!(*videos, [(params.video.unwrap(), b"V".to_vec())]);
    let audios = host.seen.audios.borrow();
    let codec = params.audio_codec;
    assert_eq!(
        audios[0],
        (codec.clone(), params.audio[0].clone(), b"A".to_vec())
    );
    assert_eq!(audios[1], (codec, params.audio[1].clone(), Vec::new()));
    assert!(recording.finish(&host));
    assert_eq!(host.disk(0).text(), "[head][tail]");
    host.assert_nothing_left();
}

/// A container without support for one track records the others.
#[test]
fn a_refused_track_is_left_out() {
    for (error, message) in [
        (StreamError::NoDescriptor, "Couldn't find codec 'h264'\n"),
        (
            StreamError::NoStream,
            "Couldn't create stream for encoder 'h264'\n",
        ),
    ] {
        let host = StandIn {
            no_video: Some(error),
            ..StandIn::default()
        };
        let mut recording = open(&host, VIDEO).unwrap();
        assert_eq!(host.errors(), message);
        assert!(write(&host, &mut recording, PacketType::Video, 0, "video"));
        assert!(write(&host, &mut recording, PacketType::Audio, 1, "audio"));
        assert!(write(&host, &mut recording, PacketType::Audio, 2, "none"));
        assert!(recording.finish(&host));
        assert_eq!(host.disk(0).text(), "[head]audio[tail]");
    }
    for (error, message) in [
        (
            StreamError::NoDescriptor,
            "Couldn't find codec descriptor 'pcm'\n",
        ),
        (StreamError::NoEncoder, "Couldn't find codec 'pcm'\n"),
    ] {
        let host = StandIn {
            no_audio: Some(error),
            ..StandIn::default()
        };
        assert_eq!(open(&host, AUDIO).err(), Some(ERROR), "no track is left");
        assert_eq!(host.errors(), message);
        host.assert_nothing_left();
    }
}

#[test]
fn network_addresses_use_ffmpegs_own_connection() {
    for (file, container) in [
        ("srt://a", Container::MpegTs),
        ("udp://a", Container::MpegTs),
        ("tcp://a", Container::MpegTs),
        ("rist://a", Container::MpegTs),
        ("http://a/b.flv", Container::FromName),
    ] {
        let host = StandIn::default();
        let recording = open(&host, &AUDIO.replace("out.mkv", file)).unwrap();
        assert!(recording.queue().is_none());
        assert!(recording.finish(&host));
        assert_eq!(*host.seen.containers.borrow(), [container], "{file}");
        assert_eq!(host.seen.network_inits.get(), 1);
        assert!(host.seen.disks.borrow().is_empty());
    }
    let host = StandIn::with(Fault::NetworkFails);
    let line = format!(
        "{} secret x=y",
        AUDIO.replace("out.mkv", "srt://a?k=secret")
    );
    assert_eq!(open(&host, &line).err(), Some(ERROR));
    assert_eq!(
        host.errors(),
        "Couldn't open 'srt://a?k={stream_key}', error -111\n"
    );
    host.assert_nothing_left();
}

#[test]
fn a_container_without_a_file_gets_none() {
    let host = StandIn {
        no_file: true,
        ..StandIn::default()
    };
    assert!(open(&host, AUDIO).unwrap().finish(&host));
    assert!(host.seen.disks.borrow().is_empty());
}

#[test]
fn muxer_settings_are_printed_or_skipped() {
    let host = StandIn::default();
    assert!(open(&host, &format!("{AUDIO} key a=1 b=2")).is_ok());
    assert_eq!(host.printed(), "Using muxer settings:\n\ta=1\n");
    let host = StandIn::with(Fault::SettingsFail);
    assert!(open(&host, &format!("{AUDIO} key bad")).is_ok());
    assert_eq!(
        host.errors(),
        "Failed to parse muxer settings: error -22\nbad\n"
    );
}

fn write(
    host: &StandIn,
    recording: &mut Recording<StandIn>,
    kind: PacketType,
    index: u32,
    payload: &str,
) -> bool {
    let info = PacketInfo {
        pts: 3003,
        dts: -1001,
        size: u32::try_from(payload.len()).unwrap(),
        index,
        kind,
        keyframe: true,
    };
    let mut buffer = None;
    assert!(prepare_buffer(host, &mut buffer, info.size));
    let mut buffer = buffer.unwrap();
    use obs_mux_helper::host::Buffer;
    buffer.bytes().unwrap()[..payload.len()].copy_from_slice(payload.as_bytes());
    recording.write_packet(host, &info, &buffer)
}

#[test]
fn timestamps_are_in_the_tracks_time_base() {
    let host = StandIn::default();
    let mut recording = open(&host, VIDEO).unwrap();
    assert!(write(&host, &mut recording, PacketType::Video, 0, "v"));
    assert!(write(&host, &mut recording, PacketType::Audio, 1, "aa"));
    let packets = host.seen.packets.borrow();
    let time_base = |num, den| Rational { num, den };
    assert_eq!((packets[0].stream, packets[0].size), (0, 1));
    assert_eq!((packets[0].pts, packets[0].dts), (3, -1));
    assert_eq!(packets[0].time_base, time_base(1001, 30000));
    assert!(packets[0].keyframe);
    assert_eq!((packets[1].stream, packets[1].size), (2, 2));
    assert_eq!((packets[1].pts, packets[1].dts), (3003, -1001));
    assert_eq!(packets[1].time_base, time_base(1, 44100));
}

/// The C divided by the frame rate's denominator without a check.
#[test]
fn a_frame_rate_of_zero_is_an_error() {
    let host = StandIn::default();
    let mut recording = open(&host, &VIDEO.replace("30000 1001", "30000 0")).unwrap();
    assert!(!write(&host, &mut recording, PacketType::Video, 0, "v"));
    assert_eq!(host.errors(), "A packet has no valid time base\n");
}

#[test]
fn only_a_real_write_error_ends_the_recording() {
    for (result, goes_on, message) in [
        (Some(0), true, ""),
        (Some(INVALID_DATA), true, ""),
        (Some(INVALID_ARGUMENT), true, ""),
        (None, false, ""),
        (
            Some(-28),
            false,
            "av_interleaved_write_frame failed: -28: error -28\n",
        ),
    ] {
        let host = StandIn::with(Fault::Packet(0, result));
        let mut recording = open(&host, AUDIO).unwrap();
        let wrote = write(&host, &mut recording, PacketType::Audio, 0, "x");
        assert_eq!(wrote, goes_on, "{result:?}");
        assert_eq!(host.errors(), message);
    }
}

/// Retired C case `retained_keyframe_does_not_inflate_audio`: FFmpeg may hold
/// a large keyframe while small packets keep arriving.
#[test]
fn a_held_keyframe_does_not_grow_later_buffers() {
    use obs_mux_helper::host::Buffer;
    let host = StandIn::default();
    let mut buffer = None;
    assert!(prepare_buffer(&host, &mut buffer, 2 * 1024 * 1024));
    let mut held = buffer.take().unwrap();
    held.bytes().unwrap()[0] = 0x47;
    // FFmpeg's own reference.
    let reference = held.reference();
    buffer = Some(held);

    assert!(prepare_buffer(&host, &mut buffer, 256));
    let small = buffer.as_mut().unwrap();
    assert_eq!(small.size(), 256 + 64);
    small.bytes().unwrap()[0] = 0;
    assert_eq!(reference[0], 0x47, "the held packet changed");

    // Free again: the next packet that fits reuses it.
    let storage = small.bytes().unwrap().as_ptr();
    assert!(prepare_buffer(&host, &mut buffer, 128));
    assert_eq!(buffer.as_mut().unwrap().bytes().unwrap().as_ptr(), storage);
    assert!(!prepare_buffer(&host, &mut buffer, u32::MAX));
    assert!(!prepare_buffer(&host, &mut buffer, i32::MAX as u32 - 63));
    assert_eq!(buffer.as_mut().unwrap().bytes().unwrap().as_ptr(), storage);
}

/// #8322: a muxer that opens its files itself, at an HTTP address.
#[test]
fn only_hls_over_http_is_uploaded() {
    for (file, no_file, uploaded) in [
        ("http://host/out.m3u8", true, 2),
        ("https://host/out.m3u8", true, 2),
        ("http://host/out.ts", false, 0),
        ("srt://host", true, 0),
        ("out.m3u8", true, 0),
    ] {
        let host = StandIn {
            no_file,
            ..StandIn::default()
        };
        let mut recording = open(&host, &AUDIO.replace("out.mkv", file)).unwrap();
        assert!(write(&host, &mut recording, PacketType::Audio, 0, "x"));
        assert!(recording.finish(&host), "{file}");
        assert_eq!(host.seen.uploads.get(), uploaded, "{file}");
    }
}

/// Packets 0 and 1 are uploads 0 and 1, and the trailer is upload 2.
#[test]
fn a_lost_end_of_the_stream_is_an_error() {
    for (first_lost, arrived) in [(0, false), (1, false), (2, false), (3, true)] {
        let host = StandIn {
            no_file: true,
            ..StandIn::with(Fault::Uploads(first_lost))
        };
        let mut recording = open(&host, &AUDIO.replace("out.mkv", "http://host/out.m3u8")).unwrap();
        for _ in 0..2 {
            let wrote = write(&host, &mut recording, PacketType::Audio, 0, "x");
            assert!(wrote, "a lost file ended the stream");
        }
        assert_eq!(recording.finish(&host), arrived, "{first_lost}");
        let end = "Couldn't upload the end of the stream: planted\n";
        assert_eq!(host.errors().ends_with(end), !arrived, "{first_lost}");
    }
}
