//! C ABI for `libobs/audio-monitoring/osx/coreaudio-enum-devices.c.h` and
//! `coreaudio-monitoring-available.c.h` (#7068), the CoreAudio monitor's
//! device enumeration, `devices_match()`, `get_desktop_default_id()` and its
//! availability answer.
//!
//! `obs_enum_audio_monitoring_devices()` and `obs_audio_monitoring_available()`
//! are declared `EXPORT` in `obs.h`, so the staticlib defines them and
//! `libobs/cmake/rust-exports.d/obs-audio-monitoring-coreaudio_enum_devices.txt`
//! lists them. `devices_match()` and `get_desktop_default_id()` have no
//! `EXPORT` and stay hidden through `rust-hidden.d`; `devices_match` is
//! already named by the PulseAudio wrapper's fragment.
//!
//! Every CoreAudio property call, property address, CFString conversion and
//! release, allocation, log and call to the caller's callback stays on the C
//! side of the ABI: the adapter in `coreaudio-enum-devices-adapter.c.h`,
//! compiled in the `libobs.rust-coreaudio-enum-devices` group, answers the
//! `coreaudio_enum_*` steps the safe core in
//! [`crate::coreaudio_enum_devices`] asks for. `devices_match()` is the one
//! C symbol this module defines that is not a `coreaudio_enum_*` step: on
//! macOS the PulseAudio wrapper is empty, and `coreaudio-output.c` calls
//! `devices_match()` inside libobs.

#![cfg(all(target_os = "macos", feature = "libobs-adapters"))]

use core::ffi::{CStr, c_char, c_void};
use core::ptr;
use std::ffi::CString;

use crate::coreaudio_enum_devices::{self as enum_core, Host};
use crate::ffi::null_monitoring::EnumDeviceCallback;

unsafe extern "C" {
    fn coreaudio_enum_device_streams_size(id: u32) -> u32;
    fn coreaudio_enum_device_uid(id: u32, out: *mut *const c_void) -> i32;
    fn coreaudio_enum_device_name(id: u32, out: *mut *const c_void) -> i32;
    fn coreaudio_enum_device_list_size(size: *mut u32) -> i32;
    fn coreaudio_enum_get_device_list(ids: *mut u32, size: *mut u32) -> i32;
    fn coreaudio_enum_default_output_device(id: *mut u32) -> i32;
    fn coreaudio_enum_system_output_device(id: *mut u32) -> i32;
    fn coreaudio_enum_copy_cstr(cfstr: *const c_void) -> *mut c_char;
    fn coreaudio_enum_cf_release(cfstr: *const c_void);
    fn coreaudio_enum_success(stat: i32, func: *const c_char, call: *const c_char) -> bool;
    fn coreaudio_enum_log_conversion(func: *const c_char, what: *const c_char);
    fn coreaudio_enum_malloc(size: usize) -> *mut c_void;
    fn coreaudio_enum_free(ptr: *mut c_void);
    fn coreaudio_enum_bstrdup(str: *const c_char) -> *mut c_char;
    fn coreaudio_enum_bzalloc(size: usize) -> *mut c_void;
    fn coreaudio_enum_bfree(ptr: *mut c_void);
    fn coreaudio_enum_call_callback(
        cb: EnumDeviceCallback,
        data: *mut c_void,
        name: *const c_char,
        id: *const c_char,
    ) -> bool;
}

/// The adapter's caller state: the callback and opaque `data` the ABI
/// receives. `get_desktop_default_id()` and `devices_match()` never invoke
/// it, so theirs is empty.
struct CoreAudioHost {
    cb: EnumDeviceCallback,
    data: *mut c_void,
}

impl CoreAudioHost {
    fn new(cb: EnumDeviceCallback, data: *mut c_void) -> Self {
        Self { cb, data }
    }

    fn empty() -> Self {
        Self {
            cb: None,
            data: ptr::null_mut(),
        }
    }
}

impl Host for CoreAudioHost {
    type Device = u32;
    type CfString = *const c_void;
    type CString = *mut c_char;
    type Ids = *mut u32;

    fn device_streams_size(&mut self, device: Self::Device) -> u32 {
        // SAFETY: the adapter only asks CoreAudio for a property size.
        unsafe { coreaudio_enum_device_streams_size(device) }
    }

    fn device_uid(&mut self, device: Self::Device) -> (i32, Option<Self::CfString>) {
        let mut cfstr = ptr::null();
        // SAFETY: `cfstr` is a writable out parameter for this call.
        let stat = unsafe { coreaudio_enum_device_uid(device, &mut cfstr) };
        let cfstr = if cfstr.is_null() { None } else { Some(cfstr) };
        (stat, cfstr)
    }

    fn device_name(&mut self, device: Self::Device) -> (i32, Option<Self::CfString>) {
        let mut cfstr = ptr::null();
        // SAFETY: `cfstr` is a writable out parameter for this call.
        let stat = unsafe { coreaudio_enum_device_name(device, &mut cfstr) };
        let cfstr = if cfstr.is_null() { None } else { Some(cfstr) };
        (stat, cfstr)
    }

    fn device_list_size(&mut self) -> (i32, u32) {
        let mut size = 0u32;
        // SAFETY: `size` is a writable out parameter for this call.
        let stat = unsafe { coreaudio_enum_device_list_size(&mut size) };
        (stat, size)
    }

    fn malloc(&mut self, size: u32) -> Option<Self::Ids> {
        let size = usize::try_from(size).unwrap_or(usize::MAX);
        // SAFETY: an allocation of `size` bytes, freed once by `free_ids`.
        let ids = unsafe { coreaudio_enum_malloc(size) }.cast::<u32>();
        if ids.is_null() { None } else { Some(ids) }
    }

    fn get_device_list(&mut self, ids: Self::Ids, size: &mut u32) -> i32 {
        // SAFETY: `ids` holds at least `*size` bytes and `size` is writable.
        unsafe { coreaudio_enum_get_device_list(ids, size) }
    }

    fn device_at(&mut self, ids: Self::Ids, index: u32) -> Self::Device {
        let index = usize::try_from(index).unwrap_or(usize::MAX);
        // SAFETY: the core only indexes below the count the list returned.
        unsafe { *ids.add(index) }
    }

    fn free_ids(&mut self, ids: Self::Ids) {
        // SAFETY: the pointer came from `coreaudio_enum_malloc`, once.
        unsafe { coreaudio_enum_free(ids.cast()) };
    }

    fn default_output_device(&mut self) -> (i32, Self::Device) {
        let mut id = 0u32;
        // SAFETY: `id` is a writable out parameter for this call.
        let stat = unsafe { coreaudio_enum_default_output_device(&mut id) };
        (stat, id)
    }

    fn system_output_device(&mut self) -> (i32, Self::Device) {
        let mut id = 0u32;
        // SAFETY: `id` is a writable out parameter for this call.
        let stat = unsafe { coreaudio_enum_system_output_device(&mut id) };
        (stat, id)
    }

    fn copy_cstr(&mut self, cfstr: Self::CfString) -> Option<Self::CString> {
        // SAFETY: `cfstr` is a live CFString the adapter can convert.
        let ptr = unsafe { coreaudio_enum_copy_cstr(cfstr) };
        if ptr.is_null() { None } else { Some(ptr) }
    }

    fn cf_release(&mut self, cfstr: Self::CfString) {
        // SAFETY: `cfstr` was received from the adapter and not released yet.
        unsafe { coreaudio_enum_cf_release(cfstr) };
    }

    fn success(&mut self, stat: i32, func: &str, call: &str) -> bool {
        let (Ok(func), Ok(call)) = (CString::new(func), CString::new(call)) else {
            return false;
        };
        // SAFETY: both strings are NUL-terminated for the duration of the call.
        unsafe { coreaudio_enum_success(stat, func.as_ptr(), call.as_ptr()) }
    }

    fn log_conversion(&mut self, func: &str, what: &str) {
        let (Ok(func), Ok(what)) = (CString::new(func), CString::new(what)) else {
            return;
        };
        // SAFETY: both strings are NUL-terminated for the duration of the call.
        unsafe { coreaudio_enum_log_conversion(func.as_ptr(), what.as_ptr()) };
    }

    fn bstrdup(&mut self, text: Self::CString) -> Option<Self::CString> {
        // SAFETY: `text` is a NUL-terminated string from the adapter.
        let ptr = unsafe { coreaudio_enum_bstrdup(text) };
        if ptr.is_null() { None } else { Some(ptr) }
    }

    fn bzalloc(&mut self, size: u32) -> Option<Self::CString> {
        let size = usize::try_from(size).unwrap_or(usize::MAX);
        // SAFETY: a zeroed allocation of `size` bytes, freed once by `bfree`.
        let ptr = unsafe { coreaudio_enum_bzalloc(size) }.cast::<c_char>();
        if ptr.is_null() { None } else { Some(ptr) }
    }

    fn bfree(&mut self, ptr: Option<Self::CString>) {
        if let Some(ptr) = ptr {
            // SAFETY: the pointer came from `bstrdup` or `bzalloc`, once.
            unsafe { coreaudio_enum_bfree(ptr.cast()) };
        }
    }

    fn cstr_bytes(&self, s: Self::CString) -> &[u8] {
        // SAFETY: every string the host holds is NUL-terminated and live for
        // the call; `None` is represented outside this method.
        unsafe { CStr::from_ptr(s) }.to_bytes()
    }

    fn call_callback(&mut self, name: Self::CString, id: Self::CString) -> bool {
        // SAFETY: `cb` is the caller's callback and `data` its pointer, as in
        // the C; both strings are NUL-terminated for the call.
        unsafe { coreaudio_enum_call_callback(self.cb, self.data, name, id) }
    }
}

/// A NUL-terminated string as bytes, or `None` for NULL.
///
/// # Safety
///
/// `s` is null or a NUL-terminated string that outlives the result.
unsafe fn cstr<'a>(s: *const c_char) -> Option<&'a [u8]> {
    if s.is_null() {
        None
    } else {
        // SAFETY: the caller passes a NUL-terminated string.
        Some(unsafe { CStr::from_ptr(s) }.to_bytes())
    }
}

/// Same contract as C `obs_enum_audio_monitoring_devices`.
///
/// # Safety
///
/// `cb` must be a valid callback, as in C; `data` is passed through to it.
#[unsafe(no_mangle)]
pub extern "C" fn obs_enum_audio_monitoring_devices(cb: EnumDeviceCallback, data: *mut c_void) {
    let mut host = CoreAudioHost::new(cb, data);
    enum_core::enumerate_devices(&mut host);
}

/// Same contract as C `obs_audio_monitoring_available`.
#[unsafe(no_mangle)]
pub extern "C" fn obs_audio_monitoring_available() -> bool {
    enum_core::available()
}

/// Same contract as C `get_desktop_default_id`.
///
/// # Safety
///
/// `p_id` is a writable `char *`; the buffer stored there, when the
/// allocation succeeds, is the caller's and is released with `bfree()`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn get_desktop_default_id(p_id: *mut *mut c_char) {
    if p_id.is_null() {
        return;
    }
    // SAFETY: the caller's out parameter.
    let current = unsafe { *p_id };
    let mut id = if current.is_null() {
        None
    } else {
        Some(current)
    };
    let mut host = CoreAudioHost::empty();
    enum_core::get_desktop_default_id(&mut host, &mut id);
    // SAFETY: the caller's out parameter.
    unsafe { *p_id = id.unwrap_or(ptr::null_mut()) };
}

/// Same contract as C `devices_match`.
///
/// # Safety
///
/// `id1` and `id2` are null or NUL-terminated strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn devices_match(id1: *const c_char, id2: *const c_char) -> bool {
    // SAFETY: the caller's strings.
    let id1 = unsafe { cstr(id1) };
    // SAFETY: the caller's strings.
    let id2 = unsafe { cstr(id2) };
    let mut host = CoreAudioHost::empty();
    enum_core::devices_match(&mut host, id1, id2)
}
