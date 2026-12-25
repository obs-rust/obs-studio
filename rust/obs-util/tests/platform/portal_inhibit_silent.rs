//! Black box for #7791: `portal_inhibit_info_create()` through real GIO on a
//! private session bus, where `org.freedesktop.portal.Desktop` has an owner
//! that never answers (a portal starved on a busy host). The sleep inhibitor
//! is created on the UI thread before the main window exists, so this wait
//! is a window that does not appear.
//!
//! The parent starts `dbus-daemon` and the silent owner: a second
//! connection with a filter that drops every method call. The measurement
//! runs in an isolated child, so its GIO session-bus singleton reads the
//! private address from its environment.

use core::ffi::{c_char, c_int, c_void};
use core::ptr;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use obs_util::ffi::portal_inhibit::{portal_inhibit_info_create, portal_inhibit_info_destroy};

/// The child may take this long; GDBus's default timeout is 25 s.
const BOUND: Duration = Duration::from_secs(3);

/// `G_DBUS_CONNECTION_FLAGS_AUTHENTICATION_CLIENT | MESSAGE_BUS_CONNECTION`.
const CONNECTION_FLAGS: c_int = 1 | 8;
/// `G_DBUS_MESSAGE_TYPE_METHOD_CALL`.
const METHOD_CALL: c_int = 1;
/// `DBUS_NAME_FLAG_DO_NOT_QUEUE`.
const DO_NOT_QUEUE: u32 = 4;
/// `DBUS_REQUEST_NAME_REPLY_PRIMARY_OWNER`.
const PRIMARY_OWNER: u32 = 1;

type Filter = unsafe extern "C" fn(*mut c_void, *mut c_void, c_int, *mut c_void) -> *mut c_void;

// The crate declares some of these with its own private `GError` type.
#[allow(clashing_extern_declarations)]
unsafe extern "C" {
    fn g_dbus_connection_new_for_address_sync(
        address: *const c_char,
        flags: c_int,
        observer: *mut c_void,
        cancellable: *mut c_void,
        error: *mut *mut c_void,
    ) -> *mut c_void;
    fn g_dbus_connection_add_filter(
        connection: *mut c_void,
        filter: Filter,
        user_data: *mut c_void,
        free: *mut c_void,
    ) -> u32;
    fn g_dbus_connection_call_sync(
        connection: *mut c_void,
        bus_name: *const c_char,
        object_path: *const c_char,
        interface_name: *const c_char,
        method_name: *const c_char,
        parameters: *mut c_void,
        reply_type: *const c_void,
        flags: c_int,
        timeout_msec: c_int,
        cancellable: *mut c_void,
        error: *mut *mut c_void,
    ) -> *mut c_void;
    fn g_dbus_message_get_message_type(message: *mut c_void) -> c_int;
    fn g_variant_new(format: *const c_char, ...) -> *mut c_void;
    fn g_variant_get(value: *mut c_void, format: *const c_char, ...);
    fn g_variant_unref(value: *mut c_void);
    fn g_object_unref(object: *mut c_void);
}

/// Drops every incoming method call unanswered; lets the rest through.
unsafe extern "C" fn drop_calls(
    _connection: *mut c_void,
    message: *mut c_void,
    incoming: c_int,
    _user_data: *mut c_void,
) -> *mut c_void {
    // SAFETY: GDBus passes a live message and its ownership to the filter.
    if incoming != 0 && unsafe { g_dbus_message_get_message_type(message) } == METHOD_CALL {
        // SAFETY: a filter that drops a message unrefs it.
        unsafe { g_object_unref(message) };
        return ptr::null_mut();
    }
    message
}

struct Daemon(Child);

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Starts a private bus; `None` (with a note) where `dbus-daemon` is missing.
fn private_bus() -> Option<(Daemon, String)> {
    let child = Command::new("dbus-daemon")
        .args(["--session", "--nofork", "--nopidfile", "--print-address=1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(error) => {
            eprintln!("skipped: no dbus-daemon ({error})");
            return None;
        }
    };
    let mut line = String::new();
    BufReader::new(child.stdout.take().expect("daemon stdout"))
        .read_line(&mut line)
        .expect("bus address");
    let address = line.trim().to_owned();
    assert!(!address.is_empty(), "dbus-daemon printed no address");
    Some((Daemon(child), address))
}

/// Owns `org.freedesktop.portal.Desktop` on `address` and never answers.
fn silent_portal(address: &str) -> *mut c_void {
    let address = std::ffi::CString::new(address).expect("address");
    // SAFETY: a NUL-terminated address and NULL observer/cancellable/error.
    let connection = unsafe {
        g_dbus_connection_new_for_address_sync(
            address.as_ptr(),
            CONNECTION_FLAGS,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
        )
    };
    assert!(!connection.is_null(), "connect the silent portal");
    // SAFETY: a live connection and a filter with no user data to free.
    unsafe {
        g_dbus_connection_add_filter(connection, drop_calls, ptr::null_mut(), ptr::null_mut())
    };
    // SAFETY: `(su)` takes one C string and one u32; GIO consumes the floating variant.
    let params = unsafe {
        g_variant_new(
            c"(su)".as_ptr(),
            c"org.freedesktop.portal.Desktop".as_ptr(),
            DO_NOT_QUEUE,
        )
    };
    // SAFETY: the bus's own names; the reply is checked below.
    let reply = unsafe {
        g_dbus_connection_call_sync(
            connection,
            c"org.freedesktop.DBus".as_ptr(),
            c"/org/freedesktop/DBus".as_ptr(),
            c"org.freedesktop.DBus".as_ptr(),
            c"RequestName".as_ptr(),
            params,
            ptr::null(),
            0,
            5000,
            ptr::null_mut(),
            ptr::null_mut(),
        )
    };
    assert!(!reply.is_null(), "RequestName got no reply");
    let mut owner = 0u32;
    // SAFETY: the RequestName reply is `(u)`.
    unsafe {
        g_variant_get(reply, c"(u)".as_ptr(), &raw mut owner);
        g_variant_unref(reply);
    }
    assert_eq!(owner, PRIMARY_OWNER, "own the portal name");
    connection
}

#[test]
fn a_silent_portal_does_not_hold_the_sleep_inhibitor_for_the_dbus_timeout() {
    const TEST: &str = concat!(
        module_path!(),
        "::a_silent_portal_does_not_hold_the_sleep_inhibitor_for_the_dbus_timeout"
    );
    if std::env::var("OBS_UTIL_ISOLATED_TEST").as_deref() == Ok(crate::common::test_name(TEST)) {
        let start = Instant::now();
        let info = portal_inhibit_info_create();
        let elapsed = start.elapsed();
        // SAFETY: null or the handle just created, destroyed once.
        unsafe { portal_inhibit_info_destroy(info) };
        assert!(
            info.is_null(),
            "a portal that never answers is no portal: the session inhibitors take over"
        );
        assert!(
            elapsed < BOUND,
            "portal_inhibit_info_create() waited {elapsed:?} for a silent portal (bound {BOUND:?})"
        );
        return;
    }
    let Some((_daemon, address)) = private_bus() else {
        return;
    };
    let portal = silent_portal(&address);
    let isolated = crate::common::isolated_env(TEST, &[("DBUS_SESSION_BUS_ADDRESS", &address)]);
    assert!(!isolated);
    // SAFETY: the connection made above, released once.
    unsafe { g_object_unref(portal) };
}
