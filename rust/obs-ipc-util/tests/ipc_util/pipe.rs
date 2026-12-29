//! What the server tests share: a pipe client that opens and writes the pipe
//! the way the graphics hook's C client does (`ipc-util/pipe-windows.c.h`),
//! a read callback that records what a server hands out, and one run of a
//! server (Rust or the original C) against a list of messages.

use std::ffi::{CString, c_void};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

type Handle = *mut c_void;

const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const OPEN_EXISTING: u32 = 3;
const PIPE_READMODE_MESSAGE: u32 = 0x0000_0002;
const INVALID_HANDLE_VALUE: Handle = usize::MAX as Handle;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateFileA(
        name: *const u8,
        access: u32,
        share: u32,
        attributes: *mut c_void,
        disposition: u32,
        flags: u32,
        template: Handle,
    ) -> Handle;
    fn SetNamedPipeHandleState(
        pipe: Handle,
        mode: *mut u32,
        max_collection: *mut u32,
        timeout: *mut u32,
    ) -> i32;
    fn WriteFile(
        file: Handle,
        buffer: *const u8,
        to_write: u32,
        written: *mut u32,
        overlapped: *mut c_void,
    ) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
}

/// How long a test waits for a server to end its connection.
pub const END_TIMEOUT: Duration = Duration::from_secs(20);

/// A pipe name no other test (or test process) uses.
pub fn unique_name(tag: &str) -> String {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("obs-ipc-util-test-{}-{tag}-{n}", std::process::id())
}

/// `ipc_pipe_client_t`: the graphics hook's end of the pipe.
pub struct Client(Handle);

// SAFETY: a pipe handle may be used from any thread.
unsafe impl Send for Client {}

impl Client {
    /// `ipc_pipe_client_open()`: `\\.\pipe\<name>`, message read mode.
    pub fn open(name: &str) -> Client {
        let path = CString::new(format!(r"\\.\pipe\{name}")).expect("pipe name has no NUL");
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            // SAFETY: a NUL-terminated path; no security attributes or template.
            let handle = unsafe {
                CreateFileA(
                    path.as_ptr().cast(),
                    GENERIC_READ | GENERIC_WRITE,
                    0,
                    std::ptr::null_mut(),
                    OPEN_EXISTING,
                    0,
                    std::ptr::null_mut(),
                )
            };
            if !handle.is_null() && handle != INVALID_HANDLE_VALUE {
                let mut mode = PIPE_READMODE_MESSAGE;
                // SAFETY: the handle just opened; NULL leaves the other settings.
                let set = unsafe {
                    SetNamedPipeHandleState(
                        handle,
                        &raw mut mode,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                    )
                };
                assert_ne!(set, 0, "set message read mode on {name}");
                return Client(handle);
            }
            assert!(Instant::now() < deadline, "could not open pipe {name}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// `ipc_pipe_client_write()`: one message.
    pub fn write(&self, data: &[u8]) -> bool {
        let mut written = 0_u32;
        let size = u32::try_from(data.len()).expect("test message fits a DWORD");
        // SAFETY: `size` readable bytes; a blocking (not overlapped) handle.
        unsafe {
            WriteFile(
                self.0,
                data.as_ptr(),
                size,
                &raw mut written,
                std::ptr::null_mut(),
            ) != 0
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // SAFETY: the handle open owned.
        unsafe { CloseHandle(self.0) };
    }
}

/// One call of the read callback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// `(param, data, size)`: the message bytes.
    Message(Vec<u8>),
    /// `(param, NULL, 0)`: the connection ended.
    End,
}

/// What a read callback saw. Boxed, so its address is a stable `param`.
pub struct Recorder {
    events: Mutex<Vec<Event>>,
    /// The byte after each message, read only where the server promises one
    /// (the Rust server: always a NUL).
    after: Mutex<Vec<u8>>,
    read_after: bool,
    changed: Condvar,
}

impl Recorder {
    pub fn new(read_after: bool) -> Box<Recorder> {
        Box::new(Recorder {
            events: Mutex::new(Vec::new()),
            after: Mutex::new(Vec::new()),
            read_after,
            changed: Condvar::new(),
        })
    }

    pub fn param(&self) -> *mut c_void {
        std::ptr::from_ref(self).cast_mut().cast()
    }

    /// The events once the server has ended its connection.
    pub fn wait_for_end(&self) -> Vec<Event> {
        let events = self.events.lock().expect("recorder lock");
        let (events, timeout) = self
            .changed
            .wait_timeout_while(events, END_TIMEOUT, |events| !events.contains(&Event::End))
            .expect("recorder lock");
        assert!(
            !timeout.timed_out(),
            "the server never ended the connection: {events:?}"
        );
        events.clone()
    }

    /// Wait until the server has handed out a message.
    pub fn wait_for_message(&self) {
        let events = self.events.lock().expect("recorder lock");
        let (events, timeout) = self
            .changed
            .wait_timeout_while(events, END_TIMEOUT, |events| {
                !events
                    .iter()
                    .any(|event| matches!(event, Event::Message(_)))
            })
            .expect("recorder lock");
        assert!(!timeout.timed_out(), "no message arrived: {events:?}");
    }

    pub fn after(&self) -> Vec<u8> {
        self.after.lock().expect("recorder lock").clone()
    }
}

/// The `ipc_pipe_read_t` both servers get.
///
/// # Safety
/// `param` is a live [`Recorder`]; `data` is NULL or `size` readable bytes
/// (plus a NUL after them where the recorder reads it).
pub unsafe extern "C" fn record(param: *mut c_void, data: *mut u8, size: usize) {
    // SAFETY: the recorder the test passed as param.
    let recorder = unsafe { &*param.cast::<Recorder>() };
    let event = if data.is_null() {
        Event::End
    } else {
        // SAFETY: the server hands `size` readable bytes.
        let bytes = unsafe { std::slice::from_raw_parts(data, size) }.to_vec();
        if recorder.read_after {
            // SAFETY: the Rust server puts a NUL after the message.
            let after = unsafe { *data.add(size) };
            recorder.after.lock().expect("recorder lock").push(after);
        }
        Event::Message(bytes)
    };
    recorder.events.lock().expect("recorder lock").push(event);
    recorder.changed.notify_all();
}

/// A server under test: start and free over one struct.
pub trait Server {
    /// Whether the server puts a NUL after each message.
    const TERMINATES: bool;
    /// `ipc_pipe_server_start()` with [`record`].
    fn start(&mut self, name: &str, recorder: &Recorder) -> bool;
    /// `ipc_pipe_server_free()`.
    fn free(&mut self);
}

/// One connection: start the server, write `messages` from a client thread
/// and close the client, wait until the server ends the connection, free
/// it. Returns the callback events and the bytes after each message.
///
/// The client writes on its own thread: a server that stopped reading
/// leaves a write of a long message blocked until the free closes the pipe.
pub fn run<S: Server>(server: &mut S, messages: &[Vec<u8>]) -> (Vec<Event>, Vec<u8>) {
    let name = unique_name(if S::TERMINATES { "rust" } else { "c" });
    let recorder = Recorder::new(S::TERMINATES);
    assert!(server.start(&name, &recorder), "start the server on {name}");
    let messages = messages.to_vec();
    let client = thread::spawn(move || {
        let client = Client::open(&name);
        for message in &messages {
            if !client.write(message) {
                break;
            }
        }
    });
    let events = recorder.wait_for_end();
    server.free();
    client.join().expect("client thread");
    (events, recorder.after())
}

/// The messages of `events`, without the end.
pub fn messages(events: &[Event]) -> Vec<Vec<u8>> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Message(bytes) => Some(bytes.clone()),
            Event::End => None,
        })
        .collect()
}
