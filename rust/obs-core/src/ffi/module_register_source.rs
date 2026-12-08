//! C ABI shim for `obs_register_source_s` (`libobs/obs-module-register-source.c.h`,
//! #6343).
//!
//! Every read of the caller's `struct obs_source_info`, `get_source_info2()`,
//! the type lists, `loadingModule` and the `free_type_data` call stay behind
//! thin C adapters in `libobs/obs-module-register-source-fields.c.h`; Rust
//! mirrors no C struct layout and delegates the order to
//! [`crate::module_register_source`]. The log lines are the C's formats,
//! byte for byte, passed to `blog()` through [`Calls`] so the parity test can
//! record them.

use core::ffi::{CStr, c_char, c_int, c_uint, c_ulonglong, c_void};
use core::marker::PhantomData;
use std::ffi::CString;

use crate::module_register_source::{Copied, Log, Registrar, register_source};
use crate::module_source_rules::{Broken, Callbacks, List};

/// `LOG_ERROR`.
pub const LOG_ERROR: c_int = 100;
/// `LOG_WARNING`.
pub const LOG_WARNING: c_int = 200;

/// `OBS_MODULE_SOURCE_RULES_LIST_*`, as the adapter's push takes them.
const LIST_NONE: u32 = 1;
const LIST_INPUT: u32 = 2;
const LIST_FILTER: u32 = 3;
const LIST_TRANSITION: u32 = 4;

unsafe extern "C" {
    fn blog(level: c_int, format: *const c_char, ...);
    fn obs_module_register_source_fields_id(info: *const c_void) -> *const c_char;
    fn obs_module_register_source_fields_type(info: *const c_void) -> u32;
    fn obs_module_register_source_fields_flags(info: *const c_void) -> u32;
    fn obs_module_register_source_fields_version(info: *const c_void, size: usize) -> u32;
    fn obs_module_register_source_fields_exists(info: *const c_void, version: u32) -> bool;
    fn obs_module_register_source_fields_info_size() -> usize;
    fn obs_module_register_source_fields_copied_type(info: *const c_void, size: usize) -> u32;
    fn obs_module_register_source_fields_copied_flags(info: *const c_void, size: usize) -> u32;
    fn obs_module_register_source_fields_copied_get_width(info: *const c_void, size: usize)
    -> bool;
    fn obs_module_register_source_fields_copied_get_height(
        info: *const c_void,
        size: usize,
    ) -> bool;
    fn obs_module_register_source_fields_copied_version(info: *const c_void, size: usize) -> u32;
    fn obs_module_register_source_fields_copied_id(
        info: *const c_void,
        size: usize,
    ) -> *const c_char;
    fn obs_module_register_source_fields_callbacks(info: *const c_void, size: usize) -> u32;
    fn obs_module_register_source_fields_push(
        info: *const c_void,
        size: usize,
        list: u32,
        flags: u32,
        id: *const c_char,
    );
    fn obs_module_register_source_fields_loading() -> bool;
    fn obs_module_register_source_fields_record(info: *const c_void);
    fn obs_module_register_source_fields_free_type_data(info: *const c_void, size: usize);
}

/// `blog()`, as the C calls it for each log line.
///
/// # Safety
///
/// Each method is `blog(level, format, ...)` with the format's conversions
/// matched by the arguments given.
pub unsafe trait Calls {
    /// `blog(level, format, id)`, the format with one `%s`.
    ///
    /// # Safety
    ///
    /// `id` is what the C passes: the caller's `info->id`, or the copy's.
    unsafe fn log_id(level: c_int, format: &'static CStr, id: *const c_char);
    /// `blog(level, format, value)`, the format with one `%u`.
    fn log_uint(level: c_int, format: &'static CStr, value: c_uint);
    /// `blog(level, format, size, supported)`, the format with two `%llu`.
    fn log_sizes(level: c_int, format: &'static CStr, size: c_ulonglong, supported: c_ulonglong);
}

/// libobs's own `blog()`.
pub enum Libobs {}

// SAFETY: each call passes the arguments its format names.
unsafe impl Calls for Libobs {
    unsafe fn log_id(level: c_int, format: &'static CStr, id: *const c_char) {
        // SAFETY: one `%s`, given the id as the C gives it.
        unsafe { blog(level, format.as_ptr(), id) }
    }

    fn log_uint(level: c_int, format: &'static CStr, value: c_uint) {
        // SAFETY: one `%u`, given an `unsigned int`.
        unsafe { blog(level, format.as_ptr(), value) }
    }

    fn log_sizes(level: c_int, format: &'static CStr, size: c_ulonglong, supported: c_ulonglong) {
        // SAFETY: two `%llu`, given two `unsigned long long`s.
        unsafe { blog(level, format.as_ptr(), size, supported) }
    }
}

/// The C's format for each log line, with its level.
pub const fn format(log: Log) -> (c_int, &'static CStr) {
    match log {
        Log::UnknownType(_) => (
            LOG_WARNING,
            c"obs_register_source: Tried to register unknown source type: %u",
        ),
        Log::Duplicate => (
            LOG_WARNING,
            c"obs_register_source: Source '%s' already exists!  Duplicate library?",
        ),
        Log::TooLarge => (
            LOG_WARNING,
            c"obs_register_source: Tried to register obs_source_info with size %llu which is more than libobs currently supports (%llu)",
        ),
        Log::IgnoredWidth => (
            LOG_WARNING,
            c"obs_register_source: get_width ignored registering transition '%s'",
        ),
        Log::IgnoredHeight => (
            LOG_WARNING,
            c"obs_register_source: get_height ignored registering transition '%s'",
        ),
        Log::Broken(Broken::CompositeAudio) => (
            LOG_WARNING,
            c"obs_register_source: Source '%s': Composite sources cannot be audio sources",
        ),
        Log::Broken(Broken::CompositeAsync) => (
            LOG_WARNING,
            c"obs_register_source: Source '%s': Composite sources cannot be async sources",
        ),
        Log::Broken(Broken::NoGetName) => (
            LOG_ERROR,
            c"Required value 'get_name' for '%s' not found.  obs_register_source failed.",
        ),
        Log::Broken(Broken::NoGetWidth) => (
            LOG_ERROR,
            c"Required value 'get_width' for '%s' not found.  obs_register_source failed.",
        ),
        Log::Broken(Broken::NoGetHeight) => (
            LOG_ERROR,
            c"Required value 'get_height' for '%s' not found.  obs_register_source failed.",
        ),
        Log::Broken(Broken::NoAudioRender) => (
            LOG_ERROR,
            c"Required value 'audio_render' for '%s' not found.  obs_register_source failed.",
        ),
    }
}

struct Bridge<C> {
    info: *const c_void,
    size: usize,
    calls: PhantomData<C>,
}

impl<C: Calls> Registrar for Bridge<C> {
    fn source_type(&mut self) -> u32 {
        // SAFETY: `info` is the caller's valid structure; the C reads its
        // type whatever the size.
        unsafe { obs_module_register_source_fields_type(self.info) }
    }

    fn info_flags(&mut self) -> u32 {
        // SAFETY: as `source_type`.
        unsafe { obs_module_register_source_fields_flags(self.info) }
    }

    fn version(&mut self) -> u32 {
        // SAFETY: `info` is the caller's valid structure; the adapter reads
        // the version only when it lies wholly within `size`.
        unsafe { obs_module_register_source_fields_version(self.info, self.size) }
    }

    fn exists(&mut self, version: u32) -> bool {
        // SAFETY: `info` is the caller's valid structure.
        unsafe { obs_module_register_source_fields_exists(self.info, version) }
    }

    fn sizes(&mut self) -> (usize, usize) {
        // SAFETY: takes nothing.
        (self.size, unsafe {
            obs_module_register_source_fields_info_size()
        })
    }

    fn copied(&mut self) -> Copied {
        // SAFETY: `info` is the caller's valid structure, at least `size`
        // bytes long, and `size` is supported; the adapters copy only whole
        // fields within it.
        unsafe {
            Copied {
                source_type: obs_module_register_source_fields_copied_type(self.info, self.size),
                flags: obs_module_register_source_fields_copied_flags(self.info, self.size),
                get_width: obs_module_register_source_fields_copied_get_width(self.info, self.size),
                get_height: obs_module_register_source_fields_copied_get_height(
                    self.info, self.size,
                ),
                version: obs_module_register_source_fields_copied_version(self.info, self.size),
            }
        }
    }

    fn copied_id(&mut self) -> Option<Vec<u8>> {
        // SAFETY: as `copied`.
        let id = unsafe { obs_module_register_source_fields_copied_id(self.info, self.size) };
        if id.is_null() {
            return None;
        }
        // SAFETY: a set id is the caller's NUL-terminated string.
        Some(unsafe { CStr::from_ptr(id) }.to_bytes().to_vec())
    }

    fn callbacks(&mut self) -> Callbacks {
        // SAFETY: `info` is the caller's valid structure; the adapter reads
        // each callback only when it lies wholly within `size`.
        Callbacks::from_bits(unsafe {
            obs_module_register_source_fields_callbacks(self.info, self.size)
        })
    }

    fn log(&mut self, log: Log) {
        let (level, text) = format(log);
        match log {
            Log::UnknownType(source_type) => C::log_uint(level, text, source_type),
            Log::TooLarge => {
                // SAFETY: takes nothing.
                let supported = unsafe { obs_module_register_source_fields_info_size() };
                C::log_sizes(
                    level,
                    text,
                    self.size as c_ulonglong,
                    supported as c_ulonglong,
                );
            }
            Log::IgnoredWidth | Log::IgnoredHeight => {
                // SAFETY: `info` is the caller's valid structure and `size`
                // is supported; the copy's id is passed to `%s` as the C
                // passes it.
                unsafe {
                    C::log_id(
                        level,
                        text,
                        obs_module_register_source_fields_copied_id(self.info, self.size),
                    );
                }
            }
            Log::Duplicate | Log::Broken(_) => {
                // SAFETY: `info` is the caller's valid structure; the id is
                // passed to `%s` as the C passes it.
                unsafe { C::log_id(level, text, obs_module_register_source_fields_id(self.info)) }
            }
        }
    }

    fn push(&mut self, list: List, flags: u32, id: Option<&[u8]>) {
        let list = match list {
            List::Input => LIST_INPUT,
            List::Filter => LIST_FILTER,
            List::Transition => LIST_TRANSITION,
            List::None | List::Unknown => LIST_NONE,
        };
        // The versioned id is a C string's bytes and a number: no NUL.
        let id = id.and_then(|id| CString::new(id).ok());
        let id_ptr = id.as_ref().map_or(core::ptr::null(), |id| id.as_ptr());
        // SAFETY: `info` is the caller's valid structure, at least `size`
        // bytes long, and `size` is supported; `id_ptr` is NULL or a
        // NUL-terminated string the adapter copies.
        unsafe {
            obs_module_register_source_fields_push(self.info, self.size, list, flags, id_ptr);
        }
    }

    fn loading(&mut self) -> bool {
        // SAFETY: takes nothing.
        unsafe { obs_module_register_source_fields_loading() }
    }

    fn record(&mut self) {
        // SAFETY: `info` is the caller's valid structure and a module is
        // loading.
        unsafe { obs_module_register_source_fields_record(self.info) }
    }

    fn free_type_data(&mut self) {
        // SAFETY: `info` is the caller's valid structure; the adapter reads
        // `type_data` and `free_type_data` only when whole within `size`.
        unsafe { obs_module_register_source_fields_free_type_data(self.info, self.size) }
    }
}

/// `obs_register_source_s` through `C`'s `blog()`, usable directly by the
/// Tier 3 parity test.
///
/// # Safety
///
/// Same contract as C `obs_register_source_s`: `info` points to a readable
/// `struct obs_source_info` at least `size` bytes long, its `type` and
/// `output_flags` readable whatever the size, and libobs's core is
/// initialized.
pub unsafe fn register_source_with<C: Calls>(info: *const c_void, size: usize) {
    register_source(&mut Bridge::<C> {
        info,
        size,
        calls: PhantomData,
    });
}

/// # Safety
///
/// Same contract as C `obs_register_source_s`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_register_source_s(info: *const c_void, size: usize) {
    // SAFETY: forwarded from the C ABI caller.
    unsafe { register_source_with::<Libobs>(info, size) }
}
