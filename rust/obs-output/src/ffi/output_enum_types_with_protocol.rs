//! C ABI for `libobs/obs-output-enum-types-with-protocol.c.h`.
//!
//! The public `obs_enum_output_types_with_protocol` is swapped in hybrid
//! libobs. The registered-protocol gate is the existing Rust
//! `obs_is_output_protocol_registered` export of `obs-core`, reached through
//! the C ABI; the output types stay in C and are read only through the
//! private `obs_output_enum_types_with_protocol_*` field adapters, which
//! re-read `obs->output_types` for every index. Rust never reads
//! `struct obs_output_info`'s layout.
//!
//! Intentional difference: a NULL callback returns before any read, where
//! the C stores and dereferences it. libobs never passes one, and
//! `test_output_protocol_null` pins that the NULL protocol returns without a
//! callback.

use core::ffi::{CStr, c_char, c_void};

use crate::protocols;

type EnumCb = unsafe extern "C" fn(*mut c_void, *const c_char) -> bool;

unsafe extern "C" {
    fn obs_is_output_protocol_registered(protocol: *const c_char) -> bool;
    fn obs_output_enum_types_with_protocol_count() -> usize;
    fn obs_output_enum_types_with_protocol_flags(index: usize) -> u32;
    fn obs_output_enum_types_with_protocol_protocols(index: usize) -> *const c_char;
    fn obs_output_enum_types_with_protocol_id(index: usize) -> *const c_char;
}

/// The bytes of a borrowed C string, or `None` for NULL.
///
/// The `'a` is the caller's: every pointer the adapter returns is live for
/// the whole walk, as the C 's `obs->output_types` entries are, and the call
/// re-reads each one before it uses it.
unsafe fn bytes<'a>(string: *const c_char) -> Option<&'a [u8]> {
    if string.is_null() {
        None
    } else {
        // SAFETY: a non-NULL pointer is a borrowed NUL-terminated string that
        // stays live and unmodified for the call.
        Some(unsafe { CStr::from_ptr(string) }.to_bytes())
    }
}

/// `void obs_enum_output_types_with_protocol(const char *protocol, void *data,
/// bool (*enum_cb)(void *data, const char *id))`.
///
/// # Safety
///
/// As the C: `protocol` is NULL or points to a NUL-terminated string, and
/// every registered output's `id` and `protocols` stay live while the walk
/// runs. The callback, when non-NULL, may be called with `data` and must obey
/// the C contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_enum_output_types_with_protocol(
    protocol: *const c_char,
    data: *mut c_void,
    enum_cb: Option<EnumCb>,
) {
    // Intentional difference: the C dereferences a NULL callback; this
    // returns before reading the protocol or the output types.
    let Some(enum_cb) = enum_cb else {
        return;
    };
    // SAFETY: the caller's protocol is NULL or NUL-terminated and live.
    let protocol_bytes = unsafe { bytes(protocol) };
    let registered = |_: &[u8]| {
        // SAFETY: the gate reads the protocol pointer exactly as the C does.
        unsafe { obs_is_output_protocol_registered(protocol) }
    };
    let count = || {
        // SAFETY: the C adapter re-reads the live registry.
        unsafe { obs_output_enum_types_with_protocol_count() }
    };
    let flags = |index| {
        // SAFETY: `index` is below the count the adapter just returned; the
        // adapter bounds no index itself, as the C darray does not.
        unsafe { obs_output_enum_types_with_protocol_flags(index) }
    };
    let lists = |index| {
        // SAFETY: as `flags`; a NULL list is allowed and matches nothing.
        unsafe { bytes(obs_output_enum_types_with_protocol_protocols(index)) }
    };
    let id = |index| {
        // SAFETY: as `flags`; the C adapter reads the entry's id.
        unsafe { obs_output_enum_types_with_protocol_id(index) }
    };
    let call = |id: *const c_char| {
        // SAFETY: the C callback contract; `data` is passed through unchanged.
        unsafe { enum_cb(data, id) }
    };
    protocols::enumerate_with_protocol(
        protocol_bytes,
        registered,
        count,
        flags,
        lists,
        id,
        Some(call),
    );
}
