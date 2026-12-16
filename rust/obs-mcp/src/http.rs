//! Opt-in loopback-only Streamable HTTP (MCP 2025-06-18) transport (#7036).

use std::{
    io,
    net::SocketAddr,
    sync::{Arc, atomic::AtomicBool},
};

use serde::{Deserialize, Serialize};

use crate::server::Server;

/// Default loopback TCP port for the opt-in Streamable HTTP MCP transport.
pub const DEFAULT_HTTP_PORT: u16 = 4456;

/// Configuration for the opt-in loopback Streamable HTTP transport.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpConfig {
    /// Disabled by default so installs open zero network ports unless opted in.
    pub enabled: bool,
    /// Loopback TCP port (`127.0.0.1:<port>`). Use `0` in tests for an ephemeral port.
    pub port: u16,
    /// Required bearer token (`Authorization: Bearer <token>`).
    pub token: String,
}

impl Default for HttpConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            port: DEFAULT_HTTP_PORT,
            token: String::new(),
        }
    }
}

/// Generates a 64-character hex bearer token from OS CSPRNG entropy.
///
/// # Errors
/// Returns an I/O error if OS entropy cannot be read.
pub fn generate_token() -> io::Result<String> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "unimplemented",
    ))
}

/// Constant-time byte slice equality for bearer tokens.
#[must_use]
pub fn constant_time_eq(_a: &[u8], _b: &[u8]) -> bool {
    false
}

/// Validates that an HTTP `Host` header strictly targets loopback on `expected_port`.
#[must_use]
pub fn is_loopback_host(_host: &str, _expected_port: u16) -> bool {
    false
}

/// Validates that an optional HTTP `Origin` header strictly targets loopback.
#[must_use]
pub fn is_allowed_origin(_origin: &str) -> bool {
    false
}

/// Bound loopback-only Streamable HTTP server.
pub struct HttpServer {
    addr: SocketAddr,
}

impl HttpServer {
    /// Binds strictly to `127.0.0.1:<port>` when enabled with a non-empty token.
    ///
    /// # Errors
    /// Refuses disabled configs, empty tokens, or bind failures.
    pub fn bind(_config: &HttpConfig) -> io::Result<Self> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "unimplemented",
        ))
    }

    /// The bound loopback address.
    #[must_use]
    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// The Streamable HTTP endpoint URL (`http://127.0.0.1:<port>/mcp`).
    #[must_use]
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/mcp", self.addr.port())
    }

    /// Serves HTTP requests until `stop` becomes true.
    ///
    /// # Errors
    /// Returns listener errors.
    pub fn run(
        self,
        _stop: &Arc<AtomicBool>,
        _factory: impl FnMut() -> Server,
    ) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "unimplemented",
        ))
    }
}
