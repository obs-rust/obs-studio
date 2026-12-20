//! `oracle_*` build of `libobs/obs-context-runtime.c.h` (#7091)
//! (oracle/context_runtime.c).
//!
//! The unmodified file runs over a per-thread fixture holding a real
//! `struct obs_core` for the unnamed counter (`obs->data.unnamed_index`) and a
//! real uthash name table (`HASH_ADD_STR` of `struct obs_context_data`), with
//! the C reference name functions of `oracle/context_names.c` underneath.
//! [`oracle_context_runtime_reset`] arms the thread's fixture, [`oracle_context_runtime_taken`]
//! fills the table, the three calls run one at a time, and the counter and
//! the ordered trace are read back. The names returned are `bmalloc`'d.

use core::ffi::{c_char, c_longlong};

unsafe extern "C" {
    /// Arms this thread's fixture: an empty table, `counter` in
    /// `obs->data.unnamed_index` and an empty trace.
    pub fn oracle_context_runtime_reset(counter: c_longlong);
    /// Adds a context named `name` to the fixture's uthash name table.
    pub fn oracle_context_runtime_taken(name: *const c_char);
    /// `dup_name(name, private)` of `obs-context-runtime.c.h`: the
    /// `bmalloc`'d name, or NULL.
    pub fn oracle_context_runtime_dup(name: *const c_char, private: bool) -> *mut c_char;
    /// `context_name_exists(table, name)` of `obs-context-runtime.c.h`.
    pub fn oracle_context_runtime_exists(name: *const c_char) -> bool;
    /// `obs_context_deduplicate_name(table, name)` of
    /// `obs-context-runtime.c.h`: the `bmalloc`'d name, or NULL.
    pub fn oracle_context_runtime_deduplicate(name: *const c_char) -> *mut c_char;
    /// `obs->data.unnamed_index` as it stands.
    pub fn oracle_context_runtime_counter() -> c_longlong;
    /// The ordered trace so far, NUL-terminated.
    pub fn oracle_context_runtime_trace() -> *const c_char;
    /// Frees the fixture's table and names.
    pub fn oracle_context_runtime_clear();
}
