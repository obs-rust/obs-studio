//! The built `obs-ffmpeg-mux` process (#7693), alone and next to
//! `obs-ffmpeg-mux-c-reference`, the original C helper. Tier 2 runs them
//! (`rust/tools/linux-validate/mcp-tests.sh`); elsewhere, without the
//! variables that name the two programs, there is nothing to run.
//!
//! `ffmpeg_mux_helper/record.py` made the `.pipe` files: two seconds of
//! testsrc2 with B-frames and a sine, as the plugin sends them.

use std::fs;
use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const H264: &[u8] = include_bytes!("ffmpeg_mux_helper/h264-aac.pipe");
const HEVC: &[u8] = include_bytes!("ffmpeg_mux_helper/hevc-aac.pipe");
/// `struct ffm_packet_info`.
const INFO: usize = 32;
const AUDIO: u32 = 1;
const CHANGE_FILE: u32 = 2;

const RUST: &str = "OBS_FFMPEG_MUX_HELPER";
const C: &str = "OBS_FFMPEG_MUX_HELPER_C";

fn helper(variable: &str) -> Option<PathBuf> {
    let path = std::env::var_os(variable).map(PathBuf::from);
    assert!(
        path.is_some() || std::env::var_os("OBS_FFMPEG_MUX_REQUIRE_HELPER").is_none(),
        "{variable} is not set"
    );
    path
}

fn message(kind: u32, index: u32, size: u32, pts: i64) -> Vec<u8> {
    let mut info = Vec::with_capacity(INFO);
    for time in [pts, pts] {
        info.extend(time.to_ne_bytes());
    }
    for field in [size, index, kind, 1] {
        info.extend(field.to_ne_bytes());
    }
    info
}

/// The messages of a recorded stream, the headers first.
fn messages(stream: &[u8]) -> Vec<&[u8]> {
    let (mut rest, mut all) = (stream, Vec::new());
    while !rest.is_empty() {
        let size = u32::from_ne_bytes(rest[16..20].try_into().unwrap());
        let (message, more) = rest.split_at(INFO + usize::try_from(size).unwrap());
        all.push(message);
        rest = more;
    }
    all
}

/// The stream in two files.
fn split(stream: &[u8], next: &Path) -> Vec<u8> {
    let all = messages(stream);
    let (headers, packets) = all.split_at(2);
    let (first, second) = packets.split_at(packets.len() / 2);
    let name = next.to_str().unwrap().as_bytes();
    let change = message(CHANGE_FILE, 0, u32::try_from(name.len()).unwrap(), 0);
    let headers = headers.concat();
    [
        headers.clone(),
        first.concat(),
        change,
        name.to_vec(),
        headers,
        second.concat(),
    ]
    .concat()
}

fn video_options(codec: &str) -> Vec<String> {
    format!("1 1 {codec} 40 128 96 1 1 1 1 1 0 30000 1001 0 aac Track_1 32 48000 1024 1024 2")
        .split(' ')
        .map(Into::into)
        .collect()
}

fn audio_options(codec: &str) -> Vec<String> {
    format!("0 1 {codec} a 128 48000 1024 0 2")
        .split(' ')
        .map(Into::into)
        .collect()
}

/// Runs a helper in `directory`, so both see the same file names. `feed`
/// writes the pipe; the helper may close it early.
fn run(
    program: &Path,
    directory: &Path,
    file: &str,
    options: &[String],
    settings: &str,
    feed: impl FnOnce(&mut std::process::ChildStdin),
) -> Output {
    run_with_key(program, directory, file, options, "", settings, feed)
}

fn run_with_key(
    program: &Path,
    directory: &Path,
    file: &str,
    options: &[String],
    key: &str,
    settings: &str,
    feed: impl FnOnce(&mut std::process::ChildStdin),
) -> Output {
    let mut child = Command::new(program)
        .current_dir(directory)
        .arg(file)
        .args(options)
        .args([key, settings])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The helper prints far less than a pipe holds.
    feed(&mut child.stdin.take().unwrap());
    child.wait_with_output().unwrap()
}

fn send(data: &[u8]) -> impl FnOnce(&mut std::process::ChildStdin) + '_ {
    move |pipe| {
        let _ = pipe.write_all(data);
    }
}

fn text(data: &[u8]) -> &str {
    core::str::from_utf8(data).unwrap()
}

/// Each file's name and content, by name.
type Files = Vec<(String, Vec<u8>)>;

fn files(directory: &Path) -> Files {
    let mut files: Vec<_> = fs::read_dir(directory)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            let name = entry.file_name().into_string().unwrap();
            (name, fs::read(entry.path()).unwrap())
        })
        .collect();
    files.sort();
    files
}

/// Runs both helpers and checks that nothing differs: files, exit code and
/// messages. Returns what the Rust helper made.
#[track_caller]
fn same(file: &str, options: &[String], settings: &str, pipe: &[u8]) -> Option<(Output, Files)> {
    let (rust, c) = (helper(RUST)?, helper(C)?);
    let [ours, theirs] = [rust, c].map(|program| {
        let directory = tempfile::tempdir().unwrap();
        let output = run(
            &program,
            directory.path(),
            file,
            options,
            settings,
            send(pipe),
        );
        (output, files(directory.path()))
    });
    assert_eq!(ours.0.status, theirs.0.status, "{file}");
    assert_eq!(text(&ours.0.stderr), text(&theirs.0.stderr), "{file}");
    assert_eq!(text(&ours.0.stdout), text(&theirs.0.stdout), "{file}");
    let names = |files: &[(String, Vec<u8>)]| -> Vec<_> {
        files
            .iter()
            .map(|(name, data)| (name.clone(), data.len()))
            .collect()
    };
    assert_eq!(names(&ours.1), names(&theirs.1), "{file}");
    assert!(ours.1 == theirs.1, "{file}: the bytes differ");
    Some(ours)
}

/// Matroska writes random IDs without this.
const EXACT: &str = "fflags=+bitexact";
const FRAGMENTED: &str = "movflags=frag_keyframe+empty_moov+delay_moov";
/// Not the settings of [`ffmpeg_mux_helper_keeps_recordings_that_ffmpeg_reads_back`]:
/// the C helper damages those files, never twice in the same way.
const CONTAINERS: [(&str, &str); 5] = [
    ("out.mkv", EXACT),
    ("out.mp4", ""),
    ("out.mp4", FRAGMENTED),
    ("out.mov", ""),
    ("out.ts", ""),
];

#[test]
fn ffmpeg_mux_helper_records_the_same_files_as_the_c() {
    for (codec, stream) in [("h264", H264), ("hevc", HEVC)] {
        for (file, settings) in CONTAINERS {
            let Some((output, files)) = same(file, &video_options(codec), settings, stream) else {
                return;
            };
            assert_eq!(output.status.code(), Some(0), "{codec} {file}");
            assert_eq!(text(&output.stderr), "");
            // Everything but the messages' own headers is in the file.
            let packets = stream.len() - messages(stream).len() * INFO;
            assert!(files[0].1.len() > packets, "{codec} {file}");
        }
    }
}

#[test]
fn ffmpeg_mux_helper_splits_like_the_c() {
    for (codec, stream) in [("h264", H264), ("hevc", HEVC)] {
        for (file, settings) in CONTAINERS {
            let next = file.replace("out", "next");
            let pipe = split(stream, Path::new(&next));
            let Some((output, files)) = same(file, &video_options(codec), settings, &pipe) else {
                return;
            };
            assert_eq!(output.status.code(), Some(0), "{codec} {file}");
            assert_eq!(files.len(), 2);
            assert!(files.iter().all(|(_, data)| data.len() > stream.len() / 4));
        }
    }
}

/// OBS died in the middle of a message: all packets before it are in a
/// complete file, and the exit code says so.
///
/// Retired C case `test_main_reports_packet_failure` (split from #1464).
#[test]
fn ffmpeg_mux_helper_exit_status_reports_a_cut_off_packet() {
    let all = messages(H264);
    let kept = all[..90].concat();
    let next = all[90];
    let whole = |file, settings, pipe: &[u8]| same(file, &video_options("h264"), settings, pipe);
    for (file, settings) in CONTAINERS {
        let Some((_, complete)) = whole(file, settings, &kept) else {
            return;
        };
        let pipe = [&kept, &next[..INFO + 5]].concat();
        let (output, files) = whole(file, settings, &pipe).unwrap();
        assert_eq!(output.status.code(), Some(255));
        assert!(files == complete, "{file}: a packet is missing");

        // The C did not say this.
        let program = helper(RUST).unwrap();
        let directory = tempfile::tempdir().unwrap();
        let pipe = [&kept, &next[..INFO - 5]].concat();
        let options = video_options("h264");
        let output = run(
            &program,
            directory.path(),
            file,
            &options,
            settings,
            send(&pipe),
        );
        assert_eq!(output.status.code(), Some(255));
        assert_eq!(text(&output.stderr), DAMAGED);
        assert!(self::files(directory.path()) == complete, "{file}");
    }
}

/// Retired C case `test_failed_open_cleanup` (split from #1464), as far as a
/// user sees it; the stand-in tests check that the output is freed.
#[test]
fn ffmpeg_mux_helper_fails_when_the_file_cannot_be_created() {
    let options = video_options("h264");
    for (file, reason) in [
        ("missing/out.mkv", "No such file or directory"),
        (".", "Couldn't find an appropriate muxer"),
    ] {
        let Some((output, files)) = same(file, &options, "", H264) else {
            return;
        };
        assert_eq!(output.status.code(), Some(255));
        assert!(text(&output.stderr).contains(reason), "{output:?}");
        assert!(text(&output.stderr).ends_with("Couldn't initialize muxer\n"));
        assert_eq!(files, []);
    }
    let program = helper(RUST).unwrap();
    // No permission. Root may write anywhere, so not a mode but /proc.
    let output = run(
        &program,
        Path::new("/proc"),
        "out.mkv",
        &options,
        "",
        send(H264),
    );
    assert_eq!(output.status.code(), Some(255));
    assert!(text(&output.stderr).starts_with("Couldn't open 'out.mkv', "));
}

/// The plugin tells the user that the encoder does not fit the container.
#[test]
fn ffmpeg_mux_helper_reports_an_unsupported_codec() {
    let pipe = [message(AUDIO, 0, 0, 0), message(AUDIO, 0, 0, 0)].concat();
    let Some((output, _)) = same("out.mp4", &audio_options("wmav2"), "", &pipe) else {
        return;
    };
    assert_eq!(output.status.code(), Some(254), "{output:?}");
    assert!(text(&output.stderr).starts_with("Error opening 'out.mp4': "));
}

#[test]
fn ffmpeg_mux_helper_prints_the_same_about_settings() {
    for settings in ["movflags=frag_keyframe fflags=+bitexact", "no value", "a=b"] {
        let Some((output, _)) = same("out.mp4", &video_options("h264"), settings, H264) else {
            return;
        };
        assert_eq!(output.status.code(), Some(0));
    }
    let program = helper(RUST).unwrap();
    for (count, name) in [(0, "video track count"), (3, "video bitrate")] {
        for program in [&program, &helper(C).unwrap()] {
            let output = Command::new(program)
                .arg("out.mkv")
                .args(&video_options("h264")[..count])
                .stdin(Stdio::null())
                .output()
                .unwrap();
            assert_eq!(output.status.code(), Some(255));
            assert_eq!(
                text(&output.stderr),
                "Couldn't initialize muxer\n",
                "{name}"
            );
            let missing = format!("Missing expected option: '{name}'\n");
            assert_eq!(text(&output.stdout), missing);
        }
    }
}

/// Retired C case `test_change_file_failure_restores_argv` (split from
/// #1464).
#[test]
fn ffmpeg_mux_helper_fails_when_the_next_file_cannot_be_opened() {
    let options = video_options("h264");
    for (file, settings) in CONTAINERS {
        let pipe = split(H264, Path::new("missing/next.mkv"));
        let Some((output, files)) = same(file, &options, settings, &pipe) else {
            return;
        };
        assert_eq!(output.status.code(), Some(255));
        assert!(text(&output.stderr).starts_with("Couldn't open 'missing/next.mkv', "));
        // The first file is the one a recording of only these packets makes.
        let all = messages(H264);
        let first = all[..2 + (all.len() - 2) / 2].concat();
        let (_, complete) = same(file, &options, settings, &first).unwrap();
        assert!(files == complete, "{file}: the first file is damaged");

        // Nothing after the headers, so only the split itself can fail.
        let end = pipe.len() - all[2 + (all.len() - 2) / 2..].concat().len();
        let (output, files) = same(file, &options, settings, &pipe[..end]).unwrap();
        assert_eq!(output.status.code(), Some(255));
        assert!(files == complete, "{file}: the first file is damaged");
    }
}

/// A full disk ends the recording, whenever the helper notices it.
#[cfg(target_os = "linux")]
#[test]
fn ffmpeg_mux_helper_stops_on_a_full_disk() {
    let (Some(rust), Some(c)) = (helper(RUST), helper(C)) else {
        return;
    };
    let packet = [message(AUDIO, 0, 4096, 0), vec![0; 4096]].concat();
    let [ours, theirs] = [rust, c].map(|program| {
        let directory = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink("/dev/full", directory.path().join("out.mkv")).unwrap();
        let options = audio_options("pcm_s16le");
        run(
            &program,
            directory.path(),
            "out.mkv",
            &options,
            EXACT,
            |pipe| {
                pipe.write_all(&message(AUDIO, 0, 0, 0)).unwrap();
                // Until the helper goes. 1 GiB is a helper that never does.
                let sent = (0..262_144).take_while(|_| pipe.write_all(&packet).is_ok());
                assert!(sent.count() < 262_144, "the helper takes everything");
            },
        )
    });
    assert_eq!(ours.status.code(), Some(255));
    assert!(text(&ours.stderr).contains("Error writing to 'out.mkv', No space left on device\n"));
    assert_eq!(ours.status, theirs.status);
    assert_eq!(text(&ours.stderr), text(&theirs.stderr));
}

const DAMAGED: &str = "Received a damaged or incomplete message from OBS\n";

/// Retired C file `test_ffmpeg_mux_protocol.c`: what a damaged pipe says
/// never becomes a size to allocate, an index or an endless read.
#[test]
fn ffmpeg_mux_helper_refuses_a_damaged_message() {
    let Some(program) = helper(RUST) else {
        return;
    };
    let payload = vec![0; 4096];
    let good = [
        message(AUDIO, 0, 0, 0),
        message(AUDIO, 0, 4096, 0),
        payload.clone(),
    ]
    .concat();
    let options = audio_options("pcm_s16le");
    let record = |pipe: &[u8]| {
        let directory = tempfile::tempdir().unwrap();
        let output = run(
            &program,
            directory.path(),
            "out.mkv",
            &options,
            EXACT,
            send(pipe),
        );
        (output, files(directory.path()))
    };
    // The packet of a track that the file does not have is left out.
    let skipped = [message(AUDIO, 1, 4, 0), b"skip".to_vec()].concat();
    let clean = [&good[..], &skipped].concat();
    let (output, complete) = same("out.mkv", &options, EXACT, &clean).unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert!(complete[0].1.len() > payload.len());
    assert!(record(&good).1 == complete);
    for (what, damaged) in [
        ("size", message(AUDIO, 0, u32::MAX, 0)),
        ("type", message(7, 0, 4096, 0)),
        ("track", message(AUDIO, 1 << 31, 64, 0)),
        ("name", message(CHANGE_FILE, 0, u32::MAX, 0)),
    ] {
        // As much as the message claims, so that only refusing it is an error,
        // but at most 1 MiB: more than any small allocation holds, so that a
        // read past one shows.
        let claimed = u32::from_ne_bytes(damaged[16..20].try_into().unwrap());
        let data = vec![b'x'; usize::try_from(claimed).unwrap().min(1 << 20)];
        let (output, files) = record(&[&good[..], &damaged, &data].concat());
        assert_eq!(output.status.code(), Some(255), "{what}");
        assert_eq!(text(&output.stderr), DAMAGED, "{what}");
        assert!(files == complete, "{what}: the file is damaged");
    }
    let with_data = |message: Vec<u8>| [&message[..], b"data"].concat();
    for (what, headers) in [
        ("nothing", vec![]),
        ("another track", with_data(message(AUDIO, 1, 4, 0))),
        (
            "a track far outside",
            with_data(message(AUDIO, i32::MAX as u32, 4, 0)),
        ),
        ("a file change", with_data(message(CHANGE_FILE, 0, 4, 0))),
        ("an unknown type", with_data(message(7, 0, 4, 0))),
        ("oversized", with_data(message(AUDIO, 0, u32::MAX, 0))),
        ("half a header", message(AUDIO, 0, 0, 0)[..9].to_vec()),
        ("no payload", message(AUDIO, 0, 4096, 0)),
    ] {
        let (output, files) = record(&headers);
        assert_eq!(output.status.code(), Some(255), "{what}");
        assert!(text(&output.stderr).ends_with("Couldn't initialize muxer\n"));
        assert_eq!(files, [], "{what}");
    }
}

/// The second file of a split breaks: both files are complete.
#[test]
fn ffmpeg_mux_helper_keeps_both_files_of_a_broken_split() {
    let options = video_options("h264");
    for (file, settings) in CONTAINERS {
        let next = file.replace("out", "next");
        let pipe = split(H264, Path::new(&next));
        let Some((_, complete)) = same(file, &options, settings, &pipe) else {
            return;
        };
        let program = helper(RUST).unwrap();
        let directory = tempfile::tempdir().unwrap();
        let pipe = [&pipe[..], b"part of a header"].concat();
        let output = run(
            &program,
            directory.path(),
            file,
            &options,
            settings,
            send(&pipe),
        );
        assert_eq!(output.status.code(), Some(255));
        assert_eq!(text(&output.stderr), DAMAGED);
        assert!(files(directory.path()) == complete, "{file}");
    }
}

/// An HDR10 recording says so: mastering display and content light level.
#[test]
fn ffmpeg_mux_helper_writes_the_same_hdr_metadata() {
    let options = |luminance: u32| -> Vec<String> {
        format!("1 1 hevc 40 128 96 9 16 9 1 1 {luminance} 30000 1001 0 aac Track_1 32 48000 1024 1024 2")
            .split(' ')
            .map(Into::into)
            .collect()
    };
    for (file, settings) in [("out.mkv", EXACT), ("out.mp4", "")] {
        let Some((output, hdr)) = same(file, &options(1000), settings, HEVC) else {
            return;
        };
        assert_eq!(output.status.code(), Some(0), "{file}");
        let (_, without) = same(file, &options(0), settings, HEVC).unwrap();
        assert!(hdr[0].1.len() > without[0].1.len(), "{file}: no metadata");
    }
}

/// OBS's five channels are 4.1, not FFmpeg's default of 5.0.
#[test]
fn ffmpeg_mux_helper_writes_the_same_five_channels() {
    let options: Vec<_> = "0 1 pcm_s16le a 128 48000 1024 0 5"
        .split(' ')
        .map(Into::into)
        .collect();
    let pipe = [
        message(AUDIO, 0, 0, 0),
        message(AUDIO, 0, 10_240, 0),
        vec![7; 10_240],
    ]
    .concat();
    let Some((output, _)) = same("out.mov", &options, "", &pipe) else {
        return;
    };
    assert_eq!(output.status.code(), Some(0));
}

const KEY: &str = "secret-key";

/// Sends a recording to an address, with the stream key in it. Returns what
/// arrived.
fn serve(program: &Path, codec: &str, stream: &[u8]) -> (Output, Vec<u8>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let directory = tempfile::tempdir().unwrap();
    let (output, received) = std::thread::scope(|scope| {
        let server = scope.spawn(|| {
            let mut received = Vec::new();
            let (mut connection, _) = listener.accept().unwrap();
            connection.read_to_end(&mut received).unwrap();
            received
        });
        let output = run_with_key(
            program,
            directory.path(),
            &format!("tcp://{address}/{KEY}"),
            &video_options(codec),
            KEY,
            "",
            send(stream),
        );
        // Ends the wait for a helper that never connected.
        drop(TcpStream::connect(address));
        (output, server.join().unwrap())
    });
    assert_eq!(files(directory.path()), [], "a file for an address");
    (output, received)
}

#[test]
fn ffmpeg_mux_helper_sends_the_same_to_the_network() {
    let (Some(rust), Some(c)) = (helper(RUST), helper(C)) else {
        return;
    };
    for (codec, stream) in [("h264", H264), ("hevc", HEVC)] {
        let [ours, theirs] = [&rust, &c].map(|program| serve(program, codec, stream));
        assert_eq!(ours.0.status.code(), Some(0), "{codec}");
        assert_eq!(ours.0, theirs.0, "{codec}");
        assert!(ours.1 == theirs.1, "{codec}: the bytes differ");
        // MPEG-TS packets, and all of the recording.
        assert_eq!(ours.1.len() % 188, 0, "{codec}");
        assert!(ours.1.iter().step_by(188).all(|&byte| byte == 0x47));
        assert!(ours.1.len() > stream.len() - messages(stream).len() * INFO);
    }
}

/// The messages name the address or path without the stream key.
#[test]
fn ffmpeg_mux_helper_hides_the_stream_key() {
    let (Some(rust), Some(c)) = (helper(RUST), helper(C)) else {
        return;
    };
    // Port 1 is never given to a program that asks for any free port.
    for (file, message) in [
        (
            "tcp://127.0.0.1:1/secret-key",
            "Couldn't open 'tcp://127.0.0.1:1/{stream_key}', Connection refused\n",
        ),
        (
            "missing/secret-key.mkv",
            "Couldn't open 'missing/{stream_key}.mkv', No such file or directory\n",
        ),
        (
            "secret-key.unknown",
            "Couldn't find an appropriate muxer for '{stream_key}.unknown'\n",
        ),
    ] {
        let [ours, theirs] = [&rust, &c].map(|program| {
            let directory = tempfile::tempdir().unwrap();
            run_with_key(
                program,
                directory.path(),
                file,
                &video_options("h264"),
                KEY,
                "",
                send(H264),
            )
        });
        assert_eq!(ours, theirs, "{file}");
        assert_eq!(ours.status.code(), Some(255), "{file}");
        assert!(text(&ours.stderr).starts_with(message), "{file}: {ours:?}");
        assert!(!text(&ours.stderr).contains(KEY), "{file}");
    }
}

/// The data of every packet, cut at the start codes of the video: containers
/// put the length there instead.
fn pieces(stream: &[u8]) -> Vec<Vec<u8>> {
    let mut pieces = Vec::new();
    for message in &messages(stream)[2..] {
        let mut rest = &message[INFO..];
        while let Some(at) = rest.windows(3).position(|bytes| bytes == [0, 0, 1]) {
            pieces.push(rest[..at].to_vec());
            rest = &rest[at + 3..];
        }
        pieces.push(rest.to_vec());
    }
    for piece in &mut pieces {
        // The first zero of a longer start code.
        while piece.last() == Some(&0) {
            piece.pop();
        }
    }
    pieces.retain(|piece| !piece.is_empty());
    pieces
}

fn contains(file: &[u8], piece: &[u8]) -> bool {
    file.windows(piece.len()).any(|part| part == piece)
}

/// An intentional difference from the C (#7970). With these settings FFmpeg
/// reads the unfinished file back to move the data behind the index. In the C
/// helper the end of the recording was still in the queue, so it was lost.
#[test]
fn ffmpeg_mux_helper_keeps_recordings_that_ffmpeg_reads_back() {
    let Some(program) = helper(RUST) else {
        return;
    };
    for (codec, stream) in [("h264", H264), ("hevc", HEVC)] {
        for (file, settings) in [
            ("out.mp4", "movflags=faststart"),
            ("out.mov", "movflags=faststart"),
            ("out.mkv", "fflags=+bitexact cues_to_front=1"),
            ("out.flv", "flvflags=add_keyframe_index"),
        ] {
            let record = || {
                let directory = tempfile::tempdir().unwrap();
                let options = video_options(codec);
                let output = run(
                    &program,
                    directory.path(),
                    file,
                    &options,
                    settings,
                    send(stream),
                );
                assert_eq!(output.status.code(), Some(0), "{codec} {file}");
                assert_eq!(text(&output.stderr), "", "{codec} {file}");
                files(directory.path())
            };
            let first = record();
            let missing = pieces(stream)
                .iter()
                .filter(|piece| !contains(&first[0].1, piece))
                .count();
            assert_eq!(missing, 0, "{codec} {file}: data is lost");
            for _ in 0..4 {
                assert!(record() == first, "{codec} {file}: the bytes differ");
            }
        }
    }
}

/// An intentional difference from the C (#7971): the disk is full, and the
/// recording ends before the helper wrote anything. The C says so and exits 0.
#[cfg(target_os = "linux")]
#[test]
fn ffmpeg_mux_helper_reports_a_disk_that_is_full_at_the_end() {
    let (Some(rust), Some(c)) = (helper(RUST), helper(C)) else {
        return;
    };
    for (file, settings) in CONTAINERS {
        let [ours, theirs] = [&rust, &c].map(|program| {
            let directory = tempfile::tempdir().unwrap();
            std::os::unix::fs::symlink("/dev/full", directory.path().join(file)).unwrap();
            let options = video_options("h264");
            run(
                program,
                directory.path(),
                file,
                &options,
                settings,
                send(H264),
            )
        });
        let message = format!("Error writing to '{file}', No space left on device\n");
        assert_eq!(text(&ours.stderr), message);
        assert_eq!(ours.status.code(), Some(255), "{file}");
        assert_eq!(text(&theirs.stderr), message);
        assert_eq!(theirs.status.code(), Some(0), "{file}: the C changed");
    }
}

/// The same (#7971) for a recording so small that the C library holds all of
/// it until the file is closed.
#[cfg(target_os = "linux")]
#[test]
fn ffmpeg_mux_helper_reports_a_full_disk_at_the_close() {
    let (Some(rust), Some(c)) = (helper(RUST), helper(C)) else {
        return;
    };
    let mut stream = message(AUDIO, 0, 0, 0);
    stream.extend(message(AUDIO, 0, 512, 0));
    stream.extend([0; 512]);
    for file in ["out.wav", "out.mkv", "out.aif"] {
        let [ours, theirs] = [&rust, &c].map(|program| {
            let directory = tempfile::tempdir().unwrap();
            std::os::unix::fs::symlink("/dev/full", directory.path().join(file)).unwrap();
            let options = audio_options("pcm_s16le");
            run(program, directory.path(), file, &options, "", send(&stream))
        });
        let message = format!("Error writing to '{file}', No space left on device\n");
        assert_eq!(text(&ours.stderr), message);
        assert_eq!(ours.status.code(), Some(255), "{file}");
        assert_eq!(theirs.status.code(), Some(0), "{file}: the C changed");
    }
}
