//! Unix sockets and descriptor relay; no host code escapes this module.
#![allow(
    unsafe_code,
    reason = "Unix owner checks and stdin polling require libc"
)]
use super::EndpointOptions;
use crate::server::Server;
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::TcpListener,
    os::unix::{
        fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt},
        io::{AsRawFd, FromRawFd, OwnedFd, RawFd},
        net::{UnixListener, UnixStream},
    },
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
const MAX_FRAME: usize = 16 * 1024 * 1024;
/// Maximum Unix `sun_path` length with headroom for macOS (104 bytes including NUL).
const MAX_UNIX_SOCKET_PATH: usize = 100;

struct StopInner {
    flag: Arc<AtomicBool>,
    read_fd: OwnedFd,
    write_fd: Mutex<Option<OwnedFd>>,
}

/// Event-driven shutdown signal that wakes blocking `poll` loops immediately
/// with zero idle timer wakeups (#7444).
#[derive(Clone)]
pub struct StopSignal(Arc<StopInner>);

impl StopSignal {
    /// Creates an unsignaled stop handle backed by a non-blocking `CLOEXEC` pipe.
    ///
    /// # Errors
    /// Returns OS pipe or `fcntl` failures.
    pub fn new() -> io::Result<Self> {
        let mut fds = [-1 as libc::c_int; 2];
        // SAFETY: `fds` is a valid 2-element array for `pipe(2)`.
        if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: both descriptors were freshly created by `pipe(2)`.
        let read_fd = unsafe { OwnedFd::from_raw_fd(fds[0]) };
        // SAFETY: as above.
        let write_fd = unsafe { OwnedFd::from_raw_fd(fds[1]) };
        for fd in [read_fd.as_raw_fd(), write_fd.as_raw_fd()] {
            // SAFETY: setting FD_CLOEXEC and O_NONBLOCK on our newly created pipe fds.
            unsafe {
                let flags = libc::fcntl(fd, libc::F_GETFD);
                if flags < 0 || libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) < 0 {
                    return Err(io::Error::last_os_error());
                }
                let status = libc::fcntl(fd, libc::F_GETFL);
                if status < 0 || libc::fcntl(fd, libc::F_SETFL, status | libc::O_NONBLOCK) < 0 {
                    return Err(io::Error::last_os_error());
                }
            }
        }
        Ok(Self(Arc::new(StopInner {
            flag: Arc::new(AtomicBool::new(false)),
            read_fd,
            write_fd: Mutex::new(Some(write_fd)),
        })))
    }

    /// Marks the signal stopped and closes the wake pipe so any blocking waiter
    /// returns immediately.
    pub fn stop(&self) {
        self.0.flag.store(true, Ordering::Release);
        if let Ok(mut guard) = self.0.write_fd.lock() {
            // Dropping the write end makes `read_fd` level-triggered POLLHUP forever.
            let _ = guard.take();
        }
    }

    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.0.flag.load(Ordering::Acquire)
    }

    #[must_use]
    pub fn flag(&self) -> &Arc<AtomicBool> {
        &self.0.flag
    }

    fn wake_fd(&self) -> RawFd {
        self.0.read_fd.as_raw_fd()
    }
}

/// Blocks until `listener` has a pending TCP connection or `stop` is signaled.
/// Returns `Ok(false)` when stopped.
///
/// # Errors
/// Returns `poll(2)` errors other than `EINTR`.
pub fn wait_tcp_accept(listener: &TcpListener, stop: &StopSignal) -> io::Result<bool> {
    loop {
        if stop.is_stopped() {
            return Ok(false);
        }
        let mut fds = [
            libc::pollfd {
                fd: stop.wake_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: listener.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        // SAFETY: `fds` is initialized and valid for the duration of `poll(2)`.
        let rc = unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) };
        if rc < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(err);
        }
        if stop.is_stopped() || fds[0].revents != 0 {
            return Ok(false);
        }
        if fds[1].revents != 0 {
            return Ok(true);
        }
    }
}
/// Resolve the default Unix socket path from explicit env/host inputs.
/// # Errors
/// Fails if no runtime directory is configured.
pub fn resolve_default_endpoint(
    xdg_runtime_dir: Option<&std::ffi::OsStr>,
    tmpdir: Option<&std::ffi::OsStr>,
    uid: u32,
    is_macos: bool,
) -> io::Result<PathBuf> {
    if let Some(dir) = xdg_runtime_dir.filter(|p| !p.is_empty()) {
        return Ok(PathBuf::from(dir).join("obs-studio-rust/control.sock"));
    }
    if is_macos {
        let leaf = format!("obs-studio-rust-{uid}/control.sock");
        if let Some(dir) = tmpdir.filter(|p| !p.is_empty()) {
            let candidate = PathBuf::from(dir).join(&leaf);
            if candidate.as_os_str().len() < MAX_UNIX_SOCKET_PATH {
                return Ok(candidate);
            }
        }
        return Ok(PathBuf::from("/tmp").join(leaf));
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "XDG_RUNTIME_DIR is unset; provide a socket path",
    ))
}
/// Resolve an explicit endpoint or the per-user runtime endpoint.
/// # Errors
/// Fails if no runtime directory is configured.
pub fn endpoint(options: &EndpointOptions) -> io::Result<PathBuf> {
    options.socket.clone().map_or_else(
        || {
            // SAFETY: geteuid has no preconditions.
            let uid = unsafe { libc::geteuid() };
            resolve_default_endpoint(
                std::env::var_os("XDG_RUNTIME_DIR").as_deref(),
                std::env::var_os("TMPDIR").as_deref(),
                uid,
                cfg!(target_os = "macos"),
            )
        },
        Ok,
    )
}
pub struct Connection {
    pub reader: Box<dyn BufRead + Send>,
    pub writer: Box<dyn Write + Send>,
}
fn owned(meta: &fs::Metadata) -> io::Result<()> {
    // SAFETY: geteuid has no preconditions.
    if meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o077 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "endpoint must be owned by this user and private",
        ));
    }
    Ok(())
}
fn validate(path: &std::path::Path) -> io::Result<fs::Metadata> {
    let meta = fs::symlink_metadata(path)?;
    owned(&meta)?;
    if !meta.file_type().is_socket() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "endpoint is not a socket",
        ));
    }
    Ok(meta)
}
/// Connect without starting another OBS instance.
/// # Errors
/// Rejects unsafe endpoints and connection failures.
pub fn connect(options: &EndpointOptions) -> io::Result<Connection> {
    let path = endpoint(options)?;
    validate(&path)?;
    let stream = UnixStream::connect(path)?;
    stream.set_read_timeout(Some(Duration::from_secs(310)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    Ok(Connection {
        reader: Box::new(BufReader::new(stream.try_clone()?)),
        writer: Box::new(stream),
    })
}
pub struct SocketServer {
    listener: UnixListener,
    path: PathBuf,
    identity: (u64, u64),
}
struct UnixPeer {
    stream: UnixStream,
    buffer: Vec<u8>,
    server: Server,
}

fn poll_unix_sockets(
    poll_fds: &mut Vec<libc::pollfd>,
    wake_fd: Option<RawFd>,
    listener_fd: RawFd,
    peers: &[UnixPeer],
    max_peers: usize,
) -> io::Result<bool> {
    poll_fds.clear();
    if let Some(fd) = wake_fd {
        poll_fds.push(libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        });
    }
    poll_fds.push(libc::pollfd {
        fd: if peers.len() < max_peers {
            listener_fd
        } else {
            -1
        },
        events: libc::POLLIN,
        revents: 0,
    });
    for peer in peers {
        poll_fds.push(libc::pollfd {
            fd: peer.stream.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        });
    }
    let timeout_ms = if wake_fd.is_some() { -1 } else { 20 };
    let nfds = libc::nfds_t::try_from(poll_fds.len()).map_err(io::Error::other)?;
    loop {
        // SAFETY: `poll_fds` is valid for `nfds` entries across `poll(2)`.
        let rc = unsafe { libc::poll(poll_fds.as_mut_ptr(), nfds, timeout_ms) };
        if rc < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(err);
        }
        return Ok(!(wake_fd.is_some() && poll_fds[0].revents != 0));
    }
}

fn service_unix_peer(peer: &mut UnixPeer, stop: &AtomicBool) -> bool {
    let mut bytes = [0u8; 8192];
    let mut eof = false;
    loop {
        match peer.stream.read(&mut bytes) {
            Ok(0) => {
                eof = true;
                break;
            }
            Ok(n) => {
                peer.buffer.extend_from_slice(&bytes[..n]);
                if peer.buffer.len() > MAX_FRAME {
                    return false;
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
            Err(_) => return false,
        }
    }
    while let Some(n) = peer
        .buffer
        .iter()
        .position(|b| *b == b'\n')
        .map(|n| n + 1)
        .or_else(|| (eof && !peer.buffer.is_empty()).then_some(peer.buffer.len()))
    {
        if stop.load(Ordering::Acquire) {
            return false;
        }
        let line: Vec<_> = peer.buffer.drain(..n).collect();
        let mut response = Vec::new();
        if peer.server.serve(line.as_slice(), &mut response).is_err() {
            return false;
        }
        if peer.stream.set_nonblocking(false).is_err() {
            return false;
        }
        let result = peer
            .stream
            .set_write_timeout(Some(Duration::from_secs(1)))
            .and_then(|()| peer.stream.write_all(&response));
        if result.is_err() || peer.stream.set_nonblocking(true).is_err() {
            return false;
        }
    }
    !eof
}

impl SocketServer {
    /// Bind a private socket, refusing active endpoints and non-sockets.
    /// # Errors
    /// Fails for unsafe permissions, active endpoints or filesystem errors.
    pub fn bind(options: &EndpointOptions) -> io::Result<Self> {
        let path = endpoint(options)?;
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("socket needs a parent"))?;
        match fs::DirBuilder::new().mode(0o700).create(parent) {
            Ok(()) => (),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e),
        }
        let mut meta = fs::symlink_metadata(parent)?;
        if !meta.is_dir() || meta.file_type().is_symlink() {
            return Err(io::Error::other("socket parent is not a directory"));
        }
        // Flatpak's `--filesystem=xdg-run/obs-studio-rust:create` creates the
        // shared directory 0755. A directory this user owns holds only what
        // this user (or root) put there, so it is made private, not refused.
        // SAFETY: geteuid has no preconditions.
        if meta.uid() == unsafe { libc::geteuid() } && meta.mode() & 0o077 != 0 {
            fs::set_permissions(parent, fs::Permissions::from_mode(0o700))?;
            meta = fs::symlink_metadata(parent)?;
        }
        owned(&meta)?;
        if fs::symlink_metadata(&path).is_ok() {
            validate(&path)?;
            match UnixStream::connect(&path) {
                Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => fs::remove_file(&path)?,
                _ => {
                    return Err(io::Error::new(
                        io::ErrorKind::AddrInUse,
                        "control socket already active",
                    ));
                }
            }
        }
        let listener = UnixListener::bind(&path)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;
        let meta = fs::symlink_metadata(&path)?;
        Ok(Self {
            listener,
            path,
            identity: (meta.dev(), meta.ino()),
        })
    }
    #[must_use]
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
    /// Multiplex clients on the owning backend thread until `stop` is signaled,
    /// blocking in `poll(2)` with zero idle timer wakeups (#7444).
    /// # Errors
    /// Returns listener or poll failures; disconnected clients are isolated.
    pub fn run_until(self, stop: &StopSignal, factory: impl FnMut() -> Server) -> io::Result<()> {
        self.run_inner(stop.flag(), Some(stop.wake_fd()), factory)
    }

    /// Multiplex clients on the owning backend thread. Rendering stays on OBS threads.
    /// # Errors
    /// Returns listener failures; disconnected clients are isolated.
    pub fn run(self, stop: &Arc<AtomicBool>, factory: impl FnMut() -> Server) -> io::Result<()> {
        self.run_inner(stop, None, factory)
    }

    fn run_inner(
        self,
        stop: &Arc<AtomicBool>,
        wake_fd: Option<RawFd>,
        mut factory: impl FnMut() -> Server,
    ) -> io::Result<()> {
        const MAX_PEERS: usize = 32;
        let mut peers: Vec<UnixPeer> = Vec::new();
        let mut poll_fds: Vec<libc::pollfd> = Vec::with_capacity(MAX_PEERS + 2);
        let mut first_pass = true;
        while !stop.load(Ordering::Acquire) {
            if !first_pass
                && !poll_unix_sockets(
                    &mut poll_fds,
                    wake_fd,
                    self.listener.as_raw_fd(),
                    &peers,
                    MAX_PEERS,
                )?
            {
                break;
            }
            first_pass = false;
            if stop.load(Ordering::Acquire) {
                break;
            }
            while peers.len() < MAX_PEERS {
                match self.listener.accept() {
                    Ok((stream, _)) => {
                        stream.set_nonblocking(true)?;
                        peers.push(UnixPeer {
                            stream,
                            buffer: Vec::new(),
                            server: factory(),
                        });
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                    Err(e) => return Err(e),
                }
            }
            peers.retain_mut(|peer| service_unix_peer(peer, stop));
        }
        Ok(())
    }
}
impl Drop for SocketServer {
    fn drop(&mut self) {
        if let Ok(meta) = fs::symlink_metadata(&self.path)
            && (meta.dev(), meta.ino()) == self.identity
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}
/// Relay stdio bytes to an existing instance, preserving newline framing.
/// # Errors
/// Returns connect or relay failures.
pub fn proxy(options: &EndpointOptions) -> io::Result<()> {
    let path = endpoint(options)?;
    validate(&path)?;
    let mut stream = UnixStream::connect(path)?;
    let mut stdin_open = true;
    let mut stdout = io::stdout().lock();
    loop {
        let mut fds = [
            libc::pollfd {
                fd: if stdin_open { 0 } else { -1 },
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: stream.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        // SAFETY: fds is initialized and lives across poll.
        if unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) } < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        let mut bytes = [0u8; 8192];
        if fds[0].revents & (libc::POLLIN | libc::POLLHUP) != 0 {
            // SAFETY: bytes has the supplied writable capacity; fd 0 is stdin.
            let n = unsafe { libc::read(0, bytes.as_mut_ptr().cast(), bytes.len()) };
            if n < 0 {
                return Err(io::Error::last_os_error());
            }
            if n == 0 {
                stdin_open = false;
                stream.shutdown(std::net::Shutdown::Write)?;
            } else {
                stream.write_all(&bytes[..usize::try_from(n).map_err(io::Error::other)?])?;
            }
        }
        if fds[1].revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0 {
            let n = stream.read(&mut bytes)?;
            if n == 0 {
                return Ok(());
            }
            stdout.write_all(&bytes[..n])?;
            stdout.flush()?;
        }
    }
}
#[must_use]
pub fn default_graphics_module() -> String {
    "libobs-opengl".to_owned()
}
/// Fills `buf` with cryptographically secure random bytes from `/dev/urandom`.
/// # Errors
/// Returns I/O errors opening or reading `/dev/urandom`.
pub fn fill_random(buf: &mut [u8]) -> io::Result<()> {
    fs::File::open("/dev/urandom")?.read_exact(buf)
}
/// Writes `bytes` to `path` with owner-only (`0600`) file permissions.
/// # Errors
/// Returns filesystem errors.
pub fn write_private_file(path: &std::path::Path, bytes: &[u8]) -> io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(bytes)?;
    file.flush()?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
}
