//! The Windows named-pipe server: one message-mode pipe instance, an
//! overlapped connect, and a reader thread that hands each message to the
//! callback. It works on the caller's `struct ipc_pipe_server`
//! (`shared/ipc-util/ipc-util/pipe-windows.h`), which game capture embeds in
//! its own state, so the field layout is the C one.

use crate::message::{MessageAssembler, READ_SIZE, Step};
use std::ffi::{CStr, c_void};
use std::os::windows::io::IntoRawHandle;
use std::ptr::{self, addr_of_mut};

type Handle = *mut c_void;
type Bool = i32;

const INVALID_HANDLE_VALUE: Handle = usize::MAX as Handle;
const INFINITE: u32 = u32::MAX;
const WAIT_OBJECT_0: u32 = 0;
const ERROR_MORE_DATA: u32 = 234;
const ERROR_IO_PENDING: u32 = 997;
const PIPE_ACCESS_DUPLEX: u32 = 0x0000_0003;
const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;
const PIPE_TYPE_MESSAGE: u32 = 0x0000_0004;
const PIPE_READMODE_MESSAGE: u32 = 0x0000_0002;
const PIPE_WAIT: u32 = 0x0000_0000;
const SECURITY_DESCRIPTOR_REVISION: u32 = 1;
/// `IPC_PIPE_BUF_SIZE`, the pipe's in and out buffer sizes.
const PIPE_BUFFER_SIZE: u32 = READ_SIZE as u32;
/// The C builds the pipe path in a `char[512]`.
const PIPE_PATH_CAPACITY: usize = 512;
const PIPE_PREFIX: &[u8] = br"\\.\pipe\";

/// `OVERLAPPED`.
#[repr(C)]
pub struct Overlapped {
    internal: usize,
    internal_high: usize,
    offset: u32,
    offset_high: u32,
    event: Handle,
}

/// `ipc_pipe_read_t`: `(param, data, size)`; `(param, NULL, 0)` once the
/// connection ends.
pub type ReadCallback = unsafe extern "C" fn(param: *mut c_void, data: *mut u8, size: usize);

/// `struct ipc_pipe_server` from `pipe-windows.h`, field for field. The Rust
/// server leaves `read_data`, `size` and `capacity` zero: its reader thread
/// keeps the message it assembles.
#[repr(C)]
pub struct IpcPipeServer {
    pub overlap: Overlapped,
    pub handle: Handle,
    pub ready_event: Handle,
    pub stop_event: Handle,
    pub thread: Handle,
    pub read_data: *mut u8,
    pub size: usize,
    pub capacity: usize,
    pub read_callback: Option<ReadCallback>,
    pub param: *mut c_void,
}

/// `SECURITY_ATTRIBUTES`.
#[repr(C)]
struct SecurityAttributes {
    length: u32,
    security_descriptor: *mut c_void,
    inherit_handle: Bool,
}

/// Storage for a `SECURITY_DESCRIPTOR` (`SECURITY_DESCRIPTOR_MIN_LENGTH`
/// is 40 bytes on 64-bit Windows, 20 on 32-bit).
#[repr(C, align(8))]
struct SecurityDescriptor([u8; 40]);

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateEventA(
        attributes: *mut c_void,
        manual_reset: Bool,
        initial: Bool,
        name: *const u8,
    ) -> Handle;
    fn CreateNamedPipeA(
        name: *const u8,
        open_mode: u32,
        pipe_mode: u32,
        max_instances: u32,
        out_buffer_size: u32,
        in_buffer_size: u32,
        default_timeout: u32,
        attributes: *mut SecurityAttributes,
    ) -> Handle;
    fn ConnectNamedPipe(pipe: Handle, overlapped: *mut Overlapped) -> Bool;
    fn ReadFile(
        file: Handle,
        buffer: *mut u8,
        to_read: u32,
        read: *mut u32,
        overlapped: *mut Overlapped,
    ) -> Bool;
    fn GetOverlappedResult(
        file: Handle,
        overlapped: *mut Overlapped,
        transferred: *mut u32,
        wait: Bool,
    ) -> Bool;
    fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
    fn WaitForMultipleObjects(
        count: u32,
        handles: *const Handle,
        wait_all: Bool,
        milliseconds: u32,
    ) -> u32;
    fn CancelIoEx(file: Handle, overlapped: *mut Overlapped) -> Bool;
    fn SetEvent(event: Handle) -> Bool;
    fn CloseHandle(handle: Handle) -> Bool;
    fn GetLastError() -> u32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn InitializeSecurityDescriptor(descriptor: *mut c_void, revision: u32) -> Bool;
    fn SetSecurityDescriptorDacl(
        descriptor: *mut c_void,
        dacl_present: Bool,
        dacl: *mut c_void,
        dacl_defaulted: Bool,
    ) -> Bool;
}

fn is_valid(handle: Handle) -> bool {
    !handle.is_null() && handle != INVALID_HANDLE_VALUE
}

/// The reader thread's view of the server: the caller's struct, which stays
/// in place until [`server_free`] has joined the thread.
struct ServerPtr(*mut IpcPipeServer);

// SAFETY: the struct outlives the thread (server_free joins it before it
// clears the struct), and the thread only reads the fields start set before
// it was spawned, plus the OVERLAPPED it shares with the kernel.
unsafe impl Send for ServerPtr {}

impl ServerPtr {
    fn get(&self) -> *mut IpcPipeServer {
        self.0
    }
}

/// `ipc_pipe_internal_create_events()`: the auto-reset connect/read event
/// and the stop event, both or neither.
///
/// # Safety
/// `pipe` points to a writable `struct ipc_pipe_server`.
unsafe fn create_events(pipe: *mut IpcPipeServer) -> bool {
    // SAFETY: unnamed, unsecured auto-reset events.
    let ready = unsafe { CreateEventA(ptr::null_mut(), 0, 0, ptr::null()) };
    // SAFETY: as above.
    let stop = unsafe { CreateEventA(ptr::null_mut(), 0, 0, ptr::null()) };
    let success = !ready.is_null() && !stop.is_null();
    let (ready, stop) = if success {
        (ready, stop)
    } else {
        for event in [ready, stop] {
            if !event.is_null() {
                // SAFETY: an event this function created.
                unsafe { CloseHandle(event) };
            }
        }
        (ptr::null_mut(), ptr::null_mut())
    };
    // SAFETY: the caller's writable struct.
    unsafe {
        (*pipe).ready_event = ready;
        (*pipe).stop_event = stop;
    }
    success
}

/// `\\.\pipe\<name>` with its NUL, or `None` when it does not fit the C's
/// 512-byte buffer.
fn pipe_path(name: &CStr) -> Option<Vec<u8>> {
    let name = name.to_bytes();
    if PIPE_PREFIX.len() + name.len() >= PIPE_PATH_CAPACITY {
        return None;
    }
    let mut path = Vec::with_capacity(PIPE_PREFIX.len() + name.len() + 1);
    path.extend_from_slice(PIPE_PREFIX);
    path.extend_from_slice(name);
    path.push(0);
    Some(path)
}

/// `ipc_pipe_internal_create_pipe()`: one duplex, overlapped, message-mode
/// instance with a NULL DACL (any process may connect, as in the C: the hook
/// runs in the game's process and account).
///
/// # Safety
/// `pipe` points to a writable `struct ipc_pipe_server`.
unsafe fn create_pipe(pipe: *mut IpcPipeServer, name: &CStr) -> bool {
    let Some(path) = pipe_path(name) else {
        return false;
    };
    let mut descriptor = SecurityDescriptor([0; 40]);
    let descriptor_ptr: *mut c_void = (&raw mut descriptor).cast();
    // SAFETY: storage of at least SECURITY_DESCRIPTOR_MIN_LENGTH bytes.
    if unsafe { InitializeSecurityDescriptor(descriptor_ptr, SECURITY_DESCRIPTOR_REVISION) } == 0 {
        return false;
    }
    // SAFETY: the descriptor initialised above; a present NULL DACL.
    if unsafe { SetSecurityDescriptorDacl(descriptor_ptr, 1, ptr::null_mut(), 0) } == 0 {
        return false;
    }
    let mut attributes = SecurityAttributes {
        length: u32::try_from(size_of::<SecurityAttributes>()).unwrap_or(u32::MAX),
        security_descriptor: descriptor_ptr,
        inherit_handle: 0,
    };
    // SAFETY: a NUL-terminated path and attributes that outlive the call.
    let handle = unsafe {
        CreateNamedPipeA(
            path.as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED,
            PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT,
            1,
            PIPE_BUFFER_SIZE,
            PIPE_BUFFER_SIZE,
            0,
            &raw mut attributes,
        )
    };
    let created = is_valid(handle);
    // SAFETY: the caller's writable struct.
    unsafe { (*pipe).handle = if created { handle } else { ptr::null_mut() } };
    created
}

/// `ipc_pipe_internal_wait_for_connection()`: start the overlapped connect;
/// the reader thread waits for it on `ready_event`.
///
/// # Safety
/// `pipe` points to a `struct ipc_pipe_server` with its pipe and events.
unsafe fn wait_for_connection(pipe: *mut IpcPipeServer) -> bool {
    // SAFETY: the caller's struct; the OVERLAPPED stays in place while the
    // connect is pending (until server_free cancels it).
    unsafe {
        (*pipe).overlap.event = (*pipe).ready_event;
        ConnectNamedPipe((*pipe).handle, addr_of_mut!((*pipe).overlap)) != 0
            || GetLastError() == ERROR_IO_PENDING
    }
}

/// Hand one message, or the end of the connection (`data` NULL), to the
/// caller's callback.
fn notify(callback: Option<ReadCallback>, param: *mut c_void, data: *mut u8, size: usize) {
    if let Some(callback) = callback {
        // SAFETY: the callback and param the caller gave start; data is
        // NULL or `size` readable bytes followed by a NUL.
        unsafe { callback(param, data, size) };
    }
}

/// The result of one overlapped connect or read.
struct Io {
    finished: bool,
    /// A message-mode read filled the buffer before the message ended.
    more: bool,
    bytes: u32,
}

/// Cancel the pending connect or read on `overlap` and wait until it has
/// completed or been cancelled: until then the kernel may still write the
/// OVERLAPPED and the read buffer. `CancelIoEx()` alone does not wait, and
/// a read that completes at the same time wins the race (upstream
/// obsproject/obs-studio#14393).
///
/// # Safety
/// `handle` is the pipe and `overlap` its OVERLAPPED.
unsafe fn cancel_and_wait(handle: Handle, overlap: *mut Overlapped) {
    let mut bytes = 0_u32;
    // SAFETY: the caller's pipe and OVERLAPPED. A failed cancel only means
    // nothing is pending, and the wait then returns at once.
    unsafe {
        CancelIoEx(handle, overlap);
        GetOverlappedResult(handle, overlap, &raw mut bytes, 1);
    }
}

/// Wait for the connect or read pending on `overlap`, or for `stop`, which
/// wins when both are set. On `stop` (or a failed wait) the I/O is cancelled
/// and waited for, and the result is `None`.
///
/// # Safety
/// `handle` is the pipe, `overlap` its OVERLAPPED with `ready` as its event,
/// and `stop` the server's stop event.
unsafe fn wait_for_io(
    handle: Handle,
    overlap: *mut Overlapped,
    ready: Handle,
    stop: Handle,
) -> Option<Io> {
    let handles = [stop, ready];
    // SAFETY: two live events.
    let woke = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) };
    if woke != WAIT_OBJECT_0 + 1 {
        // SAFETY: the caller's pipe and OVERLAPPED.
        unsafe { cancel_and_wait(handle, overlap) };
        return None;
    }
    let mut bytes = 0_u32;
    // SAFETY: the I/O on this OVERLAPPED, signalled complete.
    let finished = unsafe { GetOverlappedResult(handle, overlap, &raw mut bytes, 1) } != 0;
    // SAFETY: the error of the GetOverlappedResult above.
    let more = !finished && unsafe { GetLastError() } == ERROR_MORE_DATA;
    Some(Io {
        finished,
        more,
        bytes,
    })
}

/// `ipc_pipe_internal_server_thread()`.
fn server_thread(server: &ServerPtr) {
    let pipe = server.get();
    // SAFETY: start set these before spawning the thread, and nothing
    // changes them until server_free has joined it.
    let (handle, ready, stop, callback, param) = unsafe {
        (
            (*pipe).handle,
            (*pipe).ready_event,
            (*pipe).stop_event,
            (*pipe).read_callback,
            (*pipe).param,
        )
    };
    // SAFETY: the OVERLAPPED in the caller's struct, shared with the kernel;
    // only this thread starts or cancels I/O on it while it runs.
    let overlap = unsafe { addr_of_mut!((*pipe).overlap) };
    let mut buffer = [0_u8; READ_SIZE];
    let mut assembler = MessageAssembler::new();

    // Finish the connect before the OVERLAPPED is reused for reads.
    // SAFETY: the pipe, its OVERLAPPED and both live events.
    if unsafe { wait_for_io(handle, overlap, ready, stop) }.is_none() {
        notify(callback, param, ptr::null_mut(), 0);
        return;
    }

    // SAFETY: the stop event; a zero wait only polls it.
    while unsafe { WaitForSingleObject(stop, 0) } != WAIT_OBJECT_0 {
        // SAFETY: an overlapped read into a buffer that outlives it: every
        // way out of the loop below waits for the read to complete or to
        // be cancelled first (wait_for_io).
        let started = unsafe {
            ReadFile(
                handle,
                buffer.as_mut_ptr(),
                PIPE_BUFFER_SIZE,
                ptr::null_mut(),
                overlap,
            )
        };
        if started == 0 {
            // SAFETY: the error of the ReadFile above.
            let error = unsafe { GetLastError() };
            if error != ERROR_IO_PENDING && error != ERROR_MORE_DATA {
                break;
            }
        }

        // SAFETY: the read started above, on the same OVERLAPPED.
        let Some(Io {
            finished,
            more,
            bytes,
        }) = (unsafe { wait_for_io(handle, overlap, ready, stop) })
        else {
            break;
        };
        if (!finished && !more) || bytes == 0 {
            break;
        }

        let read = usize::try_from(bytes).map_or(READ_SIZE, |n| n.min(READ_SIZE));
        if let Step::Message(message) = assembler.push(&buffer[..read], !more) {
            notify(callback, param, message.as_mut_ptr(), message.len());
        }
    }

    notify(callback, param, ptr::null_mut(), 0);
}

/// `ipc_pipe_internal_start_server_thread()`.
///
/// # Safety
/// `pipe` points to a started `struct ipc_pipe_server` that stays in place
/// until [`server_free`].
unsafe fn start_thread(pipe: *mut IpcPipeServer) -> bool {
    let server = ServerPtr(pipe);
    let spawned = std::thread::Builder::new()
        .name("ipc-pipe-server".to_owned())
        .spawn(move || server_thread(&server));
    match spawned {
        Ok(thread) => {
            // SAFETY: the caller's struct; the thread never reads `thread`.
            unsafe { (*pipe).thread = thread.into_raw_handle() };
            true
        }
        Err(_) => false,
    }
}

/// `ipc_pipe_server_start()`.
///
/// # Safety
/// `pipe` points to a writable, zeroed (or freed) `struct ipc_pipe_server`
/// that stays in place until [`server_free`]; `read_callback` and `param`
/// stay valid until then.
pub unsafe fn server_start(
    pipe: *mut IpcPipeServer,
    name: &CStr,
    read_callback: Option<ReadCallback>,
    param: *mut c_void,
) -> bool {
    // SAFETY: the caller's writable struct.
    unsafe {
        (*pipe).read_callback = read_callback;
        (*pipe).param = param;
    }
    // SAFETY: each step gets the caller's struct, as the contract says.
    let started = unsafe {
        create_events(pipe)
            && create_pipe(pipe, name)
            && wait_for_connection(pipe)
            && start_thread(pipe)
    };
    if !started {
        // SAFETY: the same struct, partly set up.
        unsafe { server_free(pipe) };
    }
    started
}

/// `ipc_pipe_server_free()`: stop and join the reader thread, which cancels
/// and waits for its own read, close every handle and clear the struct.
///
/// # Safety
/// `pipe` is NULL or points to a `struct ipc_pipe_server` that is zeroed or
/// was set up by [`server_start`].
pub unsafe fn server_free(pipe: *mut IpcPipeServer) {
    if pipe.is_null() {
        return;
    }
    // SAFETY: the caller's struct. The reader thread only reads the fields
    // used here, and it is joined before anything is closed.
    unsafe {
        let stop = (*pipe).stop_event;
        if !stop.is_null() {
            let handle = (*pipe).handle;
            if is_valid(handle) {
                let thread = (*pipe).thread;
                if thread.is_null() {
                    // No reader thread drains the connect start left
                    // pending in this struct.
                    cancel_and_wait(handle, addr_of_mut!((*pipe).overlap));
                } else {
                    // Only the reader thread knows when its last read
                    // started: it cancels and waits for it itself.
                    SetEvent(stop);
                    WaitForSingleObject(thread, INFINITE);
                    CloseHandle(thread);
                }
                CloseHandle(handle);
            }
            CloseHandle(stop);
            let ready = (*pipe).ready_event;
            if !ready.is_null() {
                CloseHandle(ready);
            }
        }
        ptr::write_bytes(pipe, 0, 1);
    }
}
