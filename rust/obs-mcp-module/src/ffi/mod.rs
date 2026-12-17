use std::ffi::{CStr, CString, c_char, c_void};

fn into_c_string(text: String) -> *mut c_char {
    CString::new(text).unwrap_or_default().into_raw()
}

#[cfg(not(feature = "embedded-host"))]
#[unsafe(no_mangle)]
pub extern "C" fn obs_module_ver() -> u32 {
    crate::host::version()
}

#[cfg(not(feature = "embedded-host"))]
#[unsafe(no_mangle)]
pub extern "C" fn obs_module_set_pointer(module: *mut c_void) {
    crate::host::set_module_pointer(module);
}

#[cfg(not(feature = "embedded-host"))]
#[unsafe(no_mangle)]
pub extern "C" fn obs_module_load() -> bool {
    crate::host::load()
}

#[cfg(not(feature = "embedded-host"))]
#[unsafe(no_mangle)]
pub extern "C" fn obs_module_unload() {
    crate::host::unload();
}

#[cfg(not(feature = "embedded-host"))]
#[unsafe(no_mangle)]
pub extern "C" fn obs_module_name() -> *const c_char {
    c"OBS Control API".as_ptr()
}

#[cfg(not(feature = "embedded-host"))]
#[unsafe(no_mangle)]
pub extern "C" fn obs_module_description() -> *const c_char {
    c"Owner-only MCP socket and opt-in loopback HTTP server for the running OBS instance".as_ptr()
}

#[cfg(not(feature = "embedded-host"))]
#[unsafe(no_mangle)]
pub extern "C" fn obs_module_author() -> *const c_char {
    c"obs-rust".as_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn obs_mcp_module_version() -> u32 {
    crate::host::version()
}

#[unsafe(no_mangle)]
pub extern "C" fn obs_mcp_module_set_pointer(module: *mut c_void) {
    crate::host::set_module_pointer(module);
}

#[unsafe(no_mangle)]
pub extern "C" fn obs_mcp_module_load() -> bool {
    crate::host::load()
}

#[unsafe(no_mangle)]
pub extern "C" fn obs_mcp_module_unload() {
    crate::host::unload();
}

#[unsafe(no_mangle)]
pub extern "C" fn obs_mcp_module_status_json() -> *mut c_char {
    into_c_string(crate::host::status_json())
}

#[unsafe(no_mangle)]
pub extern "C" fn obs_mcp_module_apply_settings(
    ipc_enabled: bool,
    http_enabled: bool,
    http_port: u16,
) -> *mut c_char {
    match crate::host::apply_settings(ipc_enabled, http_enabled, http_port) {
        Ok(()) => std::ptr::null_mut(),
        Err(e) => into_c_string(e),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn obs_mcp_module_regenerate_token() -> *mut c_char {
    match crate::host::regenerate_token() {
        Ok(token) => into_c_string(token),
        Err(_) => std::ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_mcp_module_client_config_json(
    client: *const c_char,
    bridge_command: *const c_char,
) -> *mut c_char {
    // SAFETY: callers pass NUL-terminated UTF-8 C strings or null.
    let client_str = if client.is_null() {
        "opencode-local"
    } else {
        unsafe { CStr::from_ptr(client) }
            .to_str()
            .unwrap_or("opencode-local")
    };
    let bridge_str = if bridge_command.is_null() {
        "obs-studio-rust"
    } else {
        unsafe { CStr::from_ptr(bridge_command) }
            .to_str()
            .unwrap_or("obs-studio-rust")
    };
    into_c_string(crate::host::client_config_json(client_str, bridge_str))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_mcp_module_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        // SAFETY: `ptr` was allocated by `CString::into_raw` in this module.
        drop(unsafe { CString::from_raw(ptr) });
    }
}
