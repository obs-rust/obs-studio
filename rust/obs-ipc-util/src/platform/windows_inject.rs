//! `CreateProcessW` for game capture's inject helper: no window, no
//! inherited handles, the parent's environment and directory. The thread
//! handle is closed at once; the caller owns the process handle.

use std::ffi::c_void;
use std::ptr;

type Handle = *mut c_void;
type Bool = i32;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// `STARTUPINFOW`.
#[repr(C)]
struct StartupInfoW {
    cb: u32,
    reserved: *mut u16,
    desktop: *mut u16,
    title: *mut u16,
    x: u32,
    y: u32,
    x_size: u32,
    y_size: u32,
    x_count_chars: u32,
    y_count_chars: u32,
    fill_attribute: u32,
    flags: u32,
    show_window: u16,
    reserved2_size: u16,
    reserved2: *mut u8,
    std_input: Handle,
    std_output: Handle,
    std_error: Handle,
}

/// `PROCESS_INFORMATION`.
#[repr(C)]
struct ProcessInformation {
    process: Handle,
    thread: Handle,
    process_id: u32,
    thread_id: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateProcessW(
        application_name: *const u16,
        command_line: *mut u16,
        process_attributes: *mut c_void,
        thread_attributes: *mut c_void,
        inherit_handles: Bool,
        creation_flags: u32,
        environment: *mut c_void,
        current_directory: *const u16,
        startup_info: *mut StartupInfoW,
        process_information: *mut ProcessInformation,
    ) -> Bool;
    fn CloseHandle(handle: Handle) -> Bool;
    fn GetLastError() -> u32;
}

/// Starts `application` (NUL-terminated) with `command_line`
/// (NUL-terminated; `CreateProcessW` may write to it). The process handle,
/// or `GetLastError()`.
pub fn start_process(application: &[u16], command_line: &mut [u16]) -> Result<Handle, u32> {
    assert_eq!(application.last(), Some(&0), "application path ends in NUL");
    assert_eq!(command_line.last(), Some(&0), "command line ends in NUL");
    let mut startup = StartupInfoW {
        cb: size_of::<StartupInfoW>() as u32,
        reserved: ptr::null_mut(),
        desktop: ptr::null_mut(),
        title: ptr::null_mut(),
        x: 0,
        y: 0,
        x_size: 0,
        y_size: 0,
        x_count_chars: 0,
        y_count_chars: 0,
        fill_attribute: 0,
        flags: 0,
        show_window: 0,
        reserved2_size: 0,
        reserved2: ptr::null_mut(),
        std_input: ptr::null_mut(),
        std_output: ptr::null_mut(),
        std_error: ptr::null_mut(),
    };
    let mut info = ProcessInformation {
        process: ptr::null_mut(),
        thread: ptr::null_mut(),
        process_id: 0,
        thread_id: 0,
    };
    // SAFETY: both strings are NUL-terminated and the command line is
    // writable; the structs are initialized and outlive the call.
    let started = unsafe {
        CreateProcessW(
            application.as_ptr(),
            command_line.as_mut_ptr(),
            ptr::null_mut(),
            ptr::null_mut(),
            0,
            CREATE_NO_WINDOW,
            ptr::null_mut(),
            ptr::null(),
            &mut startup,
            &mut info,
        )
    };
    if started == 0 {
        // SAFETY: no call in between.
        return Err(unsafe { GetLastError() });
    }
    // SAFETY: the thread handle CreateProcessW returned, closed once.
    unsafe { CloseHandle(info.thread) };
    Ok(info.process)
}
