//! Opt-in loopback-only Streamable HTTP (MCP 2025-06-18) transport (#7036).
//!
//! Security invariants:
//! - Disabled by default (`HttpConfig::default().enabled == false`).
//! - Binds strictly to `127.0.0.1:<port>` (never `0.0.0.0` or `::`).
//! - Validates `Host` (DNS rebinding protection) and optional `Origin` (CSRF
//!   protection) against loopback literals only.
//! - Requires a non-empty bearer token verified in constant time.

use std::{
    fmt::Write as _,
    io::{self, BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use serde::{Deserialize, Serialize};

use crate::{platform, protocol::parse_request, server::Server};

/// Default loopback TCP port for the opt-in Streamable HTTP MCP transport.
pub const DEFAULT_HTTP_PORT: u16 = 4456;

const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 16 * 1024 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(5);
const TOKEN_BYTES: usize = 32;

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

/// Generates a 64-character lowercase hex bearer token from OS CSPRNG entropy.
///
/// # Errors
/// Returns an I/O error if OS entropy cannot be read.
pub fn generate_token() -> io::Result<String> {
    let mut raw = [0u8; TOKEN_BYTES];
    platform::fill_random(&mut raw)?;
    let mut hex = String::with_capacity(TOKEN_BYTES * 2);
    for byte in raw {
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Ok(hex)
}

/// Constant-time byte slice equality for bearer tokens.
#[must_use]
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Validates that an HTTP `Host` header strictly targets loopback on `expected_port`.
#[must_use]
pub fn is_loopback_host(host: &str, expected_port: u16) -> bool {
    let trimmed = host.trim();
    if trimmed.is_empty() {
        return false;
    }
    let (name, port) = if let Some(rest) = trimmed.strip_prefix('[') {
        let Some((inner, after)) = rest.split_once(']') else {
            return false;
        };
        let port = match after {
            "" => None,
            s => s.strip_prefix(':').and_then(|p| p.parse::<u16>().ok()),
        };
        if !after.is_empty() && port.is_none() {
            return false;
        }
        (inner, port)
    } else if let Some((h, p)) = trimmed.rsplit_once(':') {
        let Ok(parsed) = p.parse::<u16>() else {
            return false;
        };
        (h, Some(parsed))
    } else {
        (trimmed, None)
    };
    if let Some(p) = port
        && p != expected_port
    {
        return false;
    }
    name.eq_ignore_ascii_case("127.0.0.1")
        || name.eq_ignore_ascii_case("localhost")
        || name == "::1"
}

/// Validates that an optional HTTP `Origin` header strictly targets loopback.
#[must_use]
pub fn is_allowed_origin(origin: &str) -> bool {
    let trimmed = origin.trim();
    let Some(rest) = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("HTTP://"))
    else {
        return false;
    };
    for prefix in ["127.0.0.1", "localhost", "[::1]"] {
        if let Some(after) = strip_ascii_prefix(rest, prefix)
            && (after.is_empty() || after.starts_with(':') || after.starts_with('/'))
        {
            return true;
        }
    }
    false
}

fn strip_ascii_prefix<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

/// Bound loopback-only Streamable HTTP server.
pub struct HttpServer {
    listener: TcpListener,
    addr: SocketAddr,
    token: String,
}

struct ParsedRequest {
    method: String,
    path: String,
    host: Option<String>,
    origin: Option<String>,
    authorization: Option<String>,
    body: Vec<u8>,
}

enum HttpOutcome {
    Response {
        status: &'static str,
        extra_header: Option<&'static str>,
        content_type: Option<&'static str>,
        body: Vec<u8>,
    },
}

impl HttpServer {
    /// Binds strictly to `127.0.0.1:<port>` when enabled with a non-empty token.
    ///
    /// # Errors
    /// Refuses disabled configs, empty tokens, or bind failures.
    pub fn bind(config: &HttpConfig) -> io::Result<Self> {
        if !config.enabled {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "MCP HTTP transport is disabled",
            ));
        }
        if config.token.trim().is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "MCP HTTP transport requires a non-empty bearer token",
            ));
        }
        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], config.port)))?;
        let addr = listener.local_addr()?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            listener,
            addr,
            token: config.token.clone(),
        })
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

    /// Serves HTTP requests until `stop` is signaled, blocking on OS readiness
    /// with zero idle timer wakeups (#7444).
    ///
    /// # Errors
    /// Returns listener or OS wait errors.
    pub fn run_until(
        self,
        stop: &platform::StopSignal,
        mut factory: impl FnMut() -> Server,
    ) -> io::Result<()> {
        let mut server = factory();
        while !stop.is_stopped() {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    let _ = self.handle_connection(stream, &mut server);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    if !platform::wait_tcp_accept(&self.listener, stop)? {
                        break;
                    }
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// Serves HTTP requests until `stop` becomes true.
    ///
    /// # Errors
    /// Returns listener errors.
    pub fn run(
        self,
        stop: &Arc<AtomicBool>,
        mut factory: impl FnMut() -> Server,
    ) -> io::Result<()> {
        let mut server = factory();
        while !stop.load(Ordering::Acquire) {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    let _ = self.handle_connection(stream, &mut server);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    std::thread::park_timeout(Duration::from_millis(5));
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn handle_connection(&self, mut stream: TcpStream, server: &mut Server) -> io::Result<()> {
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(IO_TIMEOUT))?;
        stream.set_write_timeout(Some(IO_TIMEOUT))?;
        let parsed = match read_http_request(&stream) {
            Ok(req) => req,
            Err(status) => {
                return write_http_response(
                    &mut stream,
                    HttpOutcome::Response {
                        status,
                        extra_header: None,
                        content_type: None,
                        body: Vec::new(),
                    },
                );
            }
        };
        let outcome = self.dispatch_request(&parsed, server);
        write_http_response(&mut stream, outcome)
    }

    fn dispatch_request(&self, req: &ParsedRequest, server: &mut Server) -> HttpOutcome {
        let Some(host) = req.host.as_deref() else {
            return plain_status("403 Forbidden", None);
        };
        if !is_loopback_host(host, self.addr.port()) {
            return plain_status("403 Forbidden", None);
        }
        if let Some(origin) = req.origin.as_deref()
            && !is_allowed_origin(origin)
        {
            return plain_status("403 Forbidden", None);
        }
        if !self.is_authorized(req.authorization.as_deref()) {
            return plain_status(
                "401 Unauthorized",
                Some("WWW-Authenticate: Bearer realm=\"obs-mcp\""),
            );
        }
        if req.path != "/mcp" && req.path != "/mcp/" {
            return plain_status("404 Not Found", None);
        }
        match req.method.as_str() {
            "POST" => handle_post(&req.body, server),
            "DELETE" => plain_status("204 No Content", None),
            _ => plain_status("405 Method Not Allowed", Some("Allow: POST, DELETE")),
        }
    }

    fn is_authorized(&self, header: Option<&str>) -> bool {
        let Some(value) = header else {
            return false;
        };
        let Some(token) = strip_ascii_prefix(value.trim(), "Bearer ") else {
            return false;
        };
        constant_time_eq(token.trim().as_bytes(), self.token.as_bytes())
    }
}

fn plain_status(status: &'static str, extra_header: Option<&'static str>) -> HttpOutcome {
    HttpOutcome::Response {
        status,
        extra_header,
        content_type: None,
        body: Vec::new(),
    }
}

fn handle_post(body: &[u8], server: &mut Server) -> HttpOutcome {
    let Ok(text) = std::str::from_utf8(body) else {
        return plain_status("400 Bad Request", None);
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return plain_status("400 Bad Request", None);
    }
    let (status, response) = match parse_request(trimmed) {
        Ok(request) => match server.handle(&request) {
            Some(reply) => ("200 OK", Some(reply)),
            None => return plain_status("202 Accepted", None),
        },
        Err(error) => ("400 Bad Request", Some(error)),
    };
    let payload = response
        .and_then(|r| serde_json::to_vec(&r).ok())
        .unwrap_or_default();
    HttpOutcome::Response {
        status,
        extra_header: None,
        content_type: Some("application/json"),
        body: payload,
    }
}

fn read_http_request(stream: &TcpStream) -> Result<ParsedRequest, &'static str> {
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();
    let line_len = reader
        .read_line(&mut request_line)
        .map_err(|_| "400 Bad Request")?;
    if line_len == 0 || line_len > MAX_HEADER_BYTES {
        return Err("400 Bad Request");
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().ok_or("400 Bad Request")?.to_owned();
    let raw_target = parts.next().ok_or("400 Bad Request")?;
    let path = raw_target
        .split_once('?')
        .map_or(raw_target, |(p, _)| p)
        .to_owned();

    let mut total_headers = line_len;
    let mut host = None;
    let mut origin = None;
    let mut authorization = None;
    let mut content_length = 0usize;
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line).map_err(|_| "400 Bad Request")?;
        if n == 0 {
            return Err("400 Bad Request");
        }
        total_headers = total_headers.saturating_add(n);
        if total_headers > MAX_HEADER_BYTES {
            return Err("431 Request Header Fields Too Large");
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((name, val)) = trimmed.split_once(':') {
            let value = val.trim();
            if name.eq_ignore_ascii_case("host") {
                host = Some(value.to_owned());
            } else if name.eq_ignore_ascii_case("origin") {
                origin = Some(value.to_owned());
            } else if name.eq_ignore_ascii_case("authorization") {
                authorization = Some(value.to_owned());
            } else if name.eq_ignore_ascii_case("content-length") {
                content_length = value.parse::<usize>().map_err(|_| "400 Bad Request")?;
                if content_length > MAX_BODY_BYTES {
                    return Err("413 Payload Too Large");
                }
            }
        }
    }

    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader
            .read_exact(&mut body)
            .map_err(|_| "400 Bad Request")?;
    }
    Ok(ParsedRequest {
        method,
        path,
        host,
        origin,
        authorization,
        body,
    })
}

fn write_http_response(stream: &mut TcpStream, outcome: HttpOutcome) -> io::Result<()> {
    let HttpOutcome::Response {
        status,
        extra_header,
        content_type,
        body,
    } = outcome;
    let mut head = format!(
        "HTTP/1.1 {status}\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    if let Some(ct) = content_type {
        let _ = write!(&mut head, "Content-Type: {ct}\r\n");
    }
    if let Some(extra) = extra_header {
        let _ = write!(&mut head, "{extra}\r\n");
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    if !body.is_empty() {
        stream.write_all(&body)?;
    }
    stream.flush()
}
