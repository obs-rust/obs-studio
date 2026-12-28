//! The Windows D3D11 debug-marker exports: C's `device_debug_marker_begin` /
//! `device_debug_marker_end` (`libobs-d3d11/d3d11-subsystem.cpp.hpp:3290-3304`),
//! which forward to `D3DPERF_BeginEvent` / `D3DPERF_EndEvent` of `d3d9.dll`
//! with a `D3DCOLOR_ARGB` packed from the caller's four floats and a
//! 64-unit UTF-16 copy of the marker name.
//!
//! The packing and the UTF-8 to UTF-16 conversion live in `debug_pure.rs`;
//! this file holds the `d3d9.dll` lookup. The two entry points ignore the
//! device, exactly like the oracle: they emit on any handle.
#![allow(
    unsafe_code,
    reason = "the d3d9.dll exports are resolved and called through raw \
              pointers"
)]

use std::ffi::{CStr, c_char, c_void};
use std::sync::LazyLock;

use super::debug_pure::{WIDE_LEN, bgra_from_color, utf8_to_wide_64};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryW(module_name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, proc_name: *const u8) -> *const c_void;
}

/// `D3DPERF_BeginEvent` (`d3d9.h`): `int (WINAPI *)(D3DCOLOR, LPCWSTR)`.
type BeginEvent = unsafe extern "system" fn(u32, *const u16) -> i32;
/// `D3DPERF_EndEvent` (`d3d9.h`): `int (WINAPI *)(void)`.
type EndEvent = unsafe extern "system" fn() -> i32;

/// The two `d3d9.dll` exports, resolved once.
struct D3dPerf {
    begin: BeginEvent,
    end: EndEvent,
}

/// "d3d9.dll\0" in UTF-16.
const D3D9_DLL: [u16; 9] = [
    b'd' as u16,
    b'3' as u16,
    b'd' as u16,
    b'9' as u16,
    b'.' as u16,
    b'd' as u16,
    b'l' as u16,
    b'l' as u16,
    0,
];

/// Resolved lazily and never unloaded: the markers are process-wide and
/// `FreeLibrary` would dangle the resolved pointers. `None` when `d3d9.dll`
/// or one of its exports is missing (Wine without the PIX hooks), which
/// makes both markers no-ops.
static D3D_PERF: LazyLock<Option<D3dPerf>> = LazyLock::new(load);

fn d3d_perf() -> Option<&'static D3dPerf> {
    D3D_PERF.as_ref()
}

fn load() -> Option<D3dPerf> {
    // SAFETY: NUL-terminated UTF-16 module name.
    let module = unsafe { LoadLibraryW(D3D9_DLL.as_ptr()) };
    if module.is_null() {
        return None;
    }
    let begin = resolve(module, c"D3DPERF_BeginEvent")?;
    let end = resolve(module, c"D3DPERF_EndEvent")?;
    // SAFETY: both addresses are the named `d3d9.dll` exports with the
    // signatures above, and a function pointer and a raw code pointer have
    // the same representation.
    Some(unsafe {
        D3dPerf {
            begin: std::mem::transmute::<*const c_void, BeginEvent>(begin),
            end: std::mem::transmute::<*const c_void, EndEvent>(end),
        }
    })
}

fn resolve(module: *mut c_void, name: &CStr) -> Option<*const c_void> {
    // SAFETY: `module` is a live module handle and `name` is NUL-terminated.
    let proc = unsafe { GetProcAddress(module, name.as_ptr().cast::<u8>()) };
    if proc.is_null() { None } else { Some(proc) }
}

/// C's `device_debug_marker_begin` (`d3d11-subsystem.cpp.hpp:3290-3297`):
/// `D3DPERF_BeginEvent(ARGB(color), wide(markername))`. The device is
/// ignored; a missing `d3d9.dll` makes the call a no-op.
///
/// # Safety
/// `markername` is NULL or a NUL-terminated UTF-8 string; `color` is NULL
/// or four readable `f32`s.
pub(crate) unsafe fn device_debug_marker_begin(markername: *const c_char, color: *const f32) {
    let Some(perf) = d3d_perf() else {
        return;
    };
    let wide = if markername.is_null() {
        [0u16; WIDE_LEN]
    } else {
        // SAFETY: the caller passes a NUL-terminated string.
        let name = unsafe { CStr::from_ptr(markername) };
        utf8_to_wide_64(name.to_bytes())
    };
    let bgra = if color.is_null() {
        0
    } else {
        // SAFETY: the caller passes four readable floats.
        unsafe { bgra_from_color([*color, *color.add(1), *color.add(2), *color.add(3)]) }
    };
    // SAFETY: `begin` is the resolved export and `wide` has `WIDE_LEN`
    // readable units.
    unsafe { (perf.begin)(bgra, wide.as_ptr()) };
}

/// C's `device_debug_marker_end` (`d3d11-subsystem.cpp.hpp:3299-3304`):
/// `D3DPERF_EndEvent()`.
///
/// # Safety
/// None: the export takes no arguments and touches no caller memory.
pub(crate) unsafe fn device_debug_marker_end() {
    let Some(perf) = d3d_perf() else {
        return;
    };
    // SAFETY: `end` is the resolved export.
    unsafe { (perf.end)() };
}
