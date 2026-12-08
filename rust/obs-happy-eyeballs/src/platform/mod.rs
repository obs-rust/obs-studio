//! The host boundary (obs-rust/obs-studio#323): the only place in this crate
//! that selects on the host or names a native socket API. The safe connector
//! sees one neutral socket/resolver/poll surface; POSIX uses BSD sockets and
//! Winsock provides the Windows child.

use crate::policy::Family;
use std::net::SocketAddr;
use std::time::Duration;

/// A `getaddrinfo` failure: its own result code and message, not `errno`.
#[derive(Debug, Clone)]
pub struct ResolveError {
    /// The `getaddrinfo` result (`EAI_*`, or the Winsock `WSAHOST_NOT_FOUND`
    /// family of codes).
    pub code: i32,
    /// `gai_strerror()` of `code`.
    pub message: String,
}

cfg_select! {
    unix => {
        #[allow(unsafe_code)] // BSD sockets, sockaddr conversion and poll
        mod posix;
        pub use posix::{
            EAGAIN, EINVAL, ETIMEDOUT, INVALID_SOCKET, RawSocket, Socket, addr_from_storage,
            close_raw, copy_addr, dns_blocked, resolve, wait_connect,
        };
    }
    windows => {
        #[allow(unsafe_code)] // Winsock, sockaddr conversion and WSAPoll
        mod windows;
        pub use windows::{
            EAGAIN, EINVAL, ETIMEDOUT, INVALID_SOCKET, RawSocket, Socket, addr_from_storage,
            close_raw, copy_addr, dns_blocked, resolve, wait_connect,
        };
    }
}

/// The address family selector for resolution; `None` is `AF_UNSPEC`.
pub fn family_of(address: &SocketAddr) -> Family {
    Family::of(address)
}

/// A resolver that keeps the C's `AI_ADDRCONFIG` and family hint.
pub fn resolve_for(
    hostname: &str,
    port: u16,
    bind: Option<&SocketAddr>,
) -> Result<Vec<SocketAddr>, ResolveError> {
    let family = bind.map(Family::of);
    resolve(hostname, port, family)
}

/// Poll `sockets` until one connects/fails or `timeout` expires, returning
/// indices into `sockets` whose `connect()` has completed.
pub fn wait_for_connect(sockets: &[&Socket], timeout: Duration) -> std::io::Result<Vec<usize>> {
    wait_connect(sockets, timeout)
}
