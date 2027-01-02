//! HLS over HTTP (#8322): the helper sends each file with one request and
//! waits for the answer. An intentional difference from the C helper, which
//! loses the end of the stream when the server reads slower than it sends.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::Output;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use super::video_options;
use super::{C, Files, H264, KEY, RUST, files, helper, run, run_with_key, send, text};

/// As the plugin sets them, with half a second per segment: every keyframe of
/// the recording starts one.
const SETTINGS: &str =
    "method=PUT http_persistent=1 ignore_io_errors=1 http_user_agent=libobs/1 hls_time=0.5";

type Answer<'a> = &'a (dyn Fn(usize) -> Option<u16> + Sync);

#[derive(Clone, Copy)]
struct Server<'a> {
    /// Bytes per second; 0 is as fast as they come.
    rate: usize,
    /// The status of the file with this number, from 0. `None` never answers.
    answer: Answer<'a>,
}

const FINE: Answer<'static> = &|_| Some(200);

/// What the server saw.
#[derive(Default)]
struct Seen {
    /// The complete files, in the order they were complete.
    files: Files,
    connections: usize,
    agents: Vec<String>,
}

impl Server<'_> {
    /// Requests of one connection until it ends. `None` is that end.
    fn serve(self, connection: TcpStream, seen: &Mutex<Seen>) -> Option<()> {
        let mut answers = connection.try_clone().ok()?;
        let mut input = BufReader::new(connection);
        let line = |input: &mut BufReader<TcpStream>| {
            let mut line = String::new();
            let size = input.read_line(&mut line).ok()?;
            (size > 0).then(|| line.trim_end().to_owned())
        };
        loop {
            let request = line(&mut input)?;
            let name = request.strip_prefix("PUT /live?")?.split(' ').next()?;
            let (mut size, mut agent) = (None, String::new());
            loop {
                let header = line(&mut input)?;
                let Some((key, value)) = header.split_once(": ") else {
                    break;
                };
                match &key.to_ascii_lowercase()[..] {
                    "content-length" => size = Some(value.parse().ok()?),
                    "user-agent" => value.clone_into(&mut agent),
                    _ => {}
                }
            }
            let mut data = Vec::new();
            if let Some(size) = size {
                self.take(&mut input, size, &mut data)?;
            } else {
                // Chunks, as the C helper sends them.
                loop {
                    let size = usize::from_str_radix(&line(&mut input)?, 16).ok()?;
                    self.take(&mut input, size, &mut data)?;
                    line(&mut input)?;
                    if size == 0 {
                        break;
                    }
                }
            }
            let number = {
                let mut seen = seen.lock().unwrap();
                seen.files.push((name.to_owned(), data));
                seen.agents.push(agent);
                seen.files.len() - 1
            };
            let Some(status) = (self.answer)(number) else {
                // Until the helper gives up.
                let _ = input.read(&mut [0]);
                return None;
            };
            let answer = format!("HTTP/1.1 {status} Status\r\nContent-Length: 0\r\n\r\n");
            answers.write_all(answer.as_bytes()).ok()?;
        }
    }

    fn take(self, input: &mut impl std::io::Read, size: usize, data: &mut Vec<u8>) -> Option<()> {
        let end = data.len() + size;
        while data.len() < end {
            let piece = (end - data.len()).min(1024);
            let start = data.len();
            data.resize(start + piece, 0);
            input.read_exact(&mut data[start..]).ok()?;
            if let Some(time) = (piece * 1_000_000).checked_div(self.rate) {
                thread::sleep(Duration::from_micros(time as u64));
            }
        }
        Some(())
    }
}

/// Streams the recording to `server`.
fn stream(program: &Path, server: Server<'_>) -> (Output, Seen, Duration) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let directory = tempfile::tempdir().unwrap();
    let seen = Mutex::new(Seen::default());
    let started = Instant::now();
    let (output, time) = thread::scope(|scope| {
        scope.spawn(|| {
            loop {
                let (connection, _) = listener.accept().unwrap();
                let first = connection.peek(&mut [0]);
                // The connection below, or one without a request.
                if !matches!(first, Ok(1)) {
                    break;
                }
                seen.lock().unwrap().connections += 1;
                let seen = &seen;
                scope.spawn(move || server.serve(connection, seen));
            }
        });
        let output = run_with_key(
            program,
            directory.path(),
            // The form of the HLS services in rtmp-services.
            &format!("http://{address}/live?cid={KEY}&copy=0&file=out.m3u8"),
            &video_options("h264"),
            KEY,
            SETTINGS,
            send(H264),
        );
        let time = started.elapsed();
        drop(TcpStream::connect(address));
        (output, time)
    });
    assert_eq!(files(directory.path()), [], "a file for an address");
    (output, seen.into_inner().unwrap(), time)
}

/// The same stream to a directory: what has to arrive.
fn on_disk(program: &Path) -> Files {
    let directory = tempfile::tempdir().unwrap();
    let output = run(
        program,
        directory.path(),
        "out.m3u8",
        &video_options("h264"),
        SETTINGS,
        send(H264),
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    files(directory.path())
}

fn is_playlist(name: &str) -> bool {
    name.ends_with(".m3u8")
}

/// The file's name in the address.
fn plain(name: &str) -> &str {
    name.rsplit('=').next().unwrap()
}

/// The last state of each file, as a player would load it.
fn stored(seen: &Seen) -> Files {
    let mut stored = Files::new();
    for (name, data) in &seen.files {
        stored.retain(|(other, _)| other != plain(name));
        stored.push((plain(name).to_owned(), data.clone()));
    }
    stored.sort();
    stored
}

/// Every playlist only names segments that were complete before it.
#[track_caller]
fn assert_order(seen: &Seen) {
    for (at, (name, data)) in seen.files.iter().enumerate() {
        if !is_playlist(name) {
            continue;
        }
        for segment in text(data).lines().filter(|line| !line.starts_with('#')) {
            let complete = seen.files[..at]
                .iter()
                .any(|(name, _)| plain(name) == plain(segment));
            assert!(complete, "a playlist names {segment} too early");
        }
    }
}

#[test]
fn ffmpeg_mux_helper_uploads_everything_to_a_slow_server() {
    let Some(program) = helper(RUST) else {
        return;
    };
    let complete = on_disk(&program);
    let segments = complete.len() - 1;
    assert!(segments >= 4, "{segments} segments");
    for rate in [0, 40_000] {
        let server = Server { rate, answer: FINE };
        let (output, seen, _) = stream(&program, server);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(text(&output.stderr), "");
        assert_order(&seen);
        let stored = stored(&seen);
        let names = |files: &Files| -> Vec<_> { files.iter().map(|file| file.0.clone()).collect() };
        assert_eq!(names(&stored), names(&complete), "{rate}");
        for (ours, file) in stored.iter().zip(&complete) {
            // The playlists differ in the segments' addresses only.
            if !is_playlist(&ours.0) {
                assert!(ours.1 == file.1, "{}: the bytes differ", ours.0);
            }
        }
        let (name, last) = seen.files.last().unwrap();
        assert!(is_playlist(name));
        assert!(text(last).trim_end().ends_with("#EXT-X-ENDLIST"), "{rate}");
        assert_eq!(seen.connections, 1, "a connection for each file");
        assert!(seen.agents.iter().all(|agent| agent == "libobs/1"));
    }
}

/// The difference: the C helper closes the connection on unread data.
#[test]
fn ffmpeg_mux_helper_c_loses_the_end_on_a_slow_server() {
    let Some(program) = helper(C) else {
        return;
    };
    let server = Server {
        rate: 40_000,
        answer: FINE,
    };
    let (output, seen, _) = stream(&program, server);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let end = seen
        .files
        .iter()
        .any(|(_, data)| data.ends_with(b"#EXT-X-ENDLIST\n"));
    assert!(!end, "the C changed");
}

#[test]
fn ffmpeg_mux_helper_reports_an_end_the_server_refuses() {
    let Some(program) = helper(RUST) else {
        return;
    };
    let run = |answer: Answer<'_>| stream(&program, Server { rate: 0, answer });
    let (output, all, _) = run(&|_| Some(500));
    assert_eq!(output.status.code(), Some(255));
    let errors = text(&output.stderr);
    assert_eq!(
        errors,
        "Couldn't upload a part of the stream: the server answered 500\n\
         Couldn't upload the end of the stream: the server answered 500\n"
    );
    // Each file once: a retry would take the time of the next one.
    let (_, fine, _) = run(FINE);
    assert_eq!(all.files.len(), fine.files.len());

    // A loss in the middle does not end the stream, or make its end an error.
    let (output, _, _) = run(&|number| Some(if number == 0 { 503 } else { 200 }));
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        text(&output.stderr),
        "Couldn't upload a part of the stream: the server answered 503\n"
    );
}

/// Takes the whole limit, 15 s, waiting.
#[test]
fn ffmpeg_mux_helper_gives_up_on_a_server_that_never_answers() {
    let Some(program) = helper(RUST) else {
        return;
    };
    let fine = Server {
        rate: 0,
        answer: FINE,
    };
    // The last segment and its playlist are the end of the stream.
    let (_, seen, _) = stream(&program, fine);
    let end = seen.files.len() - 2;
    assert!(end >= 6);
    let server = Server {
        rate: 0,
        answer: &|number| (number < end).then_some(200),
    };
    let (output, _, time) = stream(&program, server);
    assert_eq!(output.status.code(), Some(255), "{output:?}");
    assert!(text(&output.stderr).starts_with("Couldn't upload the end of the stream: "));
    assert!(!text(&output.stderr).contains(KEY));
    let limit = Duration::from_secs(15);
    assert!(time >= limit && time < limit * 5 / 3, "{time:?}");
}
