//! Tier 1: the decoder over a host in safe Rust ([`FakeHost`]).
//!
//! The C has no test of its own for `decode.c.h`. The cases are the ones the
//! issue names (end of stream and flush, seek and discard, a damaged packet,
//! the hardware fallback, who owns what) and the C's comments (#6564, #1123).

use obs_media_playback::decode::{
    Codec, CodecKind, Decoder, FrameInfo, HW_PRIORITY, HwConfig, NO_PTS, Output, Rational,
    SideData, Status,
};
use obs_media_playback::queue::Queue;

use super::fake_host::{DEVICE, FakeHost, MEMORY, Spec, frame};

const MS: i64 = 1_000_000;

/// What `struct mp_decode` holds, and its media.
struct Stream {
    host: FakeHost,
    audio: bool,
    stream: Option<()>,
    codec: Codec<FakeHost>,
    output: Output<FakeHost>,
}

impl Stream {
    fn new(host: FakeHost) -> Self {
        Self {
            host,
            audio: false,
            stream: None,
            codec: Codec::default(),
            output: Output::default(),
        }
    }

    fn open(host: FakeHost, hw: bool) -> Self {
        let mut stream = Self::new(host);
        assert!(stream.decoder().open(hw), "{:?}", stream.host.events);
        stream
    }

    fn decoder(&mut self) -> Decoder<'_, FakeHost> {
        Decoder {
            host: &mut self.host,
            audio: self.audio,
            stream: &mut self.stream,
            codec: &mut self.codec,
            output: &mut self.output,
        }
    }

    fn push(&mut self, spec: Spec) {
        let packet = self.host.packet(spec);
        self.decoder().push(packet);
    }

    /// The time stamp of the next frame in milliseconds, if there is one.
    fn next(&mut self) -> Option<i64> {
        self.decoder().decode_next();
        self.output.frame_ready.then_some(self.codec.frame_pts / MS)
    }

    /// Every frame up to the end or a wait for packets.
    fn all(&mut self) -> Vec<i64> {
        std::iter::from_fn(|| self.next()).collect()
    }

    fn close(mut self) {
        self.decoder().close();
        let live = self.host.live.clone();
        assert_eq!(live.total(), 0, "still alive after close");
    }
}

/// Configurations for the devices with these priorities.
fn configs(devices: &[usize]) -> Vec<HwConfig> {
    devices
        .iter()
        .map(|&device| HwConfig {
            device: Some(device),
            format: DEVICE + device as i32,
            device_ctx: true,
        })
        .collect()
}

/// A packet with one frame of the device with this priority.
fn device_frame(device: i32, pts: i64) -> Spec {
    Spec {
        frames: vec![Ok(FrameInfo {
            format: DEVICE + device,
            ..frame(pts, 40)
        })],
        ..Spec::frames(&[])
    }
}

#[test]
fn a_queue_is_first_in_first_out_and_starts_empty() {
    let mut queue = Queue::default();
    assert!(queue.is_empty());
    assert_eq!(queue.pop(), None);
    for i in 0..100 {
        queue.push(i);
    }
    assert!(!queue.is_empty());
    assert_eq!((0..100).map(|_| queue.pop().unwrap()).sum::<i32>(), 4950);
    assert!(queue.is_empty());
    queue.push(1);
    queue.push(2);
    assert_eq!(queue.pop(), Some(1));
}

#[test]
fn decodes_queued_packets_in_order_and_then_waits() {
    let mut s = Stream::open(FakeHost::default(), false);
    assert_eq!(s.next(), None);
    assert!(!s.output.eof, "an empty queue is not the end of the file");
    s.push(Spec::frames(&[0]));
    s.push(Spec::frames(&[40, 80]));
    // The codec still has the frame at 80, but it is only asked for one when
    // there is a packet to go on with.
    assert_eq!(s.all(), [0, 40]);
    assert_eq!(s.host.next_pts, 80 * MS);
    assert_eq!(s.codec.last_duration, 40 * MS);
    assert!(!s.output.eof);
    s.push(Spec::frames(&[120]));
    assert_eq!(s.all(), [80]);
    s.close();
}

#[test]
fn the_end_of_the_file_gives_the_frames_the_codec_held_back() {
    let host = FakeHost {
        delay: 2,
        ..FakeHost::default()
    };
    let mut s = Stream::open(host, false);
    for i in 0..4 {
        s.push(Spec::frames(&[i * 40]));
    }
    assert_eq!(s.all(), [0, 40]);
    assert!(!s.output.eof);

    s.host.at_end = true;
    assert_eq!(s.next(), Some(80));
    assert_eq!(s.next(), Some(120));
    assert!(!s.output.eof, "the last frame is not shown yet");
    assert_eq!(s.next(), None);
    assert!(s.output.eof);
    assert_eq!(s.next(), None, "asking again changes nothing");
    s.close();
}

#[test]
fn a_flush_after_the_end_starts_again() {
    let mut s = Stream::open(FakeHost::default(), false);
    s.push(Spec::frames(&[0]));
    s.host.at_end = true;
    assert_eq!(s.all(), [0]);
    assert!(s.output.eof);

    s.decoder().flush();
    s.host.at_end = false;
    assert!(!s.output.eof);
    assert!(!s.output.frame_ready);
    assert_eq!((s.codec.frame_pts, s.host.next_pts), (0, 0));
    s.push(Spec::frames(&[0]));
    assert_eq!(s.next(), Some(0), "the codec must not be draining any more");
    s.close();
}

#[test]
fn a_seek_discards_what_is_queued_pending_and_held_back() {
    let host = FakeHost {
        delay: 1,
        ..FakeHost::default()
    };
    let mut s = Stream::open(host, false);
    s.push(Spec::frames(&[0, 40, 80]));
    s.push(Spec::frames(&[120]));
    s.push(Spec::frames(&[160]));
    assert_eq!((s.next(), s.next()), (Some(0), Some(40)));
    s.push(Spec::frames(&[200]));

    s.decoder().flush();
    assert_eq!(
        s.host.live.count("packet data"),
        0,
        "the pending packet's data must go too"
    );
    s.push(Spec::frames(&[1000, 1040]));
    assert_eq!(s.next(), Some(1000));
    s.close();
}

/// The C leaks the working packet's reference here: `mp_decode_clear_packets`
/// releases `orig_pkt` only, and the next `av_packet_ref` overwrites `pkt`.
#[test]
fn a_flush_with_a_packet_half_used_releases_both_references() {
    let mut s = Stream::open(FakeHost::default(), false);
    for _ in 0..3 {
        s.push(Spec::frames(&[0, 40]));
        s.push(Spec::frames(&[80]));
        // The second frame is ready before the second packet is sent.
        assert_eq!((s.next(), s.next()), (Some(0), Some(40)));
        assert!(s.output.packet_pending);
        assert_eq!(s.host.live.count("packet data"), 2);
        s.decoder().flush();
        assert!(!s.output.packet_pending);
        assert_eq!(s.host.live.count("packet data"), 0);
    }
    s.close();
}

#[test]
fn a_damaged_packet_is_dropped_and_the_next_one_decodes() {
    for damaged in [
        Spec::damaged(Status::Failed, None),
        Spec::damaged(Status::Done, Some(Status::Failed)),
    ] {
        let mut s = Stream::open(FakeHost::default(), false);
        s.push(Spec::frames(&[0]));
        s.push(damaged);
        s.push(Spec::frames(&[80]));
        assert_eq!(s.next(), Some(0));
        assert_eq!(s.next(), None);
        assert!(!s.output.eof, "damage is not the end");
        assert!(!s.output.packet_pending);
        assert_eq!(s.next(), Some(80));
        s.close();
    }
}

#[test]
fn an_error_while_draining_is_not_the_end_yet() {
    let mut s = Stream::open(FakeHost::default(), false);
    s.host.at_end = true;
    s.push(Spec::damaged(Status::Done, Some(Status::Failed)));
    assert_eq!(s.next(), None);
    assert!(!s.output.eof);
    assert_eq!(s.next(), None);
    assert!(s.output.eof);
    s.close();
}

#[test]
fn packets_without_a_frame_are_passed_over() {
    let mut s = Stream::open(FakeHost::default(), false);
    s.push(Spec::frames(&[]));
    s.push(Spec::frames(&[]));
    s.push(Spec::frames(&[40]));
    assert_eq!(s.next(), Some(40));
    s.close();
}

/// Characterized, not endorsed: an empty packet without a frame looks like
/// the end. `mp_media_next_packet` never queues one.
#[test]
fn an_empty_packet_without_a_frame_ends_the_stream() {
    let mut s = Stream::open(FakeHost::default(), false);
    s.push(Spec {
        size: 0,
        ..Spec::frames(&[])
    });
    assert_eq!(s.next(), None);
    assert!(s.output.eof);
    s.close();
}

#[test]
fn every_packet_goes_back_to_the_media_once() {
    let mut s = Stream::open(FakeHost::default(), false);
    for i in 0..10 {
        s.push(Spec::frames(&[i * 40]));
    }
    assert_eq!(s.next(), Some(0));
    assert_eq!(s.next(), Some(40));
    // The empty packet that `open` made came first; the second is in use.
    assert_eq!(s.host.recycled, 2);
    s.decoder().clear_packets();
    assert_eq!(s.host.recycled, 10);
    assert_eq!(s.host.live.count("packet"), 2);
    assert_eq!(s.host.live.count("packet data"), 0);
    s.close();
}

#[test]
fn closing_releases_everything_in_use() {
    let host = FakeHost {
        delay: 1,
        hw_configs: configs(&[3]),
        devices: vec![3],
        ..FakeHost::default()
    };
    let mut s = Stream::open(host, true);
    for i in 0..4 {
        s.push(device_frame(3, i * 40));
    }
    assert_eq!(s.next(), Some(0));
    assert!(s.host.live.total() > 8);
    s.close();
}

#[test]
fn a_failed_open_warns_and_leaves_nothing_after_close() {
    let hw = || FakeHost {
        hw_configs: configs(&[0]),
        devices: vec![0],
        ..FakeHost::default()
    };
    for (step, warnings) in [
        (
            "context",
            &[
                "warn audio=false NoContext",
                "warn audio=false OpenFailed(-1)",
            ][..],
        ),
        ("parameters", &["warn audio=false OpenFailed(-22)"][..]),
        ("open", &["warn audio=false OpenFailed(-13)"][..]),
        ("frame 1", &["warn audio=false NoFrame"][..]),
        ("frame 2", &["warn audio=false NoHwFrame"][..]),
        ("packet 1", &["warn audio=false NoPacket"][..]),
        ("packet 2", &["warn audio=false NoPacket"][..]),
    ] {
        let mut s = Stream::new(FakeHost {
            fails: Some(step),
            ..hw()
        });
        assert!(!s.decoder().open(true), "{step}");
        let warned: Vec<&String> = s
            .host
            .events
            .iter()
            .filter(|event| event.starts_with("warn"))
            .collect();
        assert_eq!(warned, warnings, "{step}");
        s.close();
    }

    let mut s = Stream::new(FakeHost {
        codec: None,
        ..FakeHost::default()
    });
    assert!(!s.decoder().open(false));
    assert_eq!(s.host.events, ["warn audio=false NoCodec"]);
    s.close();

    let mut s = Stream::new(FakeHost {
        has_stream: false,
        ..FakeHost::default()
    });
    assert!(!s.decoder().open(false));
    assert!(
        s.host.events.is_empty(),
        "no audio in a file is not an error"
    );
    s.close();
}

#[test]
fn hardware_uses_the_best_device_that_opens() {
    // The codec offers them in another order; CUDA has no usable
    // configuration and D3D11VA does not open.
    let mut hw_configs = configs(&[5, 3, 1]);
    hw_configs.insert(
        0,
        HwConfig {
            device_ctx: false,
            ..configs(&[0])[0]
        },
    );
    hw_configs.push(HwConfig {
        device: None,
        ..configs(&[6])[0]
    });
    let host = FakeHost {
        hw_configs,
        devices: vec![0, 3, 5],
        ..FakeHost::default()
    };
    let mut s = Stream::open(host, true);
    assert_eq!(HW_PRIORITY[3], "vaapi");
    assert_eq!(s.host.events, ["device 1", "device 3", "auto threads"]);
    assert!(s.output.hw);
    assert_eq!(s.output.hw_format, DEVICE + 3);
    assert_eq!(s.output.in_frame, Some(2), "decodes into the device frame");

    s.push(device_frame(3, 40));
    assert_eq!(s.next(), Some(40));
    assert_eq!(s.output.frame, Some(1), "shows the copy in memory");
    let shown = s.output.sw_frame.as_ref().unwrap();
    assert_eq!(shown.info().unwrap().format, MEMORY);
    s.close();
}

#[test]
fn hardware_falls_back_to_software() {
    // No device opens, or the codec has none, or none is asked for.
    for (hw_configs, devices, hw) in [
        (configs(&[0, 3]), vec![], true),
        (vec![], vec![0, 3], true),
        (configs(&[0, 3]), vec![0, 3], false),
    ] {
        let host = FakeHost {
            hw_configs,
            devices,
            ..FakeHost::default()
        };
        let mut s = Stream::open(host, hw);
        assert!(!s.output.hw);
        assert!(s.output.hw_frame.is_none());
        s.push(Spec::frames(&[40]));
        assert_eq!(s.next(), Some(40));
        assert_eq!(s.output.frame, s.output.in_frame);
        s.close();
    }

    // The codec has a device, but cannot decode this stream on it.
    let host = FakeHost {
        hw_configs: configs(&[0]),
        devices: vec![0],
        ..FakeHost::default()
    };
    let mut s = Stream::open(host, true);
    s.push(Spec::frames(&[40]));
    assert_eq!(s.next(), Some(40));
    assert_eq!(s.output.frame, Some(2), "shows the frame it decoded into");
    assert!(s.output.sw_frame.as_ref().unwrap().info().is_none());
    s.close();
}

/// A codec that cannot open with a device opens again without one.
#[test]
fn a_failed_open_with_a_device_falls_back_to_software() {
    let host = FakeHost {
        hw_configs: configs(&[0]),
        devices: vec![0],
        fails: Some("open with device"),
        ..FakeHost::default()
    };
    let mut s = Stream::open(host, true);
    assert!(!s.output.hw);
    assert_eq!(s.output.hw_format, 0);
    assert!(s.output.hw_frame.is_none());
    assert!(s.codec.device.is_none());
    assert_eq!(s.host.events, ["device 0", "auto threads", "auto threads"]);
    assert_eq!(s.host.live.count("device"), 0);
    assert_eq!(s.host.live.count("context"), 1);
    assert!(
        !s.host.events.iter().any(|event| event.starts_with("warn")),
        "abandoning the device is not an error"
    );

    s.push(Spec::frames(&[40]));
    assert_eq!(s.next(), Some(40));
    assert_eq!(s.output.frame, s.output.in_frame);
    s.close();
}

/// A hardware frame that cannot be copied to memory is skipped: the stream
/// goes on and later frames are shown.
#[test]
fn a_failed_download_is_skipped_and_the_stream_continues() {
    let host = FakeHost {
        hw_configs: configs(&[0]),
        devices: vec![0],
        ..FakeHost::default()
    };
    let mut s = Stream::open(host, true);
    s.push(device_frame(0, 0));
    assert_eq!(s.next(), Some(0));

    s.push(Spec {
        download: Err(-5),
        ..device_frame(0, 40)
    });
    assert_eq!(s.next(), None, "the failed frame is skipped");
    assert!(!s.output.eof, "a failed download is not the end");
    assert!(s.output.frame.is_none(), "no frame is shown for it");

    s.push(device_frame(0, 80));
    assert_eq!(s.next(), Some(80), "frames after it still play");
    assert_eq!(s.output.frame, Some(1), "shows the copy in memory");
    assert!(!s.output.eof);

    s.push(device_frame(0, 120));
    s.push(Spec {
        download: Err(-12),
        ..device_frame(0, 160)
    });
    assert_eq!(s.next(), Some(120));
    assert_eq!(s.next(), None, "the failed frame is skipped");
    assert!(!s.output.eof, "a failed download is not the end");
    assert!(s.output.frame.is_none());
    s.host.at_end = true;
    assert_eq!(s.next(), None, "the end is separate");
    assert!(s.output.eof, "the stream ends only at the end");
    s.close();
}

#[test]
fn alpha_in_vp8_and_vp9_needs_libvpx() {
    for (kind, alpha, by_name, event, libvpx) in [
        (CodecKind::Vp8, true, true, "codec libvpx", true),
        (CodecKind::Vp9, true, true, "codec libvpx-vp9", true),
        (CodecKind::Vp9, true, false, "codec libvpx-vp9", false),
        (CodecKind::Vp9, false, true, "", false),
        (CodecKind::Other, true, true, "", false),
    ] {
        let host = FakeHost {
            kind,
            alpha,
            by_name,
            ..FakeHost::default()
        };
        let mut s = Stream::open(host, false);
        assert_eq!(
            s.codec.codec,
            Some(if libvpx { "libvpx" } else { "native" })
        );
        assert_eq!(s.output.key_from_packet, libvpx);
        if event.is_empty() {
            assert_eq!(s.host.events, ["auto threads"]);
        } else {
            assert_eq!(s.host.events[0], event);
        }
        // Its keyframes are told by the packet, so each packet is tagged.
        assert_eq!(s.host.events.contains(&"copy opaque".into()), libvpx);
        s.host.events.clear();
        s.push(Spec {
            key: true,
            ..Spec::frames(&[0])
        });
        s.push(Spec::frames(&[40]));
        assert_eq!(s.all(), [0, 40]);
        let tags: &[&str] = if libvpx {
            &["tag true", "tag false"]
        } else {
            &[]
        };
        assert_eq!(s.host.events, tags);
        s.close();
    }
}

#[test]
fn threads_and_latency_follow_the_codec_and_the_stream() {
    for (kind, threads, low_latency, audio, events) in [
        (CodecKind::Other, 1, false, false, &["auto threads"][..]),
        (CodecKind::OneThread, 1, false, false, &[]),
        (CodecKind::Other, 4, false, false, &[]),
        (
            CodecKind::Other,
            1,
            true,
            false,
            &["auto threads", "low delay"],
        ),
        (CodecKind::Other, 1, true, true, &["auto threads"]),
    ] {
        let mut s = Stream::new(FakeHost {
            kind,
            threads,
            low_latency,
            ..FakeHost::default()
        });
        s.audio = audio;
        assert!(s.decoder().open(false));
        assert_eq!(s.host.events, events);
        s.close();
    }
}

#[test]
fn time_stamps_follow_the_stream_the_frames_and_the_speed() {
    // 90 kHz, half speed.
    let mut s = Stream::open(
        FakeHost {
            time_base: Rational {
                num: 1,
                den: 90_000,
            },
            speed: 50,
            ..FakeHost::default()
        },
        false,
    );
    s.push(Spec {
        frames: vec![Ok(frame(9_000, 3_600))],
        ..Spec::frames(&[])
    });
    assert_eq!(s.next(), Some(200));
    assert_eq!(s.codec.last_duration, 80 * MS);
    assert_eq!(s.host.next_pts, 280 * MS);
    s.close();

    // Without a duration: the codec's time base, then the last duration, then
    // the distance from the frame before. Without a time stamp: where the
    // frame before ended.
    let mut s = Stream::open(FakeHost::default(), false);
    s.push(Spec {
        frames: vec![
            Ok(frame(0, 0)),
            Ok(frame(NO_PTS, 0)),
            Ok(frame(100, 0)),
            Ok(frame(NO_PTS, 10)),
        ],
        ..Spec::frames(&[])
    });
    s.host.at_end = true;
    let mut durations = Vec::new();
    let mut times = Vec::new();
    while let Some(pts) = s.next() {
        times.push(pts);
        durations.push(s.codec.last_duration / MS);
    }
    assert_eq!(times, [0, 40, 100, 160]);
    assert_eq!(durations, [40, 40, 60, 10]);
    s.close();

    // Audio: from the samples.
    let mut s = Stream::new(FakeHost::default());
    s.audio = true;
    assert!(s.decoder().open(false));
    s.push(Spec {
        frames: vec![Ok(frame(100, 0))],
        ..Spec::frames(&[])
    });
    assert_eq!(s.next(), Some(100));
    assert_eq!(s.codec.last_duration, 10 * MS);
    s.close();
}

#[test]
fn the_peak_luminance_is_the_last_one_in_the_side_data() {
    let peak = |num, den| SideData::Mastering(Some(Rational { num, den }));
    for (side_data, nits) in [
        (vec![], 0),
        (vec![peak(10_000_000, 10_000)], 1000),
        (vec![peak(3, 2)], 2),
        (
            vec![peak(10_000_000, 10_000), SideData::LightLevel(600)],
            600,
        ),
        (
            vec![SideData::LightLevel(600), SideData::Other, peak(400, 1)],
            400,
        ),
        (
            vec![SideData::LightLevel(600), SideData::Mastering(None)],
            600,
        ),
        // Cut to 16 bits, as in the C.
        (vec![SideData::LightLevel(65_536 + 7)], 7),
    ] {
        let mut s = Stream::new(FakeHost {
            side_data: side_data.clone(),
            ..FakeHost::default()
        });
        assert!(s.decoder().open(false));
        assert_eq!(s.output.max_luminance, nits, "{side_data:?}");
        s.close();

        let mut s = Stream::new(FakeHost {
            side_data,
            ..FakeHost::default()
        });
        s.audio = true;
        assert!(s.decoder().open(false));
        assert_eq!(s.output.max_luminance, 0, "audio has none");
        s.close();
    }
}
