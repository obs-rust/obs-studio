//! Winsock sockets, `getaddrinfo` and `WSAPoll` for Windows.

use super::ResolveError;
use crate::policy::Family;
use std::ffi::{CStr, CString};
use std::io;
use std::mem;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, SocketAddrV6};
use std::os::raw::{c_char, c_int, c_void};
use std::ptr;
use std::time::Duration;

/// A Winsock `SOCKET` (`UINT_PTR`).
pub type RawSocket = usize;

/// `INVALID_SOCKET`.
pub const INVALID_SOCKET: RawSocket = usize::MAX;

/// The C runtime's `EAGAIN`, returned by `happy_eyeballs_try()`.
pub const EAGAIN: i32 = 11;
/// The C runtime's `ETIMEDOUT`, returned by `happy_eyeballs_timedwait()`.
pub const ETIMEDOUT: i32 = 138;
/// `EINVAL`, the invalid-argument result the C API documents.
pub const EINVAL: i32 = 22;

const AF_INET: c_int = 2;
const AF_INET6: c_int = 23;
const SOCK_STREAM: c_int = 1;
const IPPROTO_TCP: c_int = 6;
const AI_ADDRCONFIG: c_int = 0x0400;
const WSA_FLAG_OVERLAPPED: u32 = 0x01;
const FIONBIO: c_int = 0x8004_667e_u32 as c_int;
const SOL_SOCKET: c_int = 0xffff;
const SO_ERROR: c_int = 0x1007;
const POLLWRNORM: i16 = 0x0010;
const WSAEWOULDBLOCK: i32 = 10035;
const WSAEINPROGRESS: i32 = 10036;
const WSAEALREADY: i32 = 10037;
const WSAHOST_NOT_FOUND: i32 = 11001;

#[repr(C)]
struct SockAddrIn {
    family: u16,
    port: u16,
    address: [u8; 4],
    zero: [u8; 8],
}

#[repr(C)]
struct SockAddrIn6 {
    family: u16,
    port: u16,
    flowinfo: u32,
    address: [u8; 16],
    scope_id: u32,
}

#[repr(C, align(8))]
struct SockAddrStorage {
    data: [u8; 128],
}

#[repr(C)]
struct AddrInfo {
    flags: c_int,
    family: c_int,
    socktype: c_int,
    protocol: c_int,
    addrlen: usize,
    canonname: *mut c_char,
    address: *mut u8,
    next: *mut AddrInfo,
}

#[repr(C)]
struct WsaPollFd {
    fd: RawSocket,
    events: i16,
    revents: i16,
}

#[repr(C, align(8))]
struct WsaData {
    data: [u8; 512],
}

static WINSOCK: std::sync::Once = std::sync::Once::new();

fn ensure_winsock() {
    WINSOCK.call_once(|| {
        let mut data = WsaData { data: [0; 512] };
        // SAFETY: thread-safe one-time Winsock initialization.
        unsafe {
            WSAStartup(0x0202, &mut data);
        }
    });
}

#[link(name = "ws2_32")]
unsafe extern "system" {
    fn WSAStartup(version: u16, data: *mut WsaData) -> c_int;
    fn WSASocketA(
        af: c_int,
        socket_type: c_int,
        protocol: c_int,
        protocol_info: *mut c_void,
        group: u32,
        flags: u32,
    ) -> RawSocket;
    fn ioctlsocket(socket: RawSocket, command: c_int, argument: *mut u32) -> c_int;
    fn connect(socket: RawSocket, name: *const u8, namelen: c_int) -> c_int;
    fn bind(socket: RawSocket, name: *const u8, namelen: c_int) -> c_int;
    fn getsockopt(
        socket: RawSocket,
        level: c_int,
        option: c_int,
        value: *mut c_char,
        length: *mut c_int,
    ) -> c_int;
    fn closesocket(socket: RawSocket) -> c_int;
    fn WSAPoll(descriptors: *mut WsaPollFd, count: u32, timeout: c_int) -> c_int;
    fn WSAGetLastError() -> c_int;
    fn getaddrinfo(
        node: *const c_char,
        service: *const c_char,
        hints: *const AddrInfo,
        result: *mut *mut AddrInfo,
    ) -> c_int;
    fn freeaddrinfo(info: *mut AddrInfo);
    fn gethostbyname(name: *const c_char) -> *mut c_void;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn FormatMessageA(
        flags: u32,
        source: *const c_void,
        message_id: u32,
        language_id: u32,
        buffer: *mut c_char,
        size: u32,
        arguments: *mut c_void,
    ) -> u32;
}

const FORMAT_MESSAGE_FROM_SYSTEM: u32 = 0x1000;
const FORMAT_MESSAGE_IGNORE_INSERTS: u32 = 0x0200;
const FORMAT_MESSAGE_MAX_WIDTH_MASK: u32 = 0x00ff;
/// `MAKELANGID(LANG_NEUTRAL, SUBLANG_DEFAULT)`.
const LANG_NEUTRAL_SUBLANG_DEFAULT: u32 = 0x0400;
/// `GAI_STRERROR_BUFFER_SIZE`.
const GAI_STRERROR_BUFFER_SIZE: usize = 1024;

/// `gai_strerrorA()`. The Windows SDK has no such export: it is a
/// `WS2TCPIP_INLINE` in `ws2tcpip.h` that formats the system message into a
/// static buffer, so it is done here the same way, into an owned one (#6333).
fn gai_strerror(code: c_int) -> String {
    let mut buffer = [0 as c_char; GAI_STRERROR_BUFFER_SIZE + 1];
    // SAFETY: the buffer holds GAI_STRERROR_BUFFER_SIZE + 1 bytes and is
    // given as GAI_STRERROR_BUFFER_SIZE, as the SDK inline does, so the
    // result stays NUL-terminated; no inserts are read.
    let length = unsafe {
        FormatMessageA(
            FORMAT_MESSAGE_FROM_SYSTEM
                | FORMAT_MESSAGE_IGNORE_INSERTS
                | FORMAT_MESSAGE_MAX_WIDTH_MASK,
            ptr::null(),
            code as u32,
            LANG_NEUTRAL_SUBLANG_DEFAULT,
            buffer.as_mut_ptr(),
            GAI_STRERROR_BUFFER_SIZE as u32,
            ptr::null_mut(),
        )
    };
    if length == 0 {
        return String::new();
    }
    // SAFETY: FormatMessageA wrote a NUL-terminated string into the buffer.
    unsafe { CStr::from_ptr(buffer.as_ptr()) }
        .to_string_lossy()
        .into_owned()
}

/// A Winsock socket that closes on drop. The C API's winner is leaked so the
/// caller owns and closes it.
#[derive(Debug)]
pub struct Socket(RawSocket);

impl Socket {
    pub fn new(family: Family) -> io::Result<Self> {
        ensure_winsock();
        let family = match family {
            Family::V4 => AF_INET,
            Family::V6 => AF_INET6,
        };
        // SAFETY: a plain Winsock socket call.
        let socket = unsafe {
            WSASocketA(
                family,
                SOCK_STREAM,
                IPPROTO_TCP,
                ptr::null_mut(),
                0,
                WSA_FLAG_OVERLAPPED,
            )
        };
        if socket == INVALID_SOCKET {
            return Err(last_error());
        }
        let socket = Self(socket);

        let mut nonblocking: u32 = 1;
        // SAFETY: a live socket and a writable mode word.
        if unsafe { ioctlsocket(socket.0, FIONBIO, &mut nonblocking) } != 0 {
            return Err(last_error());
        }

        Ok(socket)
    }

    /// Return the winning socket to blocking mode, as the C connector leaves
    /// it: the TLS handshake and the block reads that follow expect a
    /// blocking socket.
    pub fn set_blocking(&self) -> io::Result<()> {
        let mut nonblocking: u32 = 0;
        // SAFETY: a live socket and a writable mode word.
        if unsafe { ioctlsocket(self.0, FIONBIO, &mut nonblocking) } != 0 {
            return Err(last_error());
        }
        Ok(())
    }

    /// Start a non-blocking connect. `Ok(true)` means connected already,
    /// `Ok(false)` means the connect is pending.
    pub fn connect(&self, address: &SocketAddr) -> io::Result<bool> {
        let (storage, length) = to_sockaddr(address);
        // SAFETY: `storage` describes `length` bytes for the whole call.
        let result = unsafe { connect(self.0, storage.data.as_ptr(), length) };
        if result == 0 {
            return Ok(true);
        }

        let error = last_error();
        match error.raw_os_error() {
            Some(code)
                if code == WSAEWOULDBLOCK || code == WSAEINPROGRESS || code == WSAEALREADY =>
            {
                Ok(false)
            }
            _ => Err(error),
        }
    }

    /// Read the result of a completed non-blocking connect.
    pub fn finish_connect(&self) -> io::Result<()> {
        let mut error: c_int = 0;
        let mut length = mem::size_of::<c_int>() as c_int;
        // SAFETY: a live socket and a writable SO_ERROR integer.
        let result = unsafe {
            getsockopt(
                self.0,
                SOL_SOCKET,
                SO_ERROR,
                ptr::from_mut(&mut error).cast(),
                &mut length,
            )
        };
        if result != 0 {
            return Err(last_error());
        }
        if error != 0 {
            return Err(io::Error::from_raw_os_error(error));
        }
        Ok(())
    }

    pub fn bind(&self, address: &SocketAddr) -> io::Result<()> {
        let (storage, length) = to_sockaddr(address);
        // SAFETY: `storage` describes `length` bytes for the whole call.
        let result = unsafe { bind(self.0, storage.data.as_ptr(), length) };
        if result != 0 {
            return Err(last_error());
        }
        Ok(())
    }

    pub fn set_nosigpipe(&self) {
        // Winsock has no SIGPIPE.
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
        // SAFETY: the socket is owned by this value and closed once.
        unsafe {
            closesocket(self.0);
        }
    }
}

/// Close a socket the C API handed to its caller.
pub fn close_raw(socket: RawSocket) {
    // SAFETY: the caller passes the winner socket exactly once.
    unsafe {
        closesocket(socket);
    }
}

fn last_error() -> io::Error {
    // SAFETY: WSAGetLastError reads the calling thread's Winsock error.
    io::Error::from_raw_os_error(unsafe { WSAGetLastError() })
}

fn to_sockaddr(address: &SocketAddr) -> (SockAddrStorage, c_int) {
    let mut storage = SockAddrStorage { data: [0; 128] };
    match address {
        SocketAddr::V4(address) => {
            let sin = SockAddrIn {
                family: AF_INET as u16,
                port: address.port().to_be(),
                address: address.ip().octets(),
                zero: [0; 8],
            };
            // SAFETY: the storage is aligned and large enough for sockaddr_in.
            unsafe {
                ptr::write(storage.data.as_mut_ptr().cast(), sin);
            }
            (storage, mem::size_of::<SockAddrIn>() as c_int)
        }
        SocketAddr::V6(address) => {
            let sin6 = SockAddrIn6 {
                family: AF_INET6 as u16,
                port: address.port().to_be(),
                flowinfo: address.flowinfo(),
                address: address.ip().octets(),
                scope_id: address.scope_id(),
            };
            // SAFETY: the storage is aligned and large enough for sockaddr_in6.
            unsafe {
                ptr::write(storage.data.as_mut_ptr().cast(), sin6);
            }
            (storage, mem::size_of::<SockAddrIn6>() as c_int)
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
    ensure_winsock();
    let hostname = CString::new(hostname).map_err(|_| ResolveError {
        code: WSAHOST_NOT_FOUND,
        message: "No such host is known.".to_owned(),
    })?;
    let service = CString::new(port.to_string()).expect("a port has no NUL");

    // SAFETY: `AddrInfo` is plain data and zero is the documented reset.
    let mut hints: AddrInfo = unsafe { mem::zeroed() };
    hints.family = match family {
        Some(Family::V4) => AF_INET,
        Some(Family::V6) => AF_INET6,
        None => 0, // AF_UNSPEC
    };
    hints.socktype = SOCK_STREAM;
    hints.protocol = IPPROTO_TCP;
    hints.flags = AI_ADDRCONFIG;

    let mut result: *mut AddrInfo = ptr::null_mut();
    // SAFETY: the C strings and hints are valid for the call; the result is
    // freed by `Addrinfo` below.
    let code = unsafe {
        getaddrinfo(
            hostname.as_ptr(),
            service.as_ptr(),
            ptr::from_ref(&hints),
            &mut result,
        )
    };
    if code != 0 {
        let message = gai_strerror(code);
        return Err(ResolveError { code, message });
    }

    let guard = Addrinfo(result);
    let mut addresses = Vec::new();
    let mut cursor = guard.0;
    while !cursor.is_null() {
        // SAFETY: getaddrinfo returned a linked list of valid AddrInfo nodes.
        let node = unsafe { &*cursor };
        if !node.address.is_null() {
            let address = match node.family {
                AF_INET if node.addrlen >= mem::size_of::<SockAddrIn>() => {
                    // SAFETY: the node says it holds an IPv4 sockaddr.
                    let sin = unsafe { node.address.cast::<SockAddrIn>().read_unaligned() };
                    Some(SocketAddr::V4(SocketAddrV4::new(
                        Ipv4Addr::from(sin.address),
                        u16::from_be(sin.port),
                    )))
                }
                AF_INET6 if node.addrlen >= mem::size_of::<SockAddrIn6>() => {
                    // SAFETY: the node says it holds an IPv6 sockaddr.
                    let sin6 = unsafe { node.address.cast::<SockAddrIn6>().read_unaligned() };
                    Some(SocketAddr::V6(SocketAddrV6::new(
                        Ipv6Addr::from(sin6.address),
                        u16::from_be(sin6.port),
                        sin6.flowinfo,
                        sin6.scope_id,
                    )))
                }
                _ => None,
            };
            if let Some(address) = address {
                addresses.push(address);
            }
        }
        cursor = node.next;
    }

    Ok(addresses)
}

struct Addrinfo(*mut AddrInfo);

impl Drop for Addrinfo {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the pointer came from getaddrinfo and is freed once.
            unsafe {
                freeaddrinfo(self.0);
            }
        }
    }
}

/// `WSAPoll` over the pending candidates, in the C's worker order.
pub fn wait_connect(sockets: &[&Socket], timeout: Duration) -> io::Result<Vec<usize>> {
    let mut descriptors: Vec<WsaPollFd> = sockets
        .iter()
        .map(|socket| WsaPollFd {
            fd: socket.0,
            events: POLLWRNORM,
            revents: 0,
        })
        .collect();
    if descriptors.is_empty() {
        return Ok(Vec::new());
    }

    let milliseconds = i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX);
    loop {
        // SAFETY: the descriptor slice is valid for the call.
        let result = unsafe {
            WSAPoll(
                descriptors.as_mut_ptr(),
                descriptors.len() as u32,
                milliseconds,
            )
        };
        if result >= 0 {
            break;
        }
        let error = last_error();
        if error.raw_os_error() != Some(10004) {
            return Err(error);
        }
    }

    Ok(descriptors
        .iter()
        .enumerate()
        .filter_map(|(index, descriptor)| (descriptor.revents != 0).then_some(index))
        .collect())
}

/// The C `he_platform_dns_blocked`: COMODO's sandbox reports localhost as
/// "host not found" and blocks every lookup.
pub fn dns_blocked() -> Option<(i32, String)> {
    ensure_winsock();
    const LOCALHOST: &[u8] = b"localhost\0";
    // SAFETY: a static NUL-terminated host name.
    let host = unsafe { gethostbyname(LOCALHOST.as_ptr().cast()) };
    if host.is_null() {
        // SAFETY: WSAGetLastError reads the calling thread's Winsock error.
        if unsafe { WSAGetLastError() } == WSAHOST_NOT_FOUND {
            return Some((
                WSAHOST_NOT_FOUND,
                "happy-eyeballs: Connection test failed. This error is likely caused by Comodo Internet Security running OBS in sandbox mode. Please add OBS to the Comodo automatic sandbox exclusion list, restart OBS and try again (11001).".to_owned(),
            ));
        }
    }
    None
}

/// Parse a C `struct sockaddr_storage` supplied by the public API.
///
/// # Safety
/// `storage` must point to at least `length` readable bytes containing a
/// `struct sockaddr` with a supported family.
pub unsafe fn addr_from_storage(storage: *const u8, length: u32) -> Option<SocketAddr> {
    if storage.is_null() || (length as usize) < mem::size_of::<u16>() {
        return None;
    }
    // SAFETY: the caller promises the buffer is readable.
    let family = unsafe { storage.cast::<u16>().read_unaligned() } as c_int;
    match family {
        AF_INET if length as usize >= mem::size_of::<SockAddrIn>() => {
            // SAFETY: family and length describe a sockaddr_in.
            let sin = unsafe { storage.cast::<SockAddrIn>().read_unaligned() };
            Some(SocketAddr::V4(SocketAddrV4::new(
                Ipv4Addr::from(sin.address),
                u16::from_be(sin.port),
            )))
        }
        AF_INET6 if length as usize >= mem::size_of::<SockAddrIn6>() => {
            // SAFETY: family and length describe a sockaddr_in6.
            let sin6 = unsafe { storage.cast::<SockAddrIn6>().read_unaligned() };
            Some(SocketAddr::V6(SocketAddrV6::new(
                Ipv6Addr::from(sin6.address),
                u16::from_be(sin6.port),
                sin6.flowinfo,
                sin6.scope_id,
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
        ptr::copy_nonoverlapping(storage.data.as_ptr(), out, length);
    }
    length as u32
}
