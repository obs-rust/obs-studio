//! Fallback for platforms with no local control transport (not Unix, not
//! Windows). `stdio` stays supported everywhere.
use super::EndpointOptions;
use std::{
    io,
    net::TcpListener,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Clone)]
pub struct StopSignal(Arc<AtomicBool>);

impl StopSignal {
    pub fn new() -> io::Result<Self> {
        Ok(Self(Arc::new(AtomicBool::new(false))))
    }

    pub fn stop(&self) {
        self.0.store(true, Ordering::Release);
    }

    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }

    #[must_use]
    pub fn flag(&self) -> &Arc<AtomicBool> {
        &self.0
    }
}

pub fn wait_tcp_accept(_: &TcpListener, _: &StopSignal) -> io::Result<bool> {
    Err(unavailable())
}
pub struct Connection {
    pub reader: Box<dyn io::BufRead + Send>,
    pub writer: Box<dyn io::Write + Send>,
}
fn unavailable() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "local control transport unavailable on this platform; use stdio",
    )
}
pub fn endpoint(options: &EndpointOptions) -> io::Result<std::path::PathBuf> {
    options.socket.clone().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "no local control transport on this platform; provide a socket path",
        )
    })
}
pub fn connect(_: &EndpointOptions) -> io::Result<Connection> {
    Err(unavailable())
}
pub fn proxy(_: &EndpointOptions) -> io::Result<()> {
    Err(unavailable())
}
#[must_use]
pub fn default_graphics_module() -> String {
    "libobs-d3d11".to_owned()
}
pub fn fill_random(_: &mut [u8]) -> io::Result<()> {
    Err(unavailable())
}
pub fn write_private_file(_: &std::path::Path, _: &[u8]) -> io::Result<()> {
    Err(unavailable())
}

pub struct SocketServer;
impl SocketServer {
    pub fn bind(_: &EndpointOptions) -> io::Result<Self> {
        Err(unavailable())
    }
    pub fn run_until(
        self,
        _: &StopSignal,
        _: impl FnMut() -> crate::server::Server,
    ) -> io::Result<()> {
        Err(unavailable())
    }
    pub fn run(
        self,
        _: &std::sync::Arc<std::sync::atomic::AtomicBool>,
        _: impl FnMut() -> crate::server::Server,
    ) -> io::Result<()> {
        Err(unavailable())
    }
}
