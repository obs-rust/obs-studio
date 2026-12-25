use obs_mcp::platform::{EndpointOptions, endpoint};
#[test]
fn explicit_endpoint_is_preserved() {
    let path = std::path::PathBuf::from("/test/control.sock");
    assert_eq!(
        endpoint(&EndpointOptions {
            socket: Some(path.clone())
        })
        .unwrap(),
        path
    );
}
#[cfg(unix)]
#[test]
fn private_socket_serves_fragmented_and_multiple_clients_and_cleans_up() {
    use obs_mcp::{
        platform::{SocketServer, connect},
        server::Server,
    };
    use std::{
        io::Write,
        os::unix::fs::PermissionsExt,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
    };
    let directory = tempfile::tempdir().unwrap();
    std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let options = EndpointOptions {
        socket: Some(directory.path().join("control.sock")),
    };
    let socket = SocketServer::bind(&options).unwrap();
    assert_eq!(
        std::fs::metadata(socket.path())
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    assert!(SocketServer::bind(&options).is_err());
    let stop = Arc::new(AtomicBool::new(false));
    struct Guard(Arc<AtomicBool>, Option<std::thread::JoinHandle<()>>);
    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
            self.1.take().unwrap().join().unwrap();
        }
    }
    let flag = stop.clone();
    let _guard = Guard(
        stop,
        Some(std::thread::spawn(move || {
            socket.run(&flag, Server::new).unwrap()
        })),
    );
    let mut a = connect(&options).unwrap();
    let mut b = connect(&options).unwrap();
    a.writer
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,")
        .unwrap();
    b.writer
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n")
        .unwrap();
    let mut line = String::new();
    b.reader.read_line(&mut line).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&line).unwrap()["id"],
        2
    );
    a.writer.write_all(b"\"method\":\"ping\"}\n").unwrap();
    line.clear();
    a.reader.read_line(&mut line).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&line).unwrap()["id"],
        1
    );
    drop(a);
    drop(b);
    drop(_guard);
    assert!(!options.socket.unwrap().exists());
}
#[cfg(unix)]
#[test]
fn refuses_non_socket_and_symlink() {
    use obs_mcp::platform::SocketServer;
    use std::os::unix::fs::{PermissionsExt, symlink};
    let dir = tempfile::tempdir().unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let file = dir.path().join("file");
    std::fs::write(&file, b"keep").unwrap();
    assert!(
        SocketServer::bind(&EndpointOptions {
            socket: Some(file.clone())
        })
        .is_err()
    );
    let link = dir.path().join("link");
    symlink(&file, &link).unwrap();
    assert!(SocketServer::bind(&EndpointOptions { socket: Some(link) }).is_err());
    assert_eq!(std::fs::read(file).unwrap(), b"keep");
}
/// A bound pipe serving `Server::new` on its own thread until it is dropped.
#[cfg(windows)]
struct Serving {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}
#[cfg(windows)]
fn serve(options: &EndpointOptions) -> Serving {
    use obs_mcp::{platform::SocketServer, server::Server};
    use std::{
        sync::{Arc, atomic::AtomicBool},
        thread,
    };
    let pipe = SocketServer::bind(options).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    let thread = thread::spawn(move || {
        pipe.run(&flag, Server::new).unwrap();
    });
    Serving {
        stop,
        thread: Some(thread),
    }
}
#[cfg(windows)]
impl Drop for Serving {
    fn drop(&mut self) {
        use std::sync::atomic::Ordering;
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.join().unwrap();
        }
    }
}
/// One request, one response, over a fresh client connection.
#[cfg(windows)]
fn roundtrip(options: &EndpointOptions, id: u64) {
    use std::io::{BufRead, Write};
    let mut client = obs_mcp::platform::connect(options).unwrap();
    writeln!(
        client.writer,
        "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"ping\"}}"
    )
    .unwrap();
    let mut line = String::new();
    client.reader.read_line(&mut line).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&line).unwrap()["id"],
        id
    );
}
#[cfg(windows)]
#[test]
fn named_pipe_serves_a_client_and_removes_the_name() {
    use obs_mcp::platform::{SocketServer, connect};
    let options = EndpointOptions {
        socket: Some(std::path::PathBuf::from(r"\\.\pipe\obs-rust-4455-client")),
    };
    let serving = serve(&options);
    // FILE_FLAG_FIRST_PIPE_INSTANCE: the name is taken while the server lives.
    assert!(SocketServer::bind(&options).is_err());
    roundtrip(&options, 7);
    drop(serving);
    // Closing the last server handle removes the name.
    assert!(connect(&options).is_err());
}
#[cfg(windows)]
#[test]
fn named_pipe_serves_clients_one_after_another() {
    let options = EndpointOptions {
        socket: Some(std::path::PathBuf::from(
            r"\\.\pipe\obs-rust-4455-sequential",
        )),
    };
    let _serving = serve(&options);
    // The single instance recycles: the second `connect` waits through
    // ERROR_PIPE_BUSY until the server disconnects the first client.
    roundtrip(&options, 1);
    roundtrip(&options, 2);
}
#[cfg(windows)]
#[test]
fn named_pipe_proxy_relays_requests_and_responses() {
    use obs_mcp::platform::proxy_with;
    use std::io::Cursor;
    let options = EndpointOptions {
        socket: Some(std::path::PathBuf::from(r"\\.\pipe\obs-rust-4455-proxy")),
    };
    let _serving = serve(&options);
    let mut requests =
        Cursor::new(b"{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"ping\"}\n".to_vec());
    let mut responses = Vec::new();
    proxy_with(&options, &mut requests, &mut responses).unwrap();
    let line = String::from_utf8(responses).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(line.trim_end()).unwrap()["id"],
        9
    );
}
#[cfg(windows)]
#[test]
fn named_pipe_rejects_unknown_name() {
    use obs_mcp::platform::connect;
    let options = EndpointOptions {
        socket: Some(std::path::PathBuf::from(r"\\.\pipe\obs-rust-4455-absent")),
    };
    assert!(connect(&options).is_err());
}

#[cfg(unix)]
#[test]
fn shutdown_discards_requests_already_buffered_after_cancellation() {
    use obs_mcp::{
        platform::{SocketServer, connect},
        server::{Server, ToolAnnotations, ToolError, ToolRegistry, TypedTool},
        tools::EmptyInput,
    };
    use std::{
        io::Write,
        os::unix::fs::PermissionsExt,
        sync::{
            Arc,
            atomic::{AtomicBool, AtomicUsize, Ordering},
        },
    };
    struct Cancel {
        stop: Arc<AtomicBool>,
        calls: Arc<AtomicUsize>,
    }
    impl TypedTool for Cancel {
        type Input = EmptyInput;
        type Output = EmptyInput;
        const NAME: &'static str = "cancel_test";
        const ANNOTATIONS: ToolAnnotations = ToolAnnotations::MUTATING;
        fn description(&self) -> &'static str {
            "Cancel the test server"
        }
        fn call(&self, _: EmptyInput) -> Result<EmptyInput, ToolError> {
            self.calls.fetch_add(1, Ordering::AcqRel);
            self.stop.store(true, Ordering::Release);
            Ok(EmptyInput {})
        }
    }
    let directory = tempfile::tempdir().unwrap();
    std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let options = EndpointOptions {
        socket: Some(directory.path().join("control.sock")),
    };
    let socket = SocketServer::bind(&options).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let calls = Arc::new(AtomicUsize::new(0));
    let flag = stop.clone();
    let count = calls.clone();
    struct Guard(Arc<AtomicBool>, Option<std::thread::JoinHandle<()>>);
    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
            self.1.take().unwrap().join().unwrap();
        }
    }
    let thread = std::thread::spawn(move || {
        socket
            .run(&flag, || {
                let mut tools = ToolRegistry::default();
                tools.register(Box::new(Cancel {
                    stop: flag.clone(),
                    calls: count.clone(),
                }));
                Server::with_tools(tools)
            })
            .unwrap()
    });
    let guard = Guard(stop, Some(thread));
    let mut connection = connect(&options).unwrap();
    connection.writer.write_all(concat!(
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{\"name\":\"cancel_test\",\"arguments\":{}}}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"cancel_test\",\"arguments\":{}}}\n"
    ).as_bytes()).unwrap();
    let mut reply = String::new();
    connection.reader.read_line(&mut reply).unwrap();
    drop(guard);
    assert_eq!(calls.load(Ordering::Acquire), 1);
}

#[cfg(unix)]
#[test]
fn macos_default_endpoint_falls_back_when_xdg_runtime_dir_unset() {
    use obs_mcp::platform::resolve_default_endpoint;
    use std::ffi::OsStr;
    use std::path::PathBuf;

    // XDG_RUNTIME_DIR still takes precedence when set.
    let xdg = resolve_default_endpoint(
        Some(OsStr::new("/run/user/501")),
        Some(OsStr::new("/var/folders/xx/T")),
        501,
        true,
    )
    .expect("xdg precedence");
    assert_eq!(
        xdg,
        PathBuf::from("/run/user/501/obs-studio-rust/control.sock")
    );

    // On macOS without XDG_RUNTIME_DIR, fall back to a per-uid private dir in TMPDIR.
    let mac = resolve_default_endpoint(None, Some(OsStr::new("/var/folders/xx/T")), 501, true)
        .expect("macos TMPDIR fallback");
    assert_eq!(
        mac,
        PathBuf::from("/var/folders/xx/T/obs-studio-rust-501/control.sock")
    );

    // Overly long TMPDIR falls back to /tmp so sun_path stays under macOS's 104-byte limit.
    let long_tmp = format!("/{}", "a".repeat(95));
    let capped = resolve_default_endpoint(None, Some(OsStr::new(&long_tmp)), 501, true)
        .expect("macos sun_path fallback");
    assert_eq!(
        capped,
        PathBuf::from("/tmp/obs-studio-rust-501/control.sock")
    );
    assert!(capped.as_os_str().len() < 100);

    // Non-macOS Unix keeps requiring XDG_RUNTIME_DIR when unset.
    assert!(resolve_default_endpoint(None, Some(OsStr::new("/tmp")), 1000, false).is_err());
}

#[cfg(windows)]
#[test]
fn named_pipe_proxy_does_not_hang_on_notification() {
    use obs_mcp::platform::proxy_with;
    use std::io::Cursor;
    let options = EndpointOptions {
        socket: Some(std::path::PathBuf::from(
            r"\\.\pipe\obs-rust-7036-notification",
        )),
    };
    let _serving = serve(&options);
    let mut requests = Cursor::new(
        concat!(
            "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":11,\"method\":\"ping\"}\n"
        )
        .as_bytes()
        .to_vec(),
    );
    let mut responses = Vec::new();
    proxy_with(&options, &mut requests, &mut responses).unwrap();
    let line = String::from_utf8(responses).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(line.trim_end()).unwrap()["id"],
        11
    );
}
/// Flatpak's `--filesystem=xdg-run/obs-studio-rust:create` creates the shared
/// socket directory with mode 0755, which made the server refuse to start in
/// the Flatpak (#7189). A directory this user owns is made private instead.
#[cfg(unix)]
#[test]
fn own_shared_socket_directory_is_made_private() {
    use obs_mcp::platform::{SocketServer, connect};
    use std::os::unix::fs::PermissionsExt;
    let runtime = tempfile::tempdir().unwrap();
    std::fs::set_permissions(runtime.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let shared = runtime.path().join("obs-studio-rust");
    std::fs::create_dir(&shared).unwrap();
    std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o755)).unwrap();
    let options = EndpointOptions {
        socket: Some(shared.join("control.sock")),
    };
    let socket = SocketServer::bind(&options).expect("bind in the Flatpak-created directory");
    let mode =
        |path: &std::path::Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&shared), 0o700);
    assert_eq!(mode(socket.path()), 0o600);
    assert!(connect(&options).is_ok());
}
#[cfg(target_os = "linux")]
fn thread_voluntary_ctxt_switches() -> u64 {
    let status = std::fs::read_to_string("/proc/thread-self/status").unwrap();
    status
        .lines()
        .find_map(|line| line.strip_prefix("voluntary_ctxt_switches:"))
        .and_then(|v| v.trim().parse().ok())
        .expect("voluntary_ctxt_switches in /proc/thread-self/status")
}
/// Waits until the thread is blocked in `poll` and returns whether that call
/// has no timeout, so that only an event can end it. The kernel shows a blocked
/// thread's system call as its number and arguments in hexadecimal.
#[cfg(target_os = "linux")]
fn blocks_without_timeout(thread: &std::path::Path) -> bool {
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let call = std::fs::read_to_string(thread.join("syscall")).unwrap();
        let mut fields = call.split_whitespace();
        let number = fields.next().and_then(|n| n.parse::<u32>().ok());
        let third = fields.nth(2).and_then(|arg| arg.strip_prefix("0x"));
        let third = third.and_then(|arg| u64::from_str_radix(arg, 16).ok());
        match (std::env::consts::ARCH, number, third) {
            // poll(fds, nfds, int timeout): -1 is no timeout.
            ("x86_64", Some(7), Some(timeout)) => {
                return timeout & 0xffff_ffff == 0xffff_ffff;
            }
            // ppoll(fds, nfds, const struct timespec *timeout, ..): null is no timeout.
            ("x86_64", Some(271), Some(timeout)) | ("aarch64", Some(73), Some(timeout)) => {
                return timeout == 0;
            }
            _ => (),
        }
        assert!(
            Instant::now() < deadline,
            "the server thread is not blocked in poll: {call}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}
/// Regression test for #7444: an idle control socket must block on readiness
/// instead of waking up at 500 Hz in `park_timeout(2ms)`.
///
/// Shutdown is checked without a limit on its wall time, which failed on a busy
/// machine (#7922): the server waits without a timeout, so it returns only if
/// `stop()` wakes it. The 30 s limits only end a test that would hang.
#[cfg(target_os = "linux")]
#[test]
fn idle_socket_server_does_not_busy_poll() {
    use obs_mcp::{
        platform::{SocketServer, StopSignal, connect},
        server::Server,
    };
    use std::{io::Write, os::unix::fs::PermissionsExt, sync::mpsc, time::Duration};
    let dir = tempfile::tempdir().unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let options = EndpointOptions {
        socket: Some(dir.path().join("idle.sock")),
    };
    let socket = SocketServer::bind(&options).unwrap();
    let stop = StopSignal::new().unwrap();
    let thread_stop = stop.clone();
    let (thread_tx, thread_rx) = mpsc::channel();
    let (wakeups_tx, wakeups_rx) = mpsc::channel();
    let handle = std::thread::spawn(move || {
        let thread = std::fs::read_link("/proc/thread-self").unwrap();
        thread_tx.send(thread).unwrap();
        let before = thread_voluntary_ctxt_switches();
        socket.run_until(&thread_stop, Server::new).unwrap();
        let after = thread_voluntary_ctxt_switches();
        wakeups_tx.send(after.saturating_sub(before)).unwrap();
    });
    let thread = std::path::Path::new("/proc").join(thread_rx.recv().unwrap());
    std::thread::sleep(Duration::from_millis(250));
    // Verify a live request wakes the blocked poll loop immediately.
    let mut client = connect(&options).unwrap();
    client
        .writer
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"ping\"}\n")
        .unwrap();
    let mut line = String::new();
    client.reader.read_line(&mut line).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&line).unwrap()["id"],
        7
    );
    drop(client);
    std::thread::sleep(Duration::from_millis(150));
    assert!(
        blocks_without_timeout(&thread),
        "the idle SocketServer waits with a timeout"
    );
    stop.stop();
    let wakeups = wakeups_rx
        .recv_timeout(Duration::from_secs(30))
        .expect("stop() did not wake the blocked SocketServer");
    handle.join().unwrap();
    assert!(
        wakeups <= 8,
        "idle SocketServer woke {wakeups} times across 400 ms + 1 request (expected <= 8)"
    );
}
