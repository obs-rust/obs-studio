//! Tier 3: the Rust server and the original C one (`obs_c_oracle::
//! ipc_pipe_server`) over the same pipe traffic (#7695). Messages that fit
//! one read reach both callbacks the same; a longer message is the
//! intentional difference: the C server ends the connection there.

use super::pipe::{Event, Recorder, Server, messages, record, run};
use super::server::RustServer;
use obs_c_oracle::ipc_pipe_server as c;
use obs_ipc_util::READ_SIZE;
use obs_ipc_util::ffi::IpcPipeServer;
use std::ffi::CString;
use std::mem::offset_of;

/// The original C server, on a zeroed struct of the C's own size.
struct CServer(Vec<u64>);

impl CServer {
    fn new() -> CServer {
        // SAFETY: the oracle reports the struct size; no offsets wanted.
        let size = unsafe { c::oracle_ipc_pipe_server_layout(std::ptr::null_mut(), 0) };
        CServer(vec![0; size.div_ceil(8)])
    }
}

impl Server for CServer {
    const TERMINATES: bool = false;

    fn start(&mut self, name: &str, recorder: &Recorder) -> bool {
        let name = CString::new(name).expect("pipe name has no NUL");
        // SAFETY: a zeroed, 8-aligned struct of the C size that stays in
        // place until free; a live recorder.
        unsafe {
            c::oracle_ipc_pipe_server_start(
                self.0.as_mut_ptr().cast(),
                name.as_ptr(),
                record,
                recorder.param(),
            )
        }
    }

    fn free(&mut self) {
        // SAFETY: the struct start set up.
        unsafe { c::oracle_ipc_pipe_server_free(self.0.as_mut_ptr().cast()) };
    }
}

fn text(message: &str) -> Vec<u8> {
    let mut bytes = message.as_bytes().to_vec();
    bytes.push(0);
    bytes
}

#[test]
fn the_rust_struct_has_the_c_layout() {
    let mut offsets = [usize::MAX; 10];
    // SAFETY: room for all ten offsets.
    let size = unsafe { c::oracle_ipc_pipe_server_layout(offsets.as_mut_ptr(), offsets.len()) };
    assert_eq!(size, size_of::<IpcPipeServer>());
    assert_eq!(
        offsets,
        [
            offset_of!(IpcPipeServer, overlap),
            offset_of!(IpcPipeServer, handle),
            offset_of!(IpcPipeServer, ready_event),
            offset_of!(IpcPipeServer, stop_event),
            offset_of!(IpcPipeServer, thread),
            offset_of!(IpcPipeServer, read_data),
            offset_of!(IpcPipeServer, size),
            offset_of!(IpcPipeServer, capacity),
            offset_of!(IpcPipeServer, read_callback),
            offset_of!(IpcPipeServer, param),
        ]
    );
}

#[test]
fn messages_that_fit_one_read_reach_both_callbacks_the_same() {
    let sent = vec![
        text("graphics-hook.dll loaded against process: game.exe"),
        b"x".to_vec(),
        b"cut off".to_vec(),
        vec![b'm'; READ_SIZE],
        text("D3D11 capture: shared texture"),
    ];
    let (c_events, _) = run(&mut CServer::new(), &sent);
    let (rust_events, _) = run(&mut RustServer::new(), &sent);
    assert_eq!(rust_events, c_events);
    assert_eq!(messages(&c_events), sent);
}

#[test]
fn an_empty_message_ends_both_connections() {
    let sent = vec![text("before"), Vec::new(), text("never read")];
    let (c_events, _) = run(&mut CServer::new(), &sent);
    let (rust_events, _) = run(&mut RustServer::new(), &sent);
    assert_eq!(c_events, vec![Event::Message(text("before")), Event::End]);
    assert_eq!(rust_events, c_events);
}

#[test]
fn a_freed_unconnected_server_ends_once_in_both() {
    let c_recorder = Recorder::new(false);
    let mut c_server = CServer::new();
    assert!(c_server.start(&super::pipe::unique_name("c-unconnected"), &c_recorder));
    c_server.free();
    let rust_recorder = Recorder::new(true);
    let mut rust_server = RustServer::new();
    assert!(rust_server.start(
        &super::pipe::unique_name("rust-unconnected"),
        &rust_recorder
    ));
    rust_server.free();
    assert_eq!(rust_recorder.wait_for_end(), c_recorder.wait_for_end());
}

/// The intentional difference: the C server's read of a message longer
/// than 1024 bytes fails with `ERROR_MORE_DATA`, which ends its loop, so the
/// long message and every later one are lost. The Rust server hands out the
/// whole message and keeps reading.
#[test]
fn a_long_message_ends_the_c_connection_but_not_the_rust_one() {
    let long: Vec<u8> = (0..3 * READ_SIZE)
        .map(|i| u8::try_from(i % 200).unwrap_or(0) + 1)
        .collect();
    let sent = vec![text("first"), long, text("after the long one")];
    let (c_events, _) = run(&mut CServer::new(), &sent);
    let (rust_events, _) = run(&mut RustServer::new(), &sent);
    assert_eq!(c_events, vec![Event::Message(text("first")), Event::End]);
    assert_eq!(messages(&rust_events), sent);
    assert_eq!(rust_events.last(), Some(&Event::End));
}
