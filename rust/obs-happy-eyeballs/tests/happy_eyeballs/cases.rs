//! Tier 1 for the happy-eyeballs port: the pure policy plus the unchanged C
//! tests' loopback cases (`test_happy_eyeballs.c`, `_cloexec.c`,
//! `_gai_error.c`) and the two ordering cases the C tests only imply.

use obs_happy_eyeballs::ffi::close_socket;
use obs_happy_eyeballs::{DELAY, EINVAL, ETIMEDOUT, Family, HappyEyeballs, INVALID_SOCKET};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener};
use std::time::{Duration, Instant};

/// A connection from the connector to a loopback listener.
struct Connection {
    connector: HappyEyeballs,
    listener: TcpListener,
}

impl Connection {
    fn connect(host: &str, listener: TcpListener) -> Self {
        let port = listener.local_addr().expect("listener address").port();
        let mut connector = HappyEyeballs::new();
        assert_eq!(connector.connect(host, port), 0);
        assert_eq!(connector.timedwait_default(), 0);
        assert_eq!(connector.error_code(), 0);
        let fd = connector.socket_fd();
        assert_ne!(fd, INVALID_SOCKET);
        Self {
            connector,
            listener,
        }
    }

    fn accept(&self) {
        self.listener
            .accept()
            .expect("server accepts the connection");
    }

    fn close(self) {
        let fd = self.connector.socket_fd();
        close_socket(fd);
    }
}

fn v4_listener() -> TcpListener {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("IPv4 loopback listener")
}

fn v6_listener() -> Option<TcpListener> {
    TcpListener::bind((Ipv6Addr::LOCALHOST, 0)).ok()
}

#[test]
fn connect_ipv4() {
    let connection = Connection::connect("127.0.0.1", v4_listener());
    assert_eq!(
        connection
            .connector
            .remote_addr()
            .map(|address| Family::of(&address)),
        Some(Family::V4)
    );
    connection.accept();
    connection.close();
}

#[test]
fn connect_ipv6() {
    // IPv6 loopback is missing on some CI hosts, and AI_ADDRCONFIG can hide
    // ::1 where the host only has loopback IPv6.
    let Some(listener) = v6_listener() else {
        return;
    };
    let port = listener.local_addr().expect("listener address").port();
    let mut connector = HappyEyeballs::new();
    if connector.connect("::1", port) != 0 {
        close_socket(connector.socket_fd());
        return;
    }
    assert_eq!(connector.timedwait_default(), 0);
    assert_eq!(
        connector.remote_addr().map(|address| Family::of(&address)),
        Some(Family::V6)
    );
    assert_ne!(connector.socket_fd(), INVALID_SOCKET);
    listener.accept().expect("server accepts the connection");
    close_socket(connector.socket_fd());
}

#[test]
fn connect_refused_reports_an_error() {
    let listener = v4_listener();
    let port = listener.local_addr().expect("listener address").port();
    drop(listener);

    let mut connector = HappyEyeballs::new();
    connector.connect("127.0.0.1", port);
    assert_ne!(connector.timedwait_default(), 0);
    assert_ne!(connector.error_code(), 0);
    assert!(
        !connector
            .error_message()
            .expect("error message")
            .to_bytes()
            .is_empty()
    );
}

#[test]
fn unresolvable_host_reports_the_lookup_error() {
    let mut connector = HappyEyeballs::new();
    assert_ne!(connector.connect("obs-rust-test.invalid", 80), 0);
    assert_ne!(connector.error_code(), 0);
    let message = connector.error_message().expect("lookup error message");
    assert!(!message.to_bytes().is_empty());
    assert_ne!(message.to_string_lossy(), "Success");
}

#[test]
fn invalid_arguments() {
    let mut connector = HappyEyeballs::new();
    assert_eq!(connector.connect("127.0.0.1", 0), EINVAL);

    // A zero timeout on an untouched session times out, not crashes.
    assert_eq!(connector.timedwait(Duration::ZERO), ETIMEDOUT);
}

#[cfg(unix)]
#[test]
fn connected_socket_is_close_on_exec() {
    let connection = Connection::connect("127.0.0.1", v4_listener());
    let fd = connection.connector.socket_fd();
    // SAFETY: fcntl reads flags from the live winner descriptor.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
    assert!(flags >= 0);
    connection.accept();
    connection.close();
    assert_ne!(flags & libc::FD_CLOEXEC, 0);
}

#[test]
fn ipv6_first_wins_when_both_families_are_up() {
    let Some(listener6) = v6_listener() else {
        return;
    };
    let port = listener6.local_addr().expect("listener address").port();
    let mut connector = HappyEyeballs::new();
    let addresses = vec![
        SocketAddr::from((Ipv6Addr::LOCALHOST, port)),
        SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
    ];
    assert_eq!(connector.connect_addresses(addresses), 0);
    assert_eq!(connector.timedwait_default(), 0);
    assert_eq!(
        connector.remote_addr().map(|address| Family::of(&address)),
        Some(Family::V6)
    );
    listener6.accept().expect("IPv6 listener accepts");
    close_socket(connector.socket_fd());
}

#[test]
fn ipv6_falls_back_to_ipv4_after_the_delay() {
    let Some(listener6) = v6_listener() else {
        return;
    };
    let listener4 = v4_listener();
    let port4 = listener4.local_addr().expect("listener address").port();
    drop(listener6);
    // Nothing listens on ::1:port4; IPv4 does.
    let addresses = vec![
        SocketAddr::from((Ipv6Addr::LOCALHOST, port4)),
        SocketAddr::from((Ipv4Addr::LOCALHOST, port4)),
    ];
    let started = Instant::now();
    let mut connector = HappyEyeballs::new();
    assert_eq!(connector.connect_addresses(addresses), 0);
    assert_eq!(connector.timedwait_default(), 0);
    let elapsed = started.elapsed();
    assert!(elapsed >= DELAY - Duration::from_millis(20), "{elapsed:?}");
    assert_eq!(
        connector.remote_addr().map(|address| Family::of(&address)),
        Some(Family::V4)
    );
    listener4.accept().expect("IPv4 listener accepts");
    close_socket(connector.socket_fd());
}

#[test]
fn cancel_before_completion_closes_without_waiting() {
    // TEST-NET-1 is never routable; the pending connect must be discarded
    // and its descriptor closed by dropping the context.
    let started = Instant::now();
    let mut connector = HappyEyeballs::new();
    let _ = connector.connect_addresses(vec![SocketAddr::from(([192, 0, 2, 1], 9))]);
    drop(connector);
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn policy_interleaves_and_caps_the_ladder() {
    let v6a = SocketAddr::from((Ipv6Addr::LOCALHOST, 1));
    let v6b = SocketAddr::from((Ipv6Addr::LOCALHOST, 2));
    let v4a = SocketAddr::from((Ipv4Addr::LOCALHOST, 1));
    let v4b = SocketAddr::from((Ipv4Addr::LOCALHOST, 2));
    let ordered = obs_happy_eyeballs::interleave_addresses(vec![v6a, v6b, v4a, v4b]);
    assert_eq!(ordered, vec![v6a, v4a, v6b, v4b]);
    assert_eq!(obs_happy_eyeballs::dispatch_plan(&ordered), ordered);
    assert_eq!(obs_happy_eyeballs::coalesce_errors(&[1, 1, 2, 0]), 1);
    assert_eq!(obs_happy_eyeballs::coalesce_errors(&[0, 0]), 0);
}
