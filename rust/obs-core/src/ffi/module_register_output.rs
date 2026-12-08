//! C ABI shim for `obs_register_output_s` (`libobs/obs-module-register-output.c.h`,
//! #6339).
//!
//! Every read of the caller's `struct obs_output_info`, `find_output()`,
//! `obs->output_types`, `obs->data.protocols`, `loadingModule` and the
//! `free_type_data` call stay behind thin C adapters in
//! `libobs/obs-module-register-output-fields.c.h`; Rust mirrors no C struct
//! layout and delegates the order to [`crate::module_register_output`]. The
//! log lines are the C's formats, byte for byte, passed to `blog()` through
//! [`Calls`] so the parity test can record them.

use core::ffi::{CStr, c_char, c_int, c_ulonglong, c_void};
use core::marker::PhantomData;
use std::ffi::CString;

use crate::module_register_copy::{self, Gate};
use crate::module_register_output::{Refusal, Registrar, Required, register_output};
use crate::module_type_rules::Callbacks;

/// `LOG_ERROR`.
pub const LOG_ERROR: c_int = 100;
/// `LOG_WARNING`.
pub const LOG_WARNING: c_int = 200;

unsafe extern "C" {
    fn blog(level: c_int, format: *const c_char, ...);
    fn obs_module_register_output_fields_id(info: *const c_void) -> *const c_char;
    fn obs_module_register_output_fields_exists(info: *const c_void) -> bool;
    fn obs_module_register_output_fields_callbacks(info: *const c_void, size: usize) -> u32;
    fn obs_module_register_output_fields_flags(info: *const c_void) -> u32;
    fn obs_module_register_output_fields_info_size() -> usize;
    fn obs_module_register_output_fields_push(info: *const c_void, size: usize);
    fn obs_module_register_output_fields_protocols(info: *const c_void) -> *const c_char;
    fn obs_module_register_output_fields_protocol_listed(protocol: *const c_char) -> bool;
    fn obs_module_register_output_fields_add_protocol(protocol: *const c_char);
    fn obs_module_register_output_fields_loading() -> bool;
    fn obs_module_register_output_fields_record(info: *const c_void);
    fn obs_module_register_output_fields_free_type_data(info: *const c_void, size: usize);
}

/// `blog()`, as the C calls it for each refusal.
///
/// # Safety
///
/// Each method is `blog(level, format, ...)` with the format's conversions
/// matched by the arguments given.
pub unsafe trait Calls {
    /// `blog(level, format)`, the format with no conversions.
    fn log(level: c_int, format: &'static CStr);
    /// `blog(level, format, id)`, the format with one `%s`.
    ///
    /// # Safety
    ///
    /// `id` is what the C passes: the caller's `info->id`.
    unsafe fn log_id(level: c_int, format: &'static CStr, id: *const c_char);
    /// `blog(level, format, size, supported)`, the format with two `%llu`.
    fn log_sizes(level: c_int, format: &'static CStr, size: c_ulonglong, supported: c_ulonglong);
}

/// libobs's own `blog()`.
pub enum Libobs {}

// SAFETY: each call passes the arguments its format names.
unsafe impl Calls for Libobs {
    fn log(level: c_int, format: &'static CStr) {
        // SAFETY: a static format with no conversions.
        unsafe { blog(level, format.as_ptr()) }
    }

    unsafe fn log_id(level: c_int, format: &'static CStr, id: *const c_char) {
        // SAFETY: one `%s`, given the caller's id as the C gives it.
        unsafe { blog(level, format.as_ptr(), id) }
    }

    fn log_sizes(level: c_int, format: &'static CStr, size: c_ulonglong, supported: c_ulonglong) {
        // SAFETY: two `%llu`, given two `unsigned long long`s.
        unsafe { blog(level, format.as_ptr(), size, supported) }
    }
}

/// The C's format for each refusal, with its level.
pub const fn format(refusal: Refusal) -> (c_int, &'static CStr) {
    match refusal {
        Refusal::Duplicate => (
            LOG_WARNING,
            c"obs_register_output: Output id '%s' already exists!  Duplicate library?",
        ),
        Refusal::Required(Required::GetName) => (
            LOG_ERROR,
            c"Required value 'get_name' for '%s' not found.  obs_register_output failed.",
        ),
        Refusal::Required(Required::Create) => (
            LOG_ERROR,
            c"Required value 'create' for '%s' not found.  obs_register_output failed.",
        ),
        Refusal::Required(Required::Destroy) => (
            LOG_ERROR,
            c"Required value 'destroy' for '%s' not found.  obs_register_output failed.",
        ),
        Refusal::Required(Required::Start) => (
            LOG_ERROR,
            c"Required value 'start' for '%s' not found.  obs_register_output failed.",
        ),
        Refusal::Required(Required::Stop) => (
            LOG_ERROR,
            c"Required value 'stop' for '%s' not found.  obs_register_output failed.",
        ),
        Refusal::Required(Required::Protocols) => (
            LOG_ERROR,
            c"Required value 'protocols' for '%s' not found.  obs_register_output failed.",
        ),
        Refusal::Required(Required::EncodedPacket) => (
            LOG_ERROR,
            c"Required value 'encoded_packet' for '%s' not found.  obs_register_output failed.",
        ),
        Refusal::Required(Required::RawVideo) => (
            LOG_ERROR,
            c"Required value 'raw_video' for '%s' not found.  obs_register_output failed.",
        ),
        Refusal::Required(Required::RawAudio) => (
            LOG_ERROR,
            c"Required value 'raw_audio' for '%s' not found.  obs_register_output failed.",
        ),
        Refusal::Required(Required::RawAudio2) => (
            LOG_ERROR,
            c"Required value 'raw_audio2' for '%s' not found.  obs_register_output failed.",
        ),
        Refusal::OutsideLoad => (
            LOG_ERROR,
            c"Tried to register obs_output_info outside of obs_module_load",
        ),
        Refusal::TooLarge => (
            LOG_ERROR,
            c"Tried to register obs_output_info with size %llu which is more than libobs currently supports (%llu)",
        ),
    }
}

struct Bridge<C> {
    info: *const c_void,
    size: usize,
    calls: PhantomData<C>,
}

impl<C: Calls> Registrar for Bridge<C> {
    fn exists(&mut self) -> bool {
        // SAFETY: `info` is the caller's valid structure.
        unsafe { obs_module_register_output_fields_exists(self.info) }
    }

    fn callbacks(&mut self) -> Callbacks {
        // SAFETY: `info` is the caller's valid structure; the adapter reads
        // each callback only when it lies wholly within `size`.
        Callbacks::from_bits(unsafe {
            obs_module_register_output_fields_callbacks(self.info, self.size)
        })
    }

    fn flags(&mut self) -> u32 {
        // SAFETY: `info` is the caller's valid structure; the C reads its
        // flags whatever the size.
        unsafe { obs_module_register_output_fields_flags(self.info) }
    }

    fn gate(&mut self) -> Gate {
        // SAFETY: takes nothing.
        let supported = unsafe { obs_module_register_output_fields_info_size() };
        module_register_copy::gate(self.size, supported)
    }

    fn log(&mut self, refusal: Refusal) {
        let (level, text) = format(refusal);
        match refusal {
            Refusal::OutsideLoad => C::log(level, text),
            Refusal::TooLarge => {
                // SAFETY: takes nothing.
                let supported = unsafe { obs_module_register_output_fields_info_size() };
                C::log_sizes(
                    level,
                    text,
                    self.size as c_ulonglong,
                    supported as c_ulonglong,
                );
            }
            Refusal::Duplicate | Refusal::Required(_) => {
                // SAFETY: `info` is the caller's valid structure; the id is
                // passed to `%s` as the C passes it.
                unsafe {
                    C::log_id(
                        level,
                        text,
                        obs_module_register_output_fields_id(self.info),
                    )
                }
            }
        }
    }

    fn push(&mut self) {
        // SAFETY: `info` is the caller's valid structure, at least `size`
        // bytes long; the adapter copies only whole fields within `size`.
        unsafe { obs_module_register_output_fields_push(self.info, self.size) }
    }

    fn protocols(&mut self) -> Vec<u8> {
        // SAFETY: `info` is the caller's valid structure; a service output
        // passed the rules, so `protocols` lies within `size` and is set.
        let protocols = unsafe { obs_module_register_output_fields_protocols(self.info) };
        if protocols.is_null() {
            return Vec::new();
        }
        // SAFETY: a set `protocols` is the caller's NUL-terminated string.
        unsafe { CStr::from_ptr(protocols) }.to_bytes().to_vec()
    }

    fn protocol_listed(&mut self, protocol: &[u8]) -> bool {
        // A segment of a C string holds no NUL; were one there, it would be
        // left out as listed.
        let Ok(protocol) = CString::new(protocol) else {
            return true;
        };
        // SAFETY: a NUL-terminated protocol.
        unsafe { obs_module_register_output_fields_protocol_listed(protocol.as_ptr()) }
    }

    fn add_protocol(&mut self, protocol: &[u8]) {
        let Ok(protocol) = CString::new(protocol) else {
            return;
        };
        // SAFETY: a NUL-terminated protocol; the adapter copies it.
        unsafe { obs_module_register_output_fields_add_protocol(protocol.as_ptr()) }
    }

    fn loading(&mut self) -> bool {
        // SAFETY: takes nothing.
        unsafe { obs_module_register_output_fields_loading() }
    }

    fn record(&mut self) {
        // SAFETY: `info` is the caller's valid structure and a module is
        // loading.
        unsafe { obs_module_register_output_fields_record(self.info) }
    }

    fn free_type_data(&mut self) {
        // SAFETY: `info` is the caller's valid structure; the adapter reads
        // `type_data` and `free_type_data` only when whole within `size`.
        unsafe { obs_module_register_output_fields_free_type_data(self.info, self.size) }
    }
}

/// `obs_register_output_s` through `C`'s `blog()`, usable directly by the
/// Tier 3 parity test.
///
/// # Safety
///
/// Same contract as C `obs_register_output_s`: `info` points to a readable
/// `struct obs_output_info` at least `size` bytes long (or `size` is 0),
/// and libobs's core is initialized.
pub unsafe fn register_output_with<C: Calls>(info: *const c_void, size: usize) {
    register_output(&mut Bridge::<C> {
        info,
        size,
        calls: PhantomData,
    });
}

/// # Safety
///
/// Same contract as C `obs_register_output_s`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_register_output_s(info: *const c_void, size: usize) {
    // SAFETY: forwarded from the C ABI caller.
    unsafe { register_output_with::<Libobs>(info, size) }
}
