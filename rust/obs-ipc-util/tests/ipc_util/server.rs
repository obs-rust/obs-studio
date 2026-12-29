//! Tier 1: the Rust named-pipe server over a real pipe (#7695): cut-off,
//! long, oversized and rapidly repeated messages, and the start/free
//! contract game capture relies on.

use super::pipe::{Client, Event, Recorder, Server, messages, record, run, unique_name};
use obs_ipc_util::ffi::{IpcPipeServer, ipc_pipe_server_free, ipc_pipe_server_start};
use obs_ipc_util::{MAX_MESSAGE_SIZE, READ_SIZE};
use std::ffi::CString;

/// The Rust server, on a zeroed struct as game capture's `bzalloc` gives it.
pub struct RustServer(Box<IpcPipeServer>);

impl RustServer {
    pub fn new() -> RustServer {
        // SAFETY: every field of the C struct is valid all-zero (NULL
        // handles and pointers, no callback).
        RustServer(Box::new(unsafe { std::mem::zeroed() }))
    }

    fn is_cleared(&self) -> bool {
        let bytes = std::ptr::from_ref(&*self.0).cast::<u8>();
        // SAFETY: the struct's own bytes.
        let bytes = unsafe { std::slice::from_raw_parts(bytes, size_of::<IpcPipeServer>()) };
        bytes.iter().all(|&b| b == 0)
    }
}

impl Server for RustServer {
    const TERMINATES: bool = true;

    fn start(&mut self, name: &str, recorder: &Recorder) -> bool {
        let name = CString::new(name).expect("pipe name has no NUL");
        // SAFETY: a zeroed struct that stays boxed until free, a live
        // recorder and the record callback.
        unsafe {
            ipc_pipe_server_start(
                &raw mut *self.0,
                name.as_ptr(),
                Some(record),
                recorder.param(),
            )
        }
    }

    fn free(&mut self) {
        // SAFETY: the struct start set up.
        unsafe { ipc_pipe_server_free(&raw mut *self.0) };
    }
}

fn text(message: &str) -> Vec<u8> {
    let mut bytes = message.as_bytes().to_vec();
    bytes.push(0);
    bytes
}

fn patterned(len: usize, seed: usize) -> Vec<u8> {
    (0..len)
        .map(|i| u8::try_from((i * 7 + seed) % 251).unwrap_or(0) + 1)
        .collect()
}

#[test]
fn messages_arrive_in_order_each_followed_by_a_nul() {
    let sent = vec![
        text("graphics-hook.dll loaded"),
        text("(half life scientist) everything..  seems to be in order"),
    ];
    let (events, after) = run(&mut RustServer::new(), &sent);
    assert_eq!(events.last(), Some(&Event::End));
    assert_eq!(messages(&events), sent);
    assert_eq!(after, vec![0, 0]);
}

#[test]
fn a_cut_off_message_still_ends_in_a_nul() {
    let sent = vec![b"no terminator".to_vec()];
    let (events, after) = run(&mut RustServer::new(), &sent);
    assert_eq!(messages(&events), sent);
    assert_eq!(after, vec![0]);
}

#[test]
fn a_message_longer_than_one_read_arrives_whole_and_reading_goes_on() {
    let sent = vec![patterned(3 * READ_SIZE + 5, 1), text("after the long one")];
    let (events, after) = run(&mut RustServer::new(), &sent);
    assert_eq!(messages(&events), sent);
    assert_eq!(after, vec![0, 0]);
}

#[test]
fn a_message_over_the_limit_is_dropped_and_reading_goes_on() {
    let sent = vec![
        patterned(MAX_MESSAGE_SIZE + 1, 2),
        text("after the dropped one"),
    ];
    let (events, _) = run(&mut RustServer::new(), &sent);
    assert_eq!(messages(&events), vec![text("after the dropped one")]);
}

#[test]
fn many_messages_in_a_row_all_arrive_in_order() {
    let sent: Vec<Vec<u8>> = (0..400)
        .map(|i| patterned(1 + (i * 37) % (2 * READ_SIZE), i))
        .collect();
    let (events, after) = run(&mut RustServer::new(), &sent);
    assert_eq!(messages(&events), sent);
    assert!(after.iter().all(|&b| b == 0));
}

#[test]
fn free_before_any_client_connects_ends_the_connection_once() {
    for _ in 0..20 {
        let recorder = Recorder::new(true);
        let mut server = RustServer::new();
        assert!(server.start(&unique_name("unconnected"), &recorder));
        server.free();
        assert_eq!(recorder.wait_for_end(), vec![Event::End]);
        assert!(server.is_cleared());
    }
}

#[test]
fn a_name_too_long_for_the_pipe_path_fails_and_clears_the_struct() {
    let recorder = Recorder::new(true);
    let mut server = RustServer::new();
    assert!(!server.start(&"n".repeat(503), &recorder));
    assert!(server.is_cleared());
    // Windows itself takes pipe names up to 256 characters.
    assert!(server.start(&unique_name(&"n".repeat(200)), &recorder));
    server.free();
    assert!(server.is_cleared());
}

#[test]
fn free_of_null_and_of_a_zeroed_struct_does_nothing() {
    // SAFETY: NULL is allowed.
    unsafe { ipc_pipe_server_free(std::ptr::null_mut()) };
    let mut server = RustServer::new();
    server.free();
    assert!(server.is_cleared());
}

#[test]
fn start_without_a_name_fails() {
    let recorder = Recorder::new(true);
    let mut server = RustServer::new();
    // SAFETY: a zeroed struct; NULL name.
    let started = unsafe {
        ipc_pipe_server_start(
            &raw mut *server.0,
            std::ptr::null(),
            Some(record),
            recorder.param(),
        )
    };
    assert!(!started);
    assert!(server.is_cleared());
}

/// `STATUS_PENDING`, what `OVERLAPPED::Internal` holds while a read is
/// still outstanding.
const STATUS_PENDING: usize = 0x103;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetEvent(event: *mut std::ffi::c_void) -> i32;
}

/// Upstream obsproject/obs-studio#14393: `ipc_pipe_server_free()` cancels
/// the read and then signals `stop`. A reader thread between two reads at
/// that moment starts a new one, sees `stop` and must not leave that read
/// pending: it would land in the thread's dead stack with the hook's next
/// message.
#[test]
fn the_reader_thread_leaves_no_read_pending_when_it_stops() {
    let name = unique_name("stop-pending");
    let recorder = Recorder::new(true);
    let mut server = RustServer::new();
    assert!(server.start(&name, &recorder));
    let client = Client::open(&name);
    assert!(client.write(&text("first")));
    recorder.wait_for_message();
    // What server_free does after a CancelIoEx that found no read.
    // SAFETY: the stop event start created; free has not closed it.
    unsafe { SetEvent(server.0.stop_event) };
    assert_eq!(recorder.wait_for_end().last(), Some(&Event::End));
    // SAFETY: `overlap` is the struct's first field and `Internal` the
    // OVERLAPPED's first, a ULONG_PTR.
    let internal = unsafe {
        std::ptr::from_ref(&*server.0)
            .cast::<usize>()
            .read_volatile()
    };
    let pending = internal == STATUS_PENDING;
    // The hook's next message, which a pending read would take.
    let _ = client.write(&text("second"));
    server.free();
    drop(client);
    assert!(
        !pending,
        "the reader thread ended with a read still pending"
    );
}
