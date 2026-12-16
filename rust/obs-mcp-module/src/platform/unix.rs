//! Unix host symbol resolution against the already-loaded OBS process image.
#![allow(unsafe_code, reason = "resolve the already-loaded OBS frontend ABI")]
use crate::host::HostSymbols;
use std::ffi::c_void;

pub struct HostLibrary {
    _library: libloading::os::unix::Library,
}

pub fn obs_version() -> u32 {
    let lib = libloading::os::unix::Library::this();
    // SAFETY: the host defines the documented no-argument OBS version function.
    unsafe {
        lib.get::<unsafe extern "C" fn() -> u32>(b"obs_get_version\0")
            .map_or(0, |f| f())
    }
}

fn sym<T: Copy>(lib: &libloading::os::unix::Library, name: &[u8]) -> Result<T, String> {
    // SAFETY: caller specifies the exact OBS C ABI function pointer signature;
    // the returned symbol lives for the lifetime of the host process / HostLibrary.
    unsafe { lib.get::<T>(name).map(|s| *s).map_err(|e| e.to_string()) }
}

fn opt_sym<T: Copy>(lib: &libloading::os::unix::Library, name: &[u8]) -> Option<T> {
    sym(lib, name).ok()
}

pub fn load_host_symbols() -> Result<(HostLibrary, HostSymbols), String> {
    let lib = libloading::os::unix::Library::this();
    let symbols = HostSymbols {
        add_event: sym(&lib, b"obs_frontend_add_event_callback\0")?,
        remove_event: sym(&lib, b"obs_frontend_remove_event_callback\0")?,
        current: sym(&lib, b"obs_frontend_get_current_scene\0")?,
        set: sym(&lib, b"obs_frontend_set_current_scene\0")?,
        source: sym(&lib, b"obs_get_source_by_name\0")?,
        name: sym(&lib, b"obs_source_get_name\0")?,
        release: sym(&lib, b"obs_source_release\0")?,
        record: sym(&lib, b"obs_frontend_get_recording_output\0")?,
        stream: sym(&lib, b"obs_frontend_get_streaming_output\0")?,
        output_name: sym(&lib, b"obs_output_get_name\0")?,
        record_start: sym(&lib, b"obs_frontend_recording_start\0")?,
        record_stop: sym(&lib, b"obs_frontend_recording_stop\0")?,
        record_active: sym(&lib, b"obs_frontend_recording_active\0")?,
        stream_start: sym(&lib, b"obs_frontend_streaming_start\0")?,
        stream_stop: sym(&lib, b"obs_frontend_streaming_stop\0")?,
        stream_active: sym(&lib, b"obs_frontend_streaming_active\0")?,
        output_release: sym(&lib, b"obs_output_release\0")?,
        queue: sym(&lib, b"obs_queue_task\0")?,
        module_config_path: opt_sym::<
            unsafe extern "C" fn(*mut c_void, *const std::ffi::c_char) -> *mut std::ffi::c_char,
        >(&lib, b"obs_module_get_config_path\0"),
        bfree: opt_sym(&lib, b"bfree\0"),
    };
    Ok((HostLibrary { _library: lib }, symbols))
}
