//! C ABI for the context runtime entry points of
//! `libobs/obs-context-runtime.c.h` (#7091).
//!
//! The live `obs-context-setname-fields.c.h`, `obs-context-setup-fields.c.h`
//! and `obs-context-table-names-fields.c.h` adapters inside `libobs` call
//! them. They are private to libobs (no `EXPORT`, no public header), so the
//! shims stay hidden (`libobs/cmake/rust-hidden.d`). The two C steps, the
//! address of `obs->data.unnamed_index` and the uthash lookup, stay behind
//! the thin C adapters in `libobs/obs-context-runtime-fields.c.h`; Rust
//! mirrors no C struct layout.
//!
//! The shims forward to the [`crate::ffi::context_names`] ABI on purpose:
//! its unique-name hints (#6515) key on the table head, so many copies of one
//! name stay linear, and `obs_context_name_hints_forget` stays in force. The
//! hint-less safe core [`crate::context_runtime`] is the C reference's
//! behaviour, not what the live path runs.

use core::ffi::{c_char, c_longlong, c_void};

use crate::ffi::context_names::{obs_context_name_deduplicate_table, obs_context_name_dup};

unsafe extern "C" {
    fn obs_context_runtime_unnamed_index() -> *mut c_longlong;
    fn obs_context_runtime_table_contains(phash: *mut c_void, name: *const c_char) -> bool;
}

/// `dup_name()` of `obs-context-runtime.c.h`: the name a context gets, from
/// the counter `obs->data.unnamed_index`.
///
/// # Safety
///
/// `name` is null or NUL-terminated.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_context_runtime_dup_name(
    name: *const c_char,
    private: bool,
) -> *mut c_char {
    // SAFETY: the adapter returns the address of the live core's counter,
    // which `obs_context_name_dup` reads and counts up.
    let unnamed_index = unsafe { obs_context_runtime_unnamed_index() };
    // SAFETY: the caller guarantees `name` is null or NUL-terminated, and
    // the counter is the live one.
    unsafe { obs_context_name_dup(name, private, unnamed_index) }
}

/// The Rust side of the uthash lookup: `obs_context_runtime_table_contains`
/// with the caller's table head and name.
///
/// # Safety
///
/// `phash` is the head of a live name table, under the mutex that guards it,
/// and `name` is null or NUL-terminated.
unsafe extern "C" fn table_contains(phash: *mut c_void, name: *const c_char) -> bool {
    // SAFETY: the caller guarantees a live table head and a null or
    // NUL-terminated name, which the adapter only reads.
    unsafe { obs_context_runtime_table_contains(phash, name) }
}

/// `obs_context_deduplicate_name()` of `obs-context-runtime.c.h`: NULL when
/// the name is free, else the name made unique.
///
/// # Safety
///
/// `phash` is the head of a live name table, under the mutex that guards it,
/// and `name` is null or NUL-terminated.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_context_runtime_deduplicate_name(
    phash: *mut c_void,
    name: *const c_char,
) -> *mut c_char {
    // SAFETY: the caller guarantees a live table head and a null or
    // NUL-terminated name; `table_contains` reads the table only under the
    // caller's mutex, and `phash` keys the unique-name hints.
    unsafe { obs_context_name_deduplicate_table(name, Some(table_contains), phash) }
}
