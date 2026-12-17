//! Windows host symbol resolution via `kernel32` (`GetModuleHandleW` + `GetProcAddress`) (#7036).
#![allow(
    unsafe_code,
    reason = "resolve already-loaded OBS DLL exports via Win32 FFI"
)]
use crate::host::HostSymbols;
use std::ffi::{c_char, c_void};

type HModule = *mut c_void;

#[link(name = "kernel32")]
#[allow(non_snake_case)]
unsafe extern "system" {
    fn GetModuleHandleW(module_name: *const u16) -> HModule;
    fn GetProcAddress(module: HModule, proc_name: *const c_char) -> *const c_void;
}

pub struct HostLibrary;

fn wide_nul(name: &str) -> Vec<u16> {
    name.encode_utf16().chain(std::iter::once(0)).collect()
}

fn find_proc(proc_name: &[u8]) -> Option<*const c_void> {
    let candidates = [
        Some(wide_nul("obs-frontend-api.dll")),
        Some(wide_nul("obs.dll")),
        None,
    ];
    for candidate in &candidates {
        let ptr = candidate.as_ref().map_or(std::ptr::null(), Vec::as_ptr);
        // SAFETY: `ptr` is either null (current process executable) or a NUL-terminated UTF-16 DLL name.
        let handle = unsafe { GetModuleHandleW(ptr) };
        if handle.is_null() {
            continue;
        }
        // SAFETY: `handle` is a loaded module in this process and `proc_name` is NUL-terminated ASCII.
        let addr = unsafe { GetProcAddress(handle, proc_name.as_ptr().cast()) };
        if !addr.is_null() {
            return Some(addr);
        }
    }
    None
}

unsafe fn lookup<T: Copy>(proc_name: &[u8]) -> Result<T, String> {
    let addr = find_proc(proc_name).ok_or_else(|| {
        let name = String::from_utf8_lossy(proc_name.trim_ascii_end());
        format!("missing OBS host symbol: {name}")
    })?;
    // SAFETY: caller supplies the exact C ABI function pointer type `T`, which has pointer size.
    Ok(unsafe { std::mem::transmute_copy::<*const c_void, T>(&addr) })
}

unsafe fn opt_lookup<T: Copy>(proc_name: &[u8]) -> Option<T> {
    // SAFETY: forwarded to `lookup`.
    unsafe { lookup(proc_name).ok() }
}

pub fn obs_version() -> u32 {
    // SAFETY: `obs_get_version` is the documented no-argument OBS version function.
    unsafe { opt_lookup::<unsafe extern "C" fn() -> u32>(b"obs_get_version\0").map_or(0, |f| f()) }
}

pub fn load_host_symbols() -> Result<(HostLibrary, HostSymbols), String> {
    // SAFETY: every symbol matches the documented obs.h / obs-frontend-api.h signature.
    let symbols = unsafe {
        HostSymbols {
            add_event: lookup(b"obs_frontend_add_event_callback\0")?,
            remove_event: lookup(b"obs_frontend_remove_event_callback\0")?,
            current: lookup(b"obs_frontend_get_current_scene\0")?,
            set: lookup(b"obs_frontend_set_current_scene\0")?,
            source: lookup(b"obs_get_source_by_name\0")?,
            name: lookup(b"obs_source_get_name\0")?,
            release: lookup(b"obs_source_release\0")?,
            record: lookup(b"obs_frontend_get_recording_output\0")?,
            stream: lookup(b"obs_frontend_get_streaming_output\0")?,
            output_name: lookup(b"obs_output_get_name\0")?,
            record_start: lookup(b"obs_frontend_recording_start\0")?,
            record_stop: lookup(b"obs_frontend_recording_stop\0")?,
            record_active: lookup(b"obs_frontend_recording_active\0")?,
            stream_start: lookup(b"obs_frontend_streaming_start\0")?,
            stream_stop: lookup(b"obs_frontend_streaming_stop\0")?,
            stream_active: lookup(b"obs_frontend_streaming_active\0")?,
            output_release: lookup(b"obs_output_release\0")?,
            queue: lookup(b"obs_queue_task\0")?,
            module_config_path: opt_lookup(b"obs_module_get_config_path\0"),
            bfree: opt_lookup(b"bfree\0"),
        }
    };
    Ok((HostLibrary, symbols))
}
