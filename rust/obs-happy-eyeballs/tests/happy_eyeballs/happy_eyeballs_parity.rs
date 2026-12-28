//! Tier 3: the original C connector and the Rust port against the same
//! loopback fixtures: connect result, remote family, error classification and
//! connection time. The C oracle is `oracle/happy_eyeballs.c`; its timers and
//! threads are the oracle's own private copies, sockets are the host's.

use obs_c_oracle::happy_eyeballs as c;
use obs_happy_eyeballs::{HappyEyeballs, INVALID_SOCKET};
use std::ffi::{CStr, CString};
use std::net::{Ipv4Addr, TcpListener};
use std::ptr;
use std::time::{Duration, Instant};

struct COutcome {
    connect: i32,
    timedwait: Option<i32>,
    error: i32,
    message: Option<String>,
    fd: c::CSocket,
    family: Option<u16>,
    connection_time_ns: u64,
}

struct RustOutcome {
    connect: i32,
    timedwait: Option<i32>,
    error: i32,
    message: Option<String>,
    fd: obs_happy_eyeballs::RawSocket,
    family: Option<u16>,
    connection_time_ns: u64,
}

fn run_c(host: &str, port: u16, wait: bool) -> COutcome {
    let host = CString::new(host).expect("host has no NUL");
    let mut context = ptr::null_mut();
    // SAFETY: the oracle has the original create contract.
    assert_eq!(unsafe { c::oracle_happy_eyeballs_create(&mut context) }, 0);
    assert!(!context.is_null());
    // SAFETY: a live oracle context and a NUL-terminated host.
    let connect =
        unsafe { c::oracle_happy_eyeballs_connect(context, host.as_ptr(), i32::from(port)) };
    // Only wait for the connection race when the caller expects one; after a
    // failed DNS lookup the C oracle never signals `race_completed_event`, so
    // `timedwait_default` would block for 25 s (#8228).
    let timedwait = wait.then(|| {
        // SAFETY: a live oracle context with an active connection race.
        unsafe { c::oracle_happy_eyeballs_timedwait_default(context) }
    });
    // SAFETY: read-only getters on a live oracle context.
    let error = unsafe { c::oracle_happy_eyeballs_get_error_code(context) };
    let message_ptr = unsafe { c::oracle_happy_eyeballs_get_error_message(context) };
    let message = (!message_ptr.is_null()).then(|| {
        // SAFETY: the getter returns a NUL-terminated string the context owns.
        unsafe { CStr::from_ptr(message_ptr) }
            .to_string_lossy()
            .into_owned()
    });
    let fd = unsafe { c::oracle_happy_eyeballs_get_socket_fd(context) };
    let mut storage = [0_u8; 128];
    // SAFETY: a writable sockaddr_storage-sized buffer.
    let length =
        unsafe { c::oracle_happy_eyeballs_get_remote_addr(context, storage.as_mut_ptr().cast()) };
    // The family comes from the address length, the same on every host:
    // BSD `sockaddr` starts with a one-byte `sa_len`, so reading the first
    // two bytes as the family gives 16 | 2 << 8 = 528 there (#6333).
    let family = match length {
        0 => None,
        16 => Some(4),
        28 => Some(6),
        other => Some(u16::try_from(other).unwrap_or(u16::MAX)),
    };
    let connection_time_ns = unsafe { c::oracle_happy_eyeballs_get_connection_time_ns(context) };
    // SAFETY: the oracle's destroy contract; the winner fd is closed below.
    assert_eq!(unsafe { c::oracle_happy_eyeballs_destroy(context) }, 0);
    COutcome {
        connect,
        timedwait,
        error,
        message,
        fd,
        family,
        connection_time_ns,
    }
}

fn run_rust(host: &str, port: u16, wait: bool) -> RustOutcome {
    let mut connector = HappyEyeballs::new();
    let connect = connector.connect(host, port);
    let timedwait = wait.then(|| connector.timedwait_default());
    let error = connector.error_code();
    let message = connector
        .error_message()
        .map(|message| message.to_string_lossy().into_owned());
    let fd = connector.socket_fd();
    let family = connector
        .remote_addr()
        .map(|address| if address.is_ipv4() { 4 } else { 6 });
    let connection_time_ns = connector.connection_time_ns();
    RustOutcome {
        connect,
        timedwait,
        error,
        message,
        fd,
        family,
        connection_time_ns,
    }
}

fn close(fd: c::CSocket) {
    if fd != (-1_isize as c::CSocket) {
        obs_happy_eyeballs::close_raw(fd);
    }
}

#[test]
fn loopback_ipv4_matches_the_c() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("IPv4 listener");
    let port = listener.local_addr().expect("listener address").port();

    let c = run_c("127.0.0.1", port, true);
    assert_eq!(c.connect, 0);
    assert_eq!(c.timedwait, Some(0));
    assert_eq!(c.error, 0);
    assert_eq!(c.family, Some(4));
    assert_ne!(c.fd, (-1_isize as c::CSocket));
    listener.accept().expect("C connection accepted");
    close(c.fd);

    let rust = run_rust("127.0.0.1", port, true);
    assert_eq!(rust.connect, 0);
    assert_eq!(rust.timedwait, Some(0));
    assert_eq!(rust.error, 0);
    assert_eq!(rust.family, Some(4));
    assert_ne!(rust.fd, INVALID_SOCKET);
    listener.accept().expect("Rust connection accepted");
    obs_happy_eyeballs::close_raw(rust.fd);

    assert!(c.connection_time_ns > 0);
    assert!(rust.connection_time_ns > 0);
}

#[test]
fn refused_matches_the_c_error_classification() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("IPv4 listener");
    let port = listener.local_addr().expect("listener address").port();
    drop(listener);

    let c = run_c("127.0.0.1", port, true);
    let rust = run_rust("127.0.0.1", port, true);
    assert!(c.timedwait.is_some_and(|rc| rc != 0));
    assert!(rust.timedwait.is_some_and(|rc| rc != 0));
    assert_ne!(c.error, 0);
    assert_ne!(rust.error, 0);
    assert!(c.message.is_some_and(|message| !message.is_empty()));
    assert!(rust.message.is_some_and(|message| !message.is_empty()));
}

#[test]
fn unresolved_matches_the_c_lookup_error() {
    // Initialize Winsock before the C oracle runs without a listener.
    let _winsock = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("Winsock fixture");
    let started = Instant::now();
    let c = run_c("obs-rust-test.invalid", 80, false);
    let rust = run_rust("obs-rust-test.invalid", 80, false);
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_secs(5),
        "failed-connect lookup waited {elapsed:?}; must not block for the 25s timedwait default"
    );
    assert_ne!(c.connect, 0);
    assert_ne!(rust.connect, 0);
    assert_eq!(c.timedwait, None);
    assert_eq!(rust.timedwait, None);
    assert_ne!(c.error, 0);
    assert_ne!(rust.error, 0);
    assert!(
        c.message
            .is_some_and(|message| !message.is_empty() && message != "Success")
    );
    assert!(
        rust.message
            .is_some_and(|message| !message.is_empty() && message != "Success")
    );
    assert_eq!(c.family, None);
    assert_eq!(rust.family, None);
}
