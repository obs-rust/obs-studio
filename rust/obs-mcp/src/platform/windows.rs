//! Windows named-pipe transport for the local control endpoint (#4455).
//!
//! The pipe is a byte stream carrying the same newline-delimited JSON-RPC as
//! the Unix socket (see [`super::unix`]), so framing, the typed client and the
//! server do not differ by platform. Only the current user may attach:
//! `CreateNamedPipeW` is given an owner-only DACL (`D:P(A;;GA;;;OW)`), and
//! `PIPE_REJECT_REMOTE_CLIENTS` refuses connections from other machines.
//!
//! Win32 calls are declared against `kernel32` rather than going through
//! `windows-sys`, as `obs-util`'s pipe port does: windows-sys adds its own
//! import records for DLLs std already imports, which breaks the libobs link.
#![allow(
    unsafe_code,
    reason = "Win32 named-pipe, security and event calls are raw FFI"
)]

use super::EndpointOptions;
use crate::server::Server;
use core::{ffi::c_void, ptr};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::TcpListener,
    os::windows::io::AsRawSocket,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

const MAX_FRAME: usize = 16 * 1024 * 1024;
const IO_CHUNK: usize = 64 * 1024;
const POLL: Duration = Duration::from_millis(10);
const CONNECT_WAIT_MS: u32 = 5_000;
const IO_TIMEOUT_MS: u32 = 5_000;
const DEFAULT_PIPE: &str = r"\\.\pipe\obs-rust-control";
/// A protected DACL with one entry: generic-all to the object's owner, which
/// is the user that created the pipe. `OW` is the owner-rights SID, so the
/// entry follows the creator without reading the process token.
const OWNER_ONLY_SDDL: &str = "D:P(A;;GA;;;OW)";

const PIPE_ACCESS_DUPLEX: u32 = 0x0000_0003;
const FILE_FLAG_FIRST_PIPE_INSTANCE: u32 = 0x0008_0000;
const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;
const PIPE_TYPE_BYTE: u32 = 0x0000_0000;
const PIPE_READMODE_BYTE: u32 = 0x0000_0000;
const PIPE_WAIT: u32 = 0x0000_0000;
const PIPE_REJECT_REMOTE_CLIENTS: u32 = 0x0000_0008;
const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const OPEN_EXISTING: u32 = 3;
/// Let the server only identify this client, never impersonate it (#5982).
const SECURITY_SQOS_PRESENT: u32 = 0x0010_0000;
const SECURITY_IDENTIFICATION: u32 = 0x0001_0000;
const OWNER_SECURITY_INFORMATION: u32 = 0x0000_0001;
const SE_KERNEL_OBJECT: u32 = 6;
const TOKEN_QUERY: u32 = 0x0008;
const TOKEN_USER_CLASS: u32 = 1;
const TOKEN_OWNER_CLASS: u32 = 4;
const SDDL_REVISION_1: u32 = 1;
const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_BROKEN_PIPE: u32 = 109;
const ERROR_PIPE_NOT_CONNECTED: u32 = 233;
const ERROR_NO_DATA: u32 = 232;
const ERROR_PIPE_BUSY: u32 = 231;
const ERROR_PIPE_CONNECTED: u32 = 535;
const ERROR_IO_PENDING: u32 = 997;
const WAIT_OBJECT_0: u32 = 0;
const WAIT_TIMEOUT: u32 = 258;
const INFINITE: u32 = 0xFFFF_FFFF;
const FD_ACCEPT: i32 = 0x0008;
const INVALID_HANDLE_VALUE: isize = -1;

type Handle = *mut c_void;
type Bool = i32;

#[repr(C)]
struct SecurityAttributes {
    length: u32,
    descriptor: *mut c_void,
    inherit_handle: Bool,
}

#[repr(C)]
struct Overlapped {
    internal: usize,
    internal_high: usize,
    offset: u32,
    offset_high: u32,
    event: Handle,
}

// The sizes the Windows SDK gives these structs.
#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<SecurityAttributes>() == 24 && size_of::<Overlapped>() == 32);
#[cfg(target_pointer_width = "32")]
const _: () = assert!(size_of::<SecurityAttributes>() == 12 && size_of::<Overlapped>() == 20);

#[link(name = "kernel32")]
#[allow(non_snake_case)]
unsafe extern "system" {
    fn CreateNamedPipeW(
        name: *const u16,
        open_mode: u32,
        pipe_mode: u32,
        max_instances: u32,
        out_buffer_size: u32,
        in_buffer_size: u32,
        default_timeout: u32,
        attributes: *const SecurityAttributes,
    ) -> Handle;
    fn ConnectNamedPipe(pipe: Handle, overlapped: *const Overlapped) -> Bool;
    fn DisconnectNamedPipe(pipe: Handle) -> Bool;
    fn CreateFileW(
        name: *const u16,
        access: u32,
        share: u32,
        attributes: *const SecurityAttributes,
        disposition: u32,
        flags: u32,
        template: Handle,
    ) -> Handle;
    fn ReadFile(
        file: Handle,
        buffer: *mut u8,
        to_read: u32,
        read: *mut u32,
        overlapped: *const Overlapped,
    ) -> Bool;
    fn WriteFile(
        file: Handle,
        buffer: *const u8,
        to_write: u32,
        written: *mut u32,
        overlapped: *const Overlapped,
    ) -> Bool;
    fn PeekNamedPipe(
        pipe: Handle,
        buffer: *mut c_void,
        buffer_size: u32,
        read: *mut u32,
        available: *mut u32,
        left_this_message: *mut u32,
    ) -> Bool;
    fn GetOverlappedResult(
        file: Handle,
        overlapped: *const Overlapped,
        transferred: *mut u32,
        wait: Bool,
    ) -> Bool;
    fn CancelIoEx(file: Handle, overlapped: *const Overlapped) -> Bool;
    fn GetCurrentProcess() -> Handle;
    fn WaitNamedPipeW(name: *const u16, timeout_ms: u32) -> Bool;
    fn CreateEventW(
        attributes: *const c_void,
        manual_reset: Bool,
        initial_state: Bool,
        name: *const u16,
    ) -> Handle;
    fn SetEvent(event: Handle) -> Bool;
    fn ResetEvent(event: Handle) -> Bool;
    fn WaitForSingleObject(object: Handle, milliseconds: u32) -> u32;
    fn WaitForMultipleObjects(
        count: u32,
        handles: *const Handle,
        wait_all: Bool,
        milliseconds: u32,
    ) -> u32;
    fn CloseHandle(object: Handle) -> Bool;
    fn GetLastError() -> u32;
    fn LocalFree(memory: *mut c_void) -> *mut c_void;
}

#[link(name = "ws2_32")]
#[allow(non_snake_case)]
unsafe extern "system" {
    fn WSAEventSelect(socket: usize, event: Handle, network_events: i32) -> i32;
}

#[link(name = "advapi32")]
#[allow(non_snake_case)]
unsafe extern "system" {
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        sddl: *const u16,
        revision: u32,
        descriptor: *mut *mut c_void,
        descriptor_size: *mut u32,
    ) -> Bool;
    fn GetSecurityInfo(
        handle: Handle,
        object_type: u32,
        info: u32,
        owner: *mut *mut c_void,
        group: *mut *mut c_void,
        dacl: *mut *mut c_void,
        sacl: *mut *mut c_void,
        descriptor: *mut *mut c_void,
    ) -> u32;
    fn OpenProcessToken(process: Handle, access: u32, token: *mut Handle) -> Bool;
    fn GetTokenInformation(
        token: Handle,
        class: u32,
        info: *mut c_void,
        len: u32,
        returned: *mut u32,
    ) -> Bool;
    fn EqualSid(first: *mut c_void, second: *mut c_void) -> Bool;
}

fn last_error() -> io::Error {
    // SAFETY: reads the calling thread's last error.
    io::Error::from_raw_os_error(unsafe { GetLastError() } as i32)
}

fn error(code: u32) -> io::Error {
    io::Error::from_raw_os_error(code as i32)
}

fn disconnected(error: &io::Error) -> bool {
    matches!(
        error.raw_os_error().map(|code| code as u32),
        Some(ERROR_BROKEN_PIPE | ERROR_PIPE_NOT_CONNECTED | ERROR_NO_DATA)
    )
}

fn wide_str(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(core::iter::once(0)).collect()
}

fn wide_path(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str()
        .encode_wide()
        .chain(core::iter::once(0))
        .collect()
}

/// Resolve an explicit endpoint or the fixed Windows control pipe.
pub fn endpoint(options: &EndpointOptions) -> io::Result<PathBuf> {
    Ok(options
        .socket
        .clone()
        .unwrap_or_else(|| PathBuf::from(DEFAULT_PIPE)))
}

/// A Win32 handle closed exactly once, however many readers and writers share
/// it.
struct SharedHandle(Handle);

// SAFETY: a Win32 handle is process-wide; the kernel serializes the calls this
// type makes on it, and every user holds the `Arc` for the object's lifetime.
unsafe impl Send for SharedHandle {}
unsafe impl Sync for SharedHandle {}

impl Drop for SharedHandle {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateNamedPipeW or CreateFileW and is
        // closed here once, when the last Arc drops.
        unsafe {
            CloseHandle(self.0);
        }
    }
}

struct Event(Handle);

// SAFETY: Win32 event handles are thread-safe kernel objects.
unsafe impl Send for Event {}
// SAFETY: Win32 event handles are thread-safe kernel objects.
unsafe impl Sync for Event {}

impl Event {
    fn new() -> io::Result<Self> {
        // SAFETY: an anonymous, auto-reset, initially-unset event needs no
        // attributes or name; every argument may be null.
        let handle = unsafe { CreateEventW(ptr::null(), 0, 0, ptr::null()) };
        if handle.is_null() {
            Err(last_error())
        } else {
            Ok(Self(handle))
        }
    }

    fn new_manual() -> io::Result<Self> {
        // SAFETY: an anonymous, manual-reset, initially-unset event needs no
        // attributes or name; every argument may be null.
        let handle = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
        if handle.is_null() {
            Err(last_error())
        } else {
            Ok(Self(handle))
        }
    }

    fn set(&self) {
        // SAFETY: the event handle is open for this object's lifetime.
        unsafe {
            SetEvent(self.0);
        }
    }

    fn reset(&self) {
        // SAFETY: the event handle is open for this object's lifetime.
        unsafe {
            ResetEvent(self.0);
        }
    }

    /// Wait up to `milliseconds`; true if the event was signalled.
    fn wait(&self, milliseconds: u32) -> io::Result<bool> {
        // SAFETY: the event handle is open for this object's lifetime.
        match unsafe { WaitForSingleObject(self.0, milliseconds) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            _ => Err(last_error()),
        }
    }
}

struct StopInner {
    flag: Arc<AtomicBool>,
    event: Event,
}

/// Event-driven shutdown signal that wakes blocking Win32 waits immediately
/// with zero idle timer wakeups (#7444).
#[derive(Clone)]
pub struct StopSignal(Arc<StopInner>);

impl StopSignal {
    /// Creates an unsignaled stop handle backed by a manual-reset Win32 event.
    ///
    /// # Errors
    /// Returns `CreateEventW` failures.
    pub fn new() -> io::Result<Self> {
        Ok(Self(Arc::new(StopInner {
            flag: Arc::new(AtomicBool::new(false)),
            event: Event::new_manual()?,
        })))
    }

    /// Marks the signal stopped and signals the manual-reset event.
    pub fn stop(&self) {
        self.0.flag.store(true, Ordering::Release);
        self.0.event.set();
    }

    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.0.flag.load(Ordering::Acquire)
    }

    #[must_use]
    pub fn flag(&self) -> &Arc<AtomicBool> {
        &self.0.flag
    }

    fn handle(&self) -> Handle {
        self.0.event.0
    }
}

/// Waits indefinitely for either `io_event` or `stop`; returns `Ok(true)` if
/// `io_event` fired first, `Ok(false)` if `stop` fired.
fn wait_io_or_stop(io_event: &Event, stop: &StopSignal) -> io::Result<bool> {
    if stop.is_stopped() {
        return Ok(false);
    }
    let handles = [io_event.0, stop.handle()];
    // SAFETY: both event handles stay open across the wait.
    match unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) } {
        WAIT_OBJECT_0 => Ok(true),
        code if code == WAIT_OBJECT_0 + 1 => Ok(false),
        _ => Err(last_error()),
    }
}

/// Blocks until `listener` has a pending TCP connection or `stop` is signaled.
/// Returns `Ok(false)` when stopped.
///
/// # Errors
/// Returns Winsock or wait errors.
pub fn wait_tcp_accept(listener: &TcpListener, stop: &StopSignal) -> io::Result<bool> {
    if stop.is_stopped() {
        return Ok(false);
    }
    let net_event = Event::new_manual()?;
    let sock = listener.as_raw_socket() as usize;
    // SAFETY: `sock` is an open Winsock listener and `net_event` is valid.
    if unsafe { WSAEventSelect(sock, net_event.0, FD_ACCEPT) } != 0 {
        return Err(last_error());
    }
    let ready = wait_io_or_stop(&net_event, stop);
    // Disassociate before `net_event` drops.
    // SAFETY: clearing `WSAEventSelect` with `0` detaches the event object.
    unsafe {
        WSAEventSelect(sock, ptr::null_mut(), 0);
    }
    net_event.reset();
    ready
}

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: the event was created here and is closed once.
        unsafe {
            CloseHandle(self.0);
        }
    }
}

impl Overlapped {
    fn new(event: Handle) -> Self {
        Self {
            internal: 0,
            internal_high: 0,
            offset: 0,
            offset_high: 0,
            event,
        }
    }
}

/// Finish one overlapped call. `Ok(None)` is an end of stream.
fn complete(
    handle: Handle,
    event: &Event,
    result: Bool,
    overlapped: &Overlapped,
) -> io::Result<Option<usize>> {
    if result == 0 {
        // SAFETY: reads the calling thread's last error.
        let code = unsafe { GetLastError() };
        if code != ERROR_IO_PENDING {
            return Err(error(code));
        }
        if !event.wait(IO_TIMEOUT_MS)? {
            // SAFETY: `overlapped` is a live, pending operation on `handle`.
            // The wait below reaps it before the structure goes out of scope.
            unsafe {
                CancelIoEx(handle, overlapped);
            }
            let mut reaped = 0u32;
            // SAFETY: as above; waiting guarantees the kernel is done with it.
            unsafe {
                GetOverlappedResult(handle, overlapped, &mut reaped, 1);
            }
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "control pipe I/O timed out",
            ));
        }
    }
    let mut done = 0u32;
    // SAFETY: the operation completed or was reaped; `done` is a valid local.
    if unsafe { GetOverlappedResult(handle, overlapped, &mut done, 0) } == 0 {
        return Err(last_error());
    }
    Ok((done > 0).then_some(usize::try_from(done).unwrap_or(0)))
}

fn create_pipe(path: &Path) -> io::Result<Handle> {
    let name = wide_path(path);
    let sddl = wide_str(OWNER_ONLY_SDDL);
    let mut descriptor: *mut c_void = ptr::null_mut();
    // SAFETY: `sddl` is NUL-terminated; `descriptor` is a valid out-pointer
    // and is freed with LocalFree below, as the API documents.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            ptr::null_mut(),
        )
    } == 0
    {
        return Err(last_error());
    }
    let attributes = SecurityAttributes {
        length: size_of::<SecurityAttributes>() as u32,
        descriptor,
        inherit_handle: 0,
    };
    // SAFETY: `name` is NUL-terminated and `attributes` outlives the call.
    let handle = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            IO_CHUNK as u32,
            IO_CHUNK as u32,
            0,
            &attributes,
        )
    };
    // SAFETY: `descriptor` came from ConvertStringSecurityDescriptor... and is
    // owned here; CreateNamedPipeW has copied what it needs.
    unsafe {
        LocalFree(descriptor);
    }
    if handle as isize == INVALID_HANDLE_VALUE {
        // FILE_FLAG_FIRST_PIPE_INSTANCE reports an existing name this way.
        let code = unsafe { GetLastError() };
        if code == ERROR_ACCESS_DENIED {
            return Err(io::Error::new(
                io::ErrorKind::AddrInUse,
                "control pipe already active",
            ));
        }
        return Err(error(code));
    }
    Ok(handle)
}

/// Whether the pipe instance belongs to the current user. The name is fixed and
/// well known, so another local user can create it before OBS starts (#5982).
///
/// An object's owner is the creating token's default owner (`TokenOwner`), which
/// is the Administrators group for an elevated token, while `TokenUser` is the
/// interactive user; accept either, so a normal and an elevated run both pass.
fn server_owned_by_current_user(handle: Handle) -> io::Result<bool> {
    let mut owner: *mut c_void = ptr::null_mut();
    let mut descriptor: *mut c_void = ptr::null_mut();
    // SAFETY: `handle` is open and every out-pointer is a valid local.
    let result = unsafe {
        GetSecurityInfo(
            handle,
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            &mut descriptor,
        )
    };
    if result != 0 {
        return Err(error(result));
    }
    let outcome = (|| {
        if owner.is_null() {
            return Err(io::Error::other("control pipe owner is not readable"));
        }
        let mut token: Handle = ptr::null_mut();
        // SAFETY: the current process is a valid pseudo-handle.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
            return Err(last_error());
        }
        let mut buffer = vec![0u8; 256];
        let mut matches = false;
        for class in [TOKEN_USER_CLASS, TOKEN_OWNER_CLASS] {
            let mut returned = 0u32;
            // SAFETY: `buffer` is writable for the length passed.
            let ok = unsafe {
                GetTokenInformation(
                    token,
                    class,
                    buffer.as_mut_ptr().cast(),
                    u32::try_from(buffer.len()).unwrap_or(0),
                    &mut returned,
                )
            };
            if ok == 0 {
                continue;
            }
            // SAFETY: both TOKEN_USER and TOKEN_OWNER start with the SID pointer,
            // and the API filled the buffer.
            let sid = unsafe { *buffer.as_ptr().cast::<*mut c_void>() };
            // SAFETY: both pointers are valid SIDs.
            if !sid.is_null() && unsafe { EqualSid(owner, sid) } != 0 {
                matches = true;
                break;
            }
        }
        // SAFETY: `token` came from OpenProcessToken and is closed once here.
        unsafe {
            CloseHandle(token);
        }
        Ok(matches)
    })();
    // SAFETY: GetSecurityInfo allocated `descriptor` with LocalAlloc.
    unsafe {
        LocalFree(descriptor);
    }
    outcome
}

/// Attach to an existing pipe instance; absent names fail immediately.
fn open(path: &Path) -> io::Result<Handle> {
    let name = wide_path(path);
    let mut waited = 0u32;
    loop {
        // SAFETY: `name` is NUL-terminated and every optional pointer is null.
        let handle = unsafe {
            CreateFileW(
                name.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                ptr::null(),
                OPEN_EXISTING,
                SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                ptr::null_mut(),
            )
        };
        if handle as isize != INVALID_HANDLE_VALUE {
            if !server_owned_by_current_user(handle)? {
                // SAFETY: the handle has no other owner yet.
                unsafe {
                    CloseHandle(handle);
                }
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "control pipe is owned by another user",
                ));
            }
            return Ok(handle);
        }
        // SAFETY: reads the calling thread's last error.
        let code = unsafe { GetLastError() };
        if code != ERROR_PIPE_BUSY {
            return Err(error(code));
        }
        if waited >= CONNECT_WAIT_MS {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "control pipe is busy",
            ));
        }
        // A single instance is serving another client; wait for it.
        // SAFETY: `name` is NUL-terminated.
        unsafe {
            WaitNamedPipeW(name.as_ptr(), u32::try_from(POLL.as_millis()).unwrap_or(0));
        }
        waited = waited.saturating_add(u32::try_from(POLL.as_millis()).unwrap_or(0));
    }
}

pub struct Connection {
    pub reader: Box<dyn BufRead + Send>,
    pub writer: Box<dyn Write + Send>,
}

struct PipeRead {
    handle: Arc<SharedHandle>,
}

impl Read for PipeRead {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        let mut read = 0u32;
        let size = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
        // SAFETY: `buffer` covers `size` bytes and `read` is a valid local.
        if unsafe {
            ReadFile(
                self.handle.0,
                buffer.as_mut_ptr(),
                size,
                &mut read,
                ptr::null_mut(),
            )
        } == 0
        {
            return match last_error() {
                e if disconnected(&e) => Ok(0),
                e => Err(e),
            };
        }
        Ok(usize::try_from(read).unwrap_or(0))
    }
}

struct PipeWrite {
    handle: Arc<SharedHandle>,
}

impl Write for PipeWrite {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let mut written = 0u32;
        let size = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
        // SAFETY: `buffer` covers `size` bytes and `written` is a valid local.
        if unsafe {
            WriteFile(
                self.handle.0,
                buffer.as_ptr(),
                size,
                &mut written,
                ptr::null_mut(),
            )
        } == 0
        {
            return Err(last_error());
        }
        Ok(usize::try_from(written).unwrap_or(0))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Connect to the control pipe; a busy pipe is retried until `CONNECT_WAIT_MS`.
///
/// # Errors
/// Fails when the pipe is absent, busy past the budget, or open fails.
pub fn connect(options: &EndpointOptions) -> io::Result<Connection> {
    let path = endpoint(options)?;
    let handle = Arc::new(SharedHandle(open(&path)?));
    Ok(Connection {
        reader: Box::new(BufReader::new(PipeRead {
            handle: Arc::clone(&handle),
        })),
        writer: Box::new(PipeWrite { handle }),
    })
}

pub struct SocketServer {
    handle: Arc<SharedHandle>,
    path: PathBuf,
}

impl SocketServer {
    /// Create a private control pipe, refusing names already in use.
    ///
    /// # Errors
    /// Fails when the name exists or the pipe cannot be created.
    pub fn bind(options: &EndpointOptions) -> io::Result<Self> {
        let path = endpoint(options)?;
        Ok(Self {
            handle: Arc::new(SharedHandle(create_pipe(&path)?)),
            path,
        })
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Serve clients one at a time on the owning backend thread until `stop` is
    /// signaled, using event-driven overlapped waits with zero idle polling (#7444).
    ///
    /// # Errors
    /// Returns pipe failures; a dropped client is not an error.
    pub fn run_until(
        self,
        stop: &StopSignal,
        mut factory: impl FnMut() -> Server,
    ) -> io::Result<()> {
        let event = Event::new()?;
        loop {
            if stop.is_stopped() {
                return Ok(());
            }
            if !accept_until(self.handle.0, &event, stop)? {
                return Ok(());
            }
            serve_client_until(self.handle.0, &event, stop, &mut factory)?;
            // SAFETY: the instance is connected; disconnecting re-arms it for
            // the next client.
            unsafe {
                DisconnectNamedPipe(self.handle.0);
            }
        }
    }

    /// Serve clients one at a time on the owning backend thread, as the
    /// single-instance upstream pipe does. A second client waits for the
    /// first to disconnect.
    ///
    /// # Errors
    /// Returns pipe failures; a dropped client is not an error.
    pub fn run(
        self,
        stop: &Arc<AtomicBool>,
        mut factory: impl FnMut() -> Server,
    ) -> io::Result<()> {
        let event = Event::new()?;
        loop {
            if stop.load(Ordering::Acquire) {
                return Ok(());
            }
            if !accept(self.handle.0, &event, stop)? {
                return Ok(());
            }
            serve_client(self.handle.0, &event, stop, &mut factory)?;
            // SAFETY: the instance is connected; disconnecting re-arms it for
            // the next client. A client that already closed makes this fail
            // with ERROR_PIPE_NOT_CONNECTED, which is the state we want.
            unsafe {
                DisconnectNamedPipe(self.handle.0);
            }
        }
    }
}

/// Wait for a client with zero polling; false when `stop` was signaled instead.
fn accept_until(handle: Handle, event: &Event, stop: &StopSignal) -> io::Result<bool> {
    let overlapped = Overlapped::new(event.0);
    // SAFETY: `handle` is an open pipe instance and `overlapped` outlives the
    // pending operation, which is reaped before this function returns.
    let connected = unsafe { ConnectNamedPipe(handle, &overlapped) };
    if connected != 0 {
        return Ok(true);
    }
    // SAFETY: reads the calling thread's last error.
    let code = unsafe { GetLastError() };
    if code == ERROR_PIPE_CONNECTED {
        return Ok(true);
    }
    if code != ERROR_IO_PENDING {
        return Err(error(code));
    }
    if wait_io_or_stop(event, stop)? {
        let mut done = 0u32;
        // SAFETY: the operation completed; `done` is a valid local.
        if unsafe { GetOverlappedResult(handle, &overlapped, &mut done, 0) } == 0 {
            // SAFETY: reads the calling thread's last error.
            let code = unsafe { GetLastError() };
            if code == ERROR_PIPE_CONNECTED {
                return Ok(true);
            }
            return Err(error(code));
        }
        return Ok(true);
    }
    // SAFETY: cancel and reap the pending connect before `overlapped` drops.
    unsafe {
        CancelIoEx(handle, &overlapped);
    }
    let mut done = 0u32;
    // SAFETY: waiting guarantees the kernel is done with `overlapped`.
    unsafe {
        GetOverlappedResult(handle, &overlapped, &mut done, 1);
    }
    Ok(false)
}

/// Performs one overlapped `ReadFile` waiting indefinitely for data or `stop`.
/// Returns `Ok(None)` on disconnect or stop.
fn read_pipe_until(
    handle: Handle,
    event: &Event,
    stop: &StopSignal,
    buffer: &mut [u8],
) -> io::Result<Option<usize>> {
    let overlapped = Overlapped::new(event.0);
    // SAFETY: `buffer` stays alive until overlapped I/O completes or is reaped.
    let result = unsafe {
        ReadFile(
            handle,
            buffer.as_mut_ptr(),
            buffer.len() as u32,
            ptr::null_mut(),
            &overlapped,
        )
    };
    if result == 0 {
        // SAFETY: reads the calling thread's last error.
        let code = unsafe { GetLastError() };
        if code != ERROR_IO_PENDING {
            let err = error(code);
            return if disconnected(&err) {
                Ok(None)
            } else {
                Err(err)
            };
        }
        if !wait_io_or_stop(event, stop)? {
            // SAFETY: cancel and reap before `buffer`/`overlapped` drop.
            unsafe {
                CancelIoEx(handle, &overlapped);
            }
            let mut done = 0u32;
            // SAFETY: waiting guarantees the kernel is done with `overlapped`.
            unsafe {
                GetOverlappedResult(handle, &overlapped, &mut done, 1);
            }
            return Ok(None);
        }
    }
    let mut done = 0u32;
    // SAFETY: operation completed; `done` is valid.
    if unsafe { GetOverlappedResult(handle, &overlapped, &mut done, 0) } == 0 {
        let err = last_error();
        return if disconnected(&err) {
            Ok(None)
        } else {
            Err(err)
        };
    }
    Ok((done != 0).then_some(done as usize))
}

/// Serve lines from one client using event-driven overlapped reads (zero polling).
fn serve_client_until(
    handle: Handle,
    event: &Event,
    stop: &StopSignal,
    factory: &mut impl FnMut() -> Server,
) -> io::Result<()> {
    let mut server = factory();
    let mut pending: Vec<u8> = Vec::new();
    let mut buffer = vec![0u8; IO_CHUNK];
    while !stop.is_stopped() {
        let Some(n) = read_pipe_until(handle, event, stop, &mut buffer)? else {
            break;
        };
        pending.extend_from_slice(&buffer[..n]);
        if pending.len() > MAX_FRAME {
            return Ok(());
        }
        if !serve_lines(&mut server, handle, event, &mut pending, false)? {
            return Ok(());
        }
    }
    if !stop.is_stopped()
        && !pending.is_empty()
        && !serve_lines(&mut server, handle, event, &mut pending, true)?
    {
        return Ok(());
    }
    Ok(())
}

/// Wait for a client; false when `stop` was set instead.
fn accept(handle: Handle, event: &Event, stop: &AtomicBool) -> io::Result<bool> {
    let overlapped = Overlapped::new(event.0);
    // SAFETY: `handle` is an open pipe instance and `overlapped` outlives the
    // pending operation, which is reaped before this function returns.
    let connected = unsafe { ConnectNamedPipe(handle, &overlapped) };
    if connected != 0 {
        return Ok(true);
    }
    // SAFETY: reads the calling thread's last error.
    let code = unsafe { GetLastError() };
    if code == ERROR_PIPE_CONNECTED {
        return Ok(true);
    }
    if code != ERROR_IO_PENDING {
        return Err(error(code));
    }
    loop {
        if event.wait(u32::try_from(POLL.as_millis()).unwrap_or(0))? {
            let mut done = 0u32;
            // SAFETY: the operation completed; `done` is a valid local.
            if unsafe { GetOverlappedResult(handle, &overlapped, &mut done, 0) } == 0 {
                let code = unsafe { GetLastError() };
                if code == ERROR_PIPE_CONNECTED {
                    return Ok(true);
                }
                return Err(error(code));
            }
            return Ok(true);
        }
        if stop.load(Ordering::Acquire) {
            // SAFETY: cancel and reap the pending connect before `overlapped`
            // goes out of scope.
            unsafe {
                CancelIoEx(handle, &overlapped);
            }
            let mut done = 0u32;
            // SAFETY: as above; waiting guarantees the kernel is done.
            unsafe {
                GetOverlappedResult(handle, &overlapped, &mut done, 1);
            }
            return Ok(false);
        }
    }
}

/// Serve lines from one client until it disconnects or `stop` is set.
fn serve_client(
    handle: Handle,
    event: &Event,
    stop: &AtomicBool,
    factory: &mut impl FnMut() -> Server,
) -> io::Result<()> {
    let mut server = factory();
    let mut pending: Vec<u8> = Vec::new();
    let mut buffer = vec![0u8; IO_CHUNK];
    while !stop.load(Ordering::Acquire) {
        let mut available = 0u32;
        // Peek first so a read never blocks and `stop` is honoured every poll.
        // SAFETY: a null buffer with size 0 only asks for the byte count.
        if unsafe {
            PeekNamedPipe(
                handle,
                ptr::null_mut(),
                0,
                ptr::null_mut(),
                &mut available,
                ptr::null_mut(),
            )
        } == 0
        {
            let e = last_error();
            if disconnected(&e) {
                break;
            }
            return Err(e);
        }
        if available == 0 {
            std::thread::sleep(POLL);
            continue;
        }
        let want = usize::try_from(available).unwrap_or(0).min(buffer.len());
        let overlapped = Overlapped::new(event.0);
        // SAFETY: `buffer` covers `want` bytes; `overlapped` outlives the call.
        let result = unsafe {
            ReadFile(
                handle,
                buffer.as_mut_ptr(),
                want as u32,
                ptr::null_mut(),
                &overlapped,
            )
        };
        match complete(handle, event, result, &overlapped) {
            Ok(Some(n)) => pending.extend_from_slice(&buffer[..n]),
            Ok(None) => break,
            Err(e) if disconnected(&e) => break,
            Err(e) => return Err(e),
        }
        if pending.len() > MAX_FRAME {
            // The Unix transport drops a peer that overruns the frame limit.
            return Ok(());
        }
        if !serve_lines(&mut server, handle, event, &mut pending, false)? {
            return Ok(());
        }
    }
    // Like the Unix transport, a final line without its newline still runs.
    if !stop.load(Ordering::Acquire)
        && !pending.is_empty()
        && !serve_lines(&mut server, handle, event, &mut pending, true)?
    {
        return Ok(());
    }
    Ok(())
}

/// Serve every complete line in `pending`; false when the server rejects one.
fn serve_lines(
    server: &mut Server,
    handle: Handle,
    event: &Event,
    pending: &mut Vec<u8>,
    flush_tail: bool,
) -> io::Result<bool> {
    loop {
        let boundary = pending
            .iter()
            .position(|b| *b == b'\n')
            .map(|n| n + 1)
            .or_else(|| (flush_tail && !pending.is_empty()).then_some(pending.len()));
        let Some(n) = boundary else {
            return Ok(true);
        };
        let line: Vec<u8> = pending.drain(..n).collect();
        let mut response = Vec::new();
        if server.serve(line.as_slice(), &mut response).is_err() {
            return Ok(false);
        }
        write_all(handle, event, &response)?;
    }
}

fn write_all(handle: Handle, event: &Event, bytes: &[u8]) -> io::Result<()> {
    for chunk in bytes.chunks(IO_CHUNK) {
        let mut offset = 0usize;
        while offset < chunk.len() {
            let rest = &chunk[offset..];
            let overlapped = Overlapped::new(event.0);
            // SAFETY: `rest` covers its length; `overlapped` outlives the call.
            let result = unsafe {
                WriteFile(
                    handle,
                    rest.as_ptr(),
                    rest.len() as u32,
                    ptr::null_mut(),
                    &overlapped,
                )
            };
            match complete(handle, event, result, &overlapped)? {
                Some(0) | None => {
                    return Err(io::Error::new(
                        io::ErrorKind::WriteZero,
                        "control pipe closed",
                    ));
                }
                Some(n) => offset += n,
            }
        }
    }
    Ok(())
}

/// Relay stdio lines to an existing instance, preserving newline framing.
///
/// # Errors
/// Returns connect or relay failures.
pub fn proxy(options: &EndpointOptions) -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    proxy_with(options, &mut stdin.lock(), &mut stdout.lock())
}

/// [`proxy`] over any reader and writer, so the relay is testable.
///
/// # Errors
/// Returns connect or relay failures.
pub fn proxy_with(
    options: &EndpointOptions,
    reader: &mut dyn BufRead,
    writer: &mut dyn Write,
) -> io::Result<()> {
    let mut connection = connect(options)?;
    let mut request = Vec::new();
    loop {
        request.clear();
        if reader.read_until(b'\n', &mut request)? == 0 {
            return Ok(());
        }
        let is_notification = std::str::from_utf8(&request)
            .ok()
            .map(str::trim)
            .is_some_and(|line| {
                !line.is_empty()
                    && matches!(crate::protocol::parse_request(line), Ok(req) if req.id.is_none())
            });
        connection.writer.write_all(&request)?;
        connection.writer.flush()?;
        if is_notification {
            continue;
        }
        let mut response = Vec::new();
        if connection.reader.read_until(b'\n', &mut response)? == 0 {
            return Ok(());
        }
        writer.write_all(&response)?;
        writer.flush()?;
    }
}

#[link(name = "advapi32")]
#[allow(non_snake_case)]
unsafe extern "system" {
    fn SystemFunction036(buf: *mut c_void, len: u32) -> u8;
}

/// Fills `buf` with cryptographically secure random bytes via Win32 `RtlGenRandom`.
///
/// # Errors
/// Returns an I/O error if the OS RNG fails or `buf` exceeds `u32::MAX`.
pub fn fill_random(buf: &mut [u8]) -> io::Result<()> {
    let len = u32::try_from(buf.len()).map_err(|_| io::Error::other("buffer too large"))?;
    // SAFETY: `buf` is valid for `len` writable bytes.
    if unsafe { SystemFunction036(buf.as_mut_ptr().cast(), len) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Writes `bytes` to `path`, creating parent directories as needed.
///
/// # Errors
/// Returns filesystem errors.
pub fn write_private_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, bytes)
}

#[must_use]
pub fn default_graphics_module() -> String {
    "libobs-d3d11".to_owned()
}
