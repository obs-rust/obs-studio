use std::io::{self, Read};

use obs_mux_helper::host::{INVALID_ARGUMENT, INVALID_DATA};
use obs_mux_helper::run::{ERROR, SUCCESS, UNSUPPORTED, run};
use obs_mux_protocol::message::PacketType;

use super::stand_in::{AUDIO, Fault, StandIn, VIDEO, arguments, audio, message};

/// A pipe that gives a few bytes at a time, with interruptions.
struct Slow<'a>(&'a [u8], bool);

impl Read for Slow<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.1 = !self.1;
        if self.1 {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let size = buffer.len().min(7);
        self.0.read(&mut buffer[..size])
    }
}

fn record(host: &StandIn, line: &str, pipe: &[Vec<u8>]) -> i32 {
    run(host, &arguments(line), Slow(&pipe.concat(), false))
}

fn change_file(name: &str) -> Vec<u8> {
    message(PacketType::ChangeFile, 0, 0, name.as_bytes())
}

#[test]
fn a_recording_is_complete() {
    let host = StandIn::default();
    let pipe = [audio("extra"), audio("one"), audio(""), audio("two")];
    assert_eq!(record(&host, AUDIO, &pipe), SUCCESS);
    assert_eq!(host.disk(0).text(), "[head]onetwo[tail]");
    assert_eq!(host.seen.audios.borrow()[0].2, b"extra");
    assert_eq!(host.errors(), "");
    assert_eq!(*host.seen.keys.borrow(), [c"".to_owned()]);
    host.assert_nothing_left();
}

#[test]
fn headers_may_come_in_any_order() {
    let host = StandIn::default();
    let pipe = [
        message(PacketType::Audio, 1, 0, b"second"),
        message(PacketType::Video, 0, 0, b"video"),
        message(PacketType::Audio, 0, 0, b"first"),
    ];
    assert_eq!(record(&host, VIDEO, &pipe), SUCCESS);
    assert_eq!(host.seen.videos.borrow()[0].1, b"video");
    let audios = host.seen.audios.borrow();
    assert_eq!(
        (&audios[0].2[..], &audios[1].2[..]),
        (&b"first"[..], &b"second"[..])
    );
}

/// Retired C case `test_main_reports_packet_failure` (split from #1464) and
/// the cut-off cases of `test_ffmpeg_mux_protocol`.
#[test]
fn a_cut_off_message_is_an_error_and_keeps_the_file() {
    let whole = audio("lost");
    for (cut, message) in [
        (5, "Received a damaged or incomplete message from OBS\n"),
        (34, ""),
    ] {
        let host = StandIn::default();
        let pipe = [audio(""), audio("kept"), whole[..cut].to_vec()];
        assert_eq!(record(&host, AUDIO, &pipe), ERROR);
        assert_eq!(host.errors(), message);
        assert_eq!(host.disk(0).text(), "[head]kept[tail]");
        host.assert_nothing_left();
    }
}

#[test]
fn a_recording_that_cannot_start_says_why() {
    for (fault, line, pipe, code) in [
        (Fault::None, "out.mkv 0", vec![], ERROR),
        (Fault::None, AUDIO, vec![], ERROR),
        (Fault::None, AUDIO, vec![audio("cut")[..33].to_vec()], ERROR),
        (Fault::CreateFails, AUDIO, vec![audio("")], ERROR),
        (Fault::HeaderFails(-22), AUDIO, vec![audio("")], UNSUPPORTED),
    ] {
        let host = StandIn::with(fault);
        assert_eq!(record(&host, line, &pipe), code, "{fault:?} {line}");
        assert!(host.errors().ends_with("Couldn't initialize muxer\n"));
        host.assert_nothing_left();
    }
}

#[test]
fn a_split_completes_one_file_and_starts_the_next() {
    let host = StandIn::default();
    let pipe = [
        audio("x"),
        audio("one"),
        change_file("two.mkv\0rest"),
        audio("y"),
        audio("two"),
        change_file("three.mkv"),
        audio("z"),
    ];
    assert_eq!(record(&host, AUDIO, &pipe), SUCCESS);
    let files: Vec<_> = host
        .seen
        .disks
        .borrow()
        .iter()
        .map(|disk| (disk.name.clone(), disk.text()))
        .collect();
    assert_eq!(
        files,
        [
            (c"out.mkv".into(), "[head]one[tail]".into()),
            (c"two.mkv".into(), "[head]two[tail]".into()),
            (c"three.mkv".into(), "[head][tail]".into()),
        ]
    );
    host.assert_nothing_left();
}

/// Retired C case `test_change_file_failure_restores_argv` (split from
/// #1464): the next file cannot be opened. Nothing is freed twice.
#[test]
fn a_failed_split_keeps_the_first_file() {
    for (name, headers) in [("/missing/two.mkv", vec![audio("y")]), ("two.mkv", vec![])] {
        let host = StandIn::default();
        let mut pipe = vec![audio("x"), audio("one"), change_file(name)];
        pipe.extend(headers);
        assert_eq!(record(&host, AUDIO, &pipe), ERROR);
        assert!(host.errors().ends_with("Couldn't initialize muxer\n"));
        assert_eq!(host.disk(0).text(), "[head]one[tail]");
        host.assert_nothing_left();
    }
    let host = StandIn::default();
    let pipe = [audio("x"), change_file("two.mkv")[..35].to_vec()];
    assert_eq!(record(&host, AUDIO, &pipe), ERROR);
    assert_eq!(host.disk(0).text(), "[head][tail]");
}

/// FFmpeg may keep a packet until later ones arrive.
#[test]
fn held_packets_stay_as_they_were() {
    let host = StandIn {
        holds: vec![0, 2],
        ..StandIn::default()
    };
    let pipe = [
        audio(""),
        audio("aaaa"),
        audio("bb"),
        audio("cc"),
        audio("d"),
    ];
    assert_eq!(record(&host, AUDIO, &pipe), SUCCESS);
    assert_eq!(host.disk(0).text(), "[head]aaaabbccd[tail]");
    assert_eq!(*host.seen.buffers.borrow(), [68, 66, 66, 65]);
}

/// A panic ends like the C error path: the trailer is written, the file is
/// closed and the exit code is not 0.
#[test]
fn a_panic_does_not_lose_the_recording() {
    let pipe = [audio(""), audio("one"), audio("two")];
    let host = StandIn::with(Fault::PanicInPacket(1));
    assert_eq!(record(&host, AUDIO, &pipe), ERROR);
    assert_eq!(host.disk(0).text(), "[head]one[tail]");
    assert_eq!(
        host.errors(),
        "The recording stopped: internal error in the muxer\n"
    );
    host.assert_nothing_left();

    let host = StandIn::with(Fault::PanicInTrailer);
    assert_eq!(record(&host, AUDIO, &pipe), ERROR);
    assert_eq!(host.disk(0).text(), "[head]onetwo");
    host.assert_nothing_left();

    let host = StandIn::with(Fault::PanicInDisk(0));
    assert_eq!(record(&host, AUDIO, &pipe), ERROR);
    host.assert_nothing_left();

    // In a split: the first file's writer.
    let host = StandIn::with(Fault::PanicInDisk(0));
    let split = [audio(""), audio("one"), change_file("two.mkv"), audio("")];
    assert_eq!(record(&host, AUDIO, &split), ERROR);
    host.assert_nothing_left();
}

/// A disk that fills up ends the recording at the next packet.
#[test]
fn a_full_disk_ends_the_recording() {
    struct Endless(Vec<u8>, usize);
    impl Read for Endless {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let size = (&self.0[self.1..]).read(buffer)?;
            self.1 = (self.1 + size) % self.0.len();
            Ok(size)
        }
    }
    let host = StandIn::with(Fault::Disk(3));
    let packet = message(PacketType::Audio, 0, 0, &[b'x'; 70_000]);
    let code = run(&host, &arguments(AUDIO), Endless(packet, 0));
    assert_eq!(code, ERROR);
    let errors = host.errors();
    assert!(errors.contains("Error writing to 'out.mkv', No space left on device\n"));
    assert!(errors.contains("av_interleaved_write_frame failed: -1: error -1\n"));
    host.assert_nothing_left();
}

const FULL: &str = "Error writing to 'out.mkv', No space left on device\n";

/// An intentional difference from the C (#7971): the end of a short recording
/// is written after the last packet, when nothing asked for errors any more.
#[test]
fn a_disk_that_is_full_at_the_end_is_an_error() {
    let pipe = [audio(""), audio("one")];
    for fault in [Fault::Disk(0), Fault::Close(1)] {
        let host = StandIn::with(fault);
        assert_eq!(record(&host, AUDIO, &pipe), ERROR, "{fault:?}");
        assert_eq!(host.errors(), FULL, "{fault:?}");
        host.assert_nothing_left();
    }
}

/// As above: a file without its index does not play.
#[test]
fn a_trailer_that_fails_is_an_error() {
    let pipe = [audio(""), audio("one")];
    let host = StandIn::with(Fault::Trailer(1, -5));
    assert_eq!(record(&host, AUDIO, &pipe), ERROR);
    assert_eq!(host.errors(), "Couldn't complete 'out.mkv', error -5\n");
    assert_eq!(host.disk(0).text(), "[head]one[tail]");
    host.assert_nothing_left();

    // A container that writes its own files, as HLS.
    let host = StandIn {
        fault: Fault::Trailer(1, -5),
        no_file: true,
        ..StandIn::default()
    };
    assert_eq!(record(&host, AUDIO, &pipe), ERROR);

    // Not to be taken for a refused packet.
    for error in [INVALID_DATA, INVALID_ARGUMENT] {
        let host = StandIn::with(Fault::Trailer(1, error));
        assert_eq!(record(&host, AUDIO, &pipe), ERROR);
        let message = format!("Couldn't complete 'out.mkv', error {error}\n");
        assert_eq!(host.errors(), message);
    }
}

/// As in the main loop: a refused packet does not end the recording, any other
/// error does. The file gets its trailer either way.
#[test]
fn a_held_packet_may_be_refused() {
    let pipe = [audio(""), audio("one")];
    for (error, code, message) in [
        (INVALID_DATA, SUCCESS, ""),
        (INVALID_ARGUMENT, SUCCESS, ""),
        (-5, ERROR, "Couldn't complete 'out.mkv', error -5\n"),
    ] {
        let host = StandIn::with(Fault::Held(error));
        assert_eq!(record(&host, AUDIO, &pipe), code, "{error}");
        assert_eq!(host.errors(), message, "{error}");
        assert_eq!(host.disk(0).text(), "[head]one[tail]", "{error}");
        host.assert_nothing_left();
    }
}

/// The server may close first. There is no file to lose, and OBS would take an
/// error for a lost connection and connect again after a stop.
#[test]
fn a_network_stream_that_ends_is_no_error() {
    let address = AUDIO.replace("out.mkv", "srt://host");
    let pipe = [audio(""), audio("one")];
    let host = StandIn::with(Fault::Trailer(1, -32));
    assert_eq!(record(&host, &address, &pipe), SUCCESS);
    assert_eq!(host.errors(), "");
    host.assert_nothing_left();
}

/// The rest of the recording goes on in the next file, and OBS hears of the
/// damaged one at the end.
#[test]
fn a_file_that_fails_in_a_split_does_not_stop_the_next() {
    for fault in [Fault::Close(1), Fault::Trailer(1, -5)] {
        let host = StandIn::with(fault);
        let pipe = [
            audio(""),
            audio("one"),
            change_file("two.mkv"),
            audio(""),
            audio("two"),
        ];
        assert_eq!(record(&host, AUDIO, &pipe), ERROR, "{fault:?}");
        assert!(host.errors().contains("'out.mkv', "), "{fault:?}");
        assert_eq!(host.disk(1).text(), "[head]two[tail]", "{fault:?}");
        host.assert_nothing_left();
    }
}
