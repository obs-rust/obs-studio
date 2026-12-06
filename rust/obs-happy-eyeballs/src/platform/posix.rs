//! BSD sockets, `getaddrinfo` and `poll` for the POSIX hosts.

use super::ResolveError;
use crate::policy::Family;
use std::ffi::{CStr, CString};
use std::io;
use std::mem;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, SocketAddrV6};
use std::os::fd::RawFd;
use std::ptr;
use std::time::Duration;

/// A POSIX socket descriptor.
pub type RawSocket = RawFd;

/// `INVALID_SOCKET` from `<sys/socket.h>` / libobs' POSIX stand-in.
pub const INVALID_SOCKET: RawSocket = -1;

/// `EAGAIN`, the `happy_eyeballs_try()` "not finished" result.
pub const EAGAIN: i32 = libc::EAGAIN;
/// `ETIMEDOUT`, the `happy_eyeballs_timedwait()` timeout result.
pub const ETIMEDOUT: i32 = libc::ETIMEDOUT;
/// `EINVAL`, the invalid-argument result the C API documents.
pub const EINVAL: i32 = libc::EINVAL;

/// A descriptor that closes on drop. The C API's winner is leaked so the
/// caller, not this crate, owns and closes it.
#[derive(Debug)]
pub struct Socket(RawSocket);

impl Socket {
    pub fn new(family: Family) -> io::Result<Self> {
        let family = family_number(family);
        #[cfg(target_os = "linux")]
        let socket_type = libc::SOCK_STREAM | libc::SOCK_CLOEXEC;
        #[cfg(not(target_os = "linux"))]
        let socket_type = libc::SOCK_STREAM;

        // SAFETY: a plain socket(2) call with the constants above.
        let fd = unsafe { libc::socket(family, socket_type, libc::IPPROTO_TCP) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let socket = Self(fd);

        #[cfg(not(target_os = "linux"))]
        {
            // SAFETY: fd is live and owned by `socket`.
            let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
            if flags < 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: as above; setting FD_CLOEXEC on a live descriptor.
            if unsafe { libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) } < 0 {
                return Err(io::Error::last_os_error());
            }
        }

        // SAFETY: fd is live; F_GETFL/F_SETFL do not take ownership.
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        if flags < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: as above.
        if unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
            return Err(io::Error::last_os_error());
        }

        Ok(socket)
    }

    /// Return the winning socket to blocking mode, as the C connector leaves
    /// it: the TLS handshake and the block reads that follow expect a
    /// blocking socket.
    pub fn set_blocking(&self) -> io::Result<()> {
        // SAFETY: fd is live and owned by `self`; F_GETFL/F_SETFL do not take
        // ownership.
        let flags = unsafe { libc::fcntl(self.0, libc::F_GETFL) };
        if flags < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: as above.
        if unsafe { libc::fcntl(self.0, libc::F_SETFL, flags & !libc::O_NONBLOCK) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Start a non-blocking connect. `Ok(true)` means connected already,
    /// `Ok(false)` means the connect is pending.
    pub fn connect(&self, address: &SocketAddr) -> io::Result<bool> {
        let (storage, length) = to_sockaddr(address);
        // SAFETY: `storage` is a valid sockaddr of `length` bytes for the whole
        // call, and `self.0` is a live socket.
        let result = unsafe {
            libc::connect(
                self.0,
                ptr::from_ref(&storage).cast::<libc::sockaddr>(),
                length,
            )
        };
        if result == 0 {
            return Ok(true);
        }

        let error = io::Error::last_os_error();
        match error.raw_os_error() {
            Some(code) if code == libc::EINPROGRESS || code == libc::EALREADY => Ok(false),
            _ => Err(error),
        }
    }

    /// Read the result of a completed non-blocking connect.
    pub fn finish_connect(&self) -> io::Result<()> {
        let mut error = 0;
        let mut length = mem::size_of::<libc::c_int>() as libc::socklen_t;
        // SAFETY: a live socket and a writable SO_ERROR integer.
        let result = unsafe {
            libc::getsockopt(
                self.0,
                libc::SOL_SOCKET,
                libc::SO_ERROR,
                ptr::from_mut(&mut error).cast(),
                &mut length,
            )
        };
        if result < 0 {
            return Err(io::Error::last_os_error());
        }
        if error != 0 {
            return Err(io::Error::from_raw_os_error(error));
        }
        Ok(())
    }

    pub fn bind(&self, address: &SocketAddr) -> io::Result<()> {
        let (storage, length) = to_sockaddr(address);
        // SAFETY: `storage` outlives the call and describes `length` bytes.
        let result = unsafe {
            libc::bind(
                self.0,
                ptr::from_ref(&storage).cast::<libc::sockaddr>(),
                length,
            )
        };
        if result < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub fn set_nosigpipe(&self) {
        #[cfg(any(
            target_os = "macos",
            target_os = "ios",
            target_os = "freebsd",
            target_os = "openbsd",
            target_os = "netbsd",
            target_os = "dragonfly"
        ))]
        {
            let one: libc::c_int = 1;
            // SAFETY: a live socket and a readable integer option.
            unsafe {
                libc::setsockopt(
                    self.0,
                    libc::SOL_SOCKET,
                    libc::SO_NOSIGPIPE,
                    ptr::from_ref(&one).cast(),
                    mem::size_of_val(&one) as libc::socklen_t,
                );
            }
        }
    }

    pub fn raw(&self) -> RawSocket {
        self.0
    }

    pub fn leak(self) -> RawSocket {
        let raw = self.0;
        mem::forget(self);
        raw
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        // SAFETY: the descriptor is owned by this Socket and closed once.
        unsafe {
            libc::close(self.0);
        }
    }
}

/// Close a descriptor the C API handed to its caller.
pub fn close_raw(socket: RawSocket) {
    // SAFETY: the caller passes the winner descriptor exactly once.
    unsafe {
        libc::close(socket);
    }
}

fn family_number(family: Family) -> libc::c_int {
    match family {
        Family::V4 => libc::AF_INET,
        Family::V6 => libc::AF_INET6,
    }
}

fn to_sockaddr(address: &SocketAddr) -> (libc::sockaddr_storage, libc::socklen_t) {
    // SAFETY: sockaddr_storage is a plain, all-zeroes-initializable buffer.
    let mut storage: libc::sockaddr_storage = unsafe { mem::zeroed() };
    match address {
        SocketAddr::V4(address) => {
            let target = ptr::from_mut(&mut storage).cast::<libc::sockaddr_in>();
            // SAFETY: `target` is aligned storage large enough for sockaddr_in.
            // Writing zero first covers `sin_len` on the BSD hosts.
            unsafe {
                target.write(mem::zeroed());
                (*target).sin_family = libc::AF_INET as libc::sa_family_t;
                (*target).sin_port = address.port().to_be();
                (*target).sin_addr = libc::in_addr {
                    s_addr: u32::from_ne_bytes(address.ip().octets()),
                };
            }
            (
                storage,
                mem::size_of::<libc::sockaddr_in>() as libc::socklen_t,
            )
        }
        SocketAddr::V6(address) => {
            let target = ptr::from_mut(&mut storage).cast::<libc::sockaddr_in6>();
            // SAFETY: `target` is aligned storage large enough for sockaddr_in6.
            // Writing zero first covers `sin6_len` on the BSD hosts.
            unsafe {
                target.write(mem::zeroed());
                (*target).sin6_family = libc::AF_INET6 as libc::sa_family_t;
                (*target).sin6_port = address.port().to_be();
                (*target).sin6_flowinfo = address.flowinfo();
                (*target).sin6_addr = libc::in6_addr {
                    s6_addr: address.ip().octets(),
                };
                (*target).sin6_scope_id = address.scope_id();
            }
            (
                storage,
                mem::size_of::<libc::sockaddr_in6>() as libc::socklen_t,
            )
        }
    }
}

/// Resolve with the original `AI_ADDRCONFIG` hints and keep the resolver's
/// order and duplicates.
pub fn resolve(
    hostname: &str,
    port: u16,
    family: Option<Family>,
) -> Result<Vec<SocketAddr>, ResolveError> {
    let hostname = CString::new(hostname).map_err(|_| ResolveError {
        code: libc::EAI_NONAME,
        message: "Name or service not known".to_owned(),
    })?;
    let service = CString::new(port.to_string()).expect("a port has no NUL");

    // SAFETY: `addrinfo` is plain data and zero is the documented reset.
    let mut hints: libc::addrinfo = unsafe { mem::zeroed() };
    hints.ai_family = match family {
        Some(Family::V4) => libc::AF_INET,
        Some(Family::V6) => libc::AF_INET6,
        None => libc::AF_UNSPEC,
    };
    hints.ai_socktype = libc::SOCK_STREAM;
    hints.ai_protocol = libc::IPPROTO_TCP;
    hints.ai_flags = libc::AI_ADDRCONFIG;

    let mut result: *mut libc::addrinfo = ptr::null_mut();
    // SAFETY: the C strings and hints are valid for the call; the result is
    // freed by `Addrinfo` below.
    let code = unsafe {
        libc::getaddrinfo(
            hostname.as_ptr(),
            service.as_ptr(),
            ptr::from_ref(&hints),
            &mut result,
        )
    };
    if code != 0 {
        // SAFETY: gai_strerror returns a static NUL-terminated string.
        let message = unsafe { CStr::from_ptr(libc::gai_strerror(code)) }
            .to_string_lossy()
            .into_owned();
        return Err(ResolveError { code, message });
    }

    let guard = Addrinfo(result);
    let mut addresses = Vec::new();
    let mut cursor = guard.0;
    while !cursor.is_null() {
        // SAFETY: getaddrinfo returned a linked list of valid addrinfo nodes.
        let node = unsafe { &*cursor };
        if !node.ai_addr.is_null() {
            let address = match node.ai_family {
                libc::AF_INET
                    if node.ai_addrlen as usize >= mem::size_of::<libc::sockaddr_in>() =>
                {
                    // SAFETY: the node says it holds an IPv4 sockaddr.
                    let sin = unsafe { &*node.ai_addr.cast::<libc::sockaddr_in>() };
                    Some(SocketAddr::V4(SocketAddrV4::new(
                        Ipv4Addr::from(sin.sin_addr.s_addr.to_ne_bytes()),
                        u16::from_be(sin.sin_port),
                    )))
                }
                libc::AF_INET6
                    if node.ai_addrlen as usize >= mem::size_of::<libc::sockaddr_in6>() =>
                {
                    // SAFETY: the node says it holds an IPv6 sockaddr.
                    let sin6 = unsafe { &*node.ai_addr.cast::<libc::sockaddr_in6>() };
                    Some(SocketAddr::V6(SocketAddrV6::new(
                        Ipv6Addr::from(sin6.sin6_addr.s6_addr),
                        u16::from_be(sin6.sin6_port),
                        sin6.sin6_flowinfo,
                        sin6.sin6_scope_id,
                    )))
                }
                _ => None,
            };
            if let Some(address) = address {
                addresses.push(address);
            }
        }
        cursor = node.ai_next;
    }

    Ok(addresses)
}

struct Addrinfo(*mut libc::addrinfo);

impl Drop for Addrinfo {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the pointer came from getaddrinfo and is freed once.
            unsafe {
                libc::freeaddrinfo(self.0);
            }
        }
    }
}

/// `WSAPoll`/`poll` over the pending candidates, in the C's worker order.
pub fn wait_connect(sockets: &[&Socket], timeout: Duration) -> io::Result<Vec<usize>> {
    let mut descriptors: Vec<libc::pollfd> = sockets
        .iter()
        .map(|socket| libc::pollfd {
            fd: socket.0,
            events: libc::POLLOUT,
            revents: 0,
        })
        .collect();
    if descriptors.is_empty() {
        return Ok(Vec::new());
    }

    let milliseconds = i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX);
    loop {
        // SAFETY: the pollfd slice is valid for the call.
        let result = unsafe {
            libc::poll(
                descriptors.as_mut_ptr(),
                descriptors.len() as libc::nfds_t,
                milliseconds,
            )
        };
        if result >= 0 {
            break;
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(libc::EINTR) {
            return Err(error);
        }
    }

    Ok(descriptors
        .iter()
        .enumerate()
        .filter_map(|(index, descriptor)| (descriptor.revents != 0).then_some(index))
        .collect())
}

/// LibreOffice/Windows COMODO probe: only Windows blocks DNS this way.
pub fn dns_blocked() -> Option<(i32, String)> {
    None
}

/// Parse a C `struct sockaddr_storage` supplied by the public API.
///
/// # Safety
/// `storage` must point to at least `length` readable bytes containing a
/// `struct sockaddr` with a supported family.
pub unsafe fn addr_from_storage(storage: *const u8, length: u32) -> Option<SocketAddr> {
    if storage.is_null() || (length as usize) < mem::size_of::<libc::sa_family_t>() {
        return None;
    }
    // SAFETY: the caller promises the buffer is readable.
    let family = unsafe { storage.cast::<libc::sa_family_t>().read_unaligned() } as libc::c_int;
    match family {
        libc::AF_INET if length as usize >= mem::size_of::<libc::sockaddr_in>() => {
            // SAFETY: family and length describe a sockaddr_in.
            let sin = unsafe { storage.cast::<libc::sockaddr_in>().read_unaligned() };
            Some(SocketAddr::V4(SocketAddrV4::new(
                Ipv4Addr::from(sin.sin_addr.s_addr.to_ne_bytes()),
                u16::from_be(sin.sin_port),
            )))
        }
        libc::AF_INET6 if length as usize >= mem::size_of::<libc::sockaddr_in6>() => {
            // SAFETY: family and length describe a sockaddr_in6.
            let sin6 = unsafe { storage.cast::<libc::sockaddr_in6>().read_unaligned() };
            Some(SocketAddr::V6(SocketAddrV6::new(
                Ipv6Addr::from(sin6.sin6_addr.s6_addr),
                u16::from_be(sin6.sin6_port),
                sin6.sin6_flowinfo,
                sin6.sin6_scope_id,
            )))
        }
        _ => None,
    }
}

/// Copy a winner address into the caller's `struct sockaddr_storage`.
///
/// # Safety
/// `out` must point to at least `capacity` writable bytes.
pub unsafe fn copy_addr(address: &SocketAddr, out: *mut u8, capacity: usize) -> u32 {
    if out.is_null() {
        return 0;
    }
    let (storage, length) = to_sockaddr(address);
    let length = length as usize;
    if length > capacity {
        return 0;
    }
    // SAFETY: the caller promises `capacity` writable bytes and length <= it.
    unsafe {
        ptr::copy_nonoverlapping(ptr::from_ref(&storage).cast::<u8>(), out, length);
    }
    length as u32
}
