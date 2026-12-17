//! Safe core of `libobs/obs-context-runtime.c.h`: the context runtime helpers
//! (#7091).
//!
//! Three small helpers sit between `obs.c` and the context names already
//! ported in [`crate::context_names`]. [`dup_name`] is the C's `dup_name()`: it
//! passes `&obs->data.unnamed_index` to [`crate::context_names::name_dup`] so a
//! NULL or empty name gets `"__unnamed%04lld"`. [`name_exists`] is the C's
//! `context_name_exists()`: `HASH_FIND_STR` of `name` in the table whose head
//! is `phash`. [`deduplicate_name`] is the C's
//! `obs_context_deduplicate_name()`: `obs_context_name_deduplicate_table()`
//! with that lookup as its callback.
//!
//! [`Host`] holds exactly the two steps that stay C: the counter's address
//! and the uthash lookup. `table` is the void-pointer head of a name table and
//! is handed to the lookup untouched; the caller owns the table and its mutex,
//! the counter's storage and the allocator. The live adapters in
//! `libobs/obs-context-runtime-fields.c.h` provide the two C steps, and the
//! hidden shims in [`crate::ffi::context_runtime`] call them: those shims
//! forward to the [`crate::ffi::context_names`] ABI, whose unique-name hints
//! (#6515) stay in force, so this safe core (suffix from 2, no hints) is the
//! C reference's behaviour.
//!
//! Kept as the C has it, characterized and not endorsed (#1788):
//!
//! - `context_name_exists()` hands the caller's name to `HASH_FIND_STR`, which
//!   calls `strlen` on it. A NULL name is therefore not a key any table can
//!   hold; the glue forwards it as it is, and [`Host::exists`] takes `None`
//!   for it so a host can record the question instead of hashing it. `obs.c`
//!   never asks: a rename to NULL takes the unnamed name without
//!   deduplication.
//! - the counter is read through a pointer and counted up without a lock;
//! - this table entry point asks from suffix 2 on every call. The unique-name
//!   hints (#6515) live in [`crate::context_names::Hints`], which the C
//!   reference's callers do not keep.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

use crate::context_names::{Lookup, deduplicate, name_dup};

/// The two C-side steps the runtime helpers need.
pub trait Host {
    /// `&obs->data.unnamed_index`: the address [`dup_name`] passes to
    /// [`crate::context_names::name_dup`], counted up for an unnamed name.
    fn unnamed_index(&mut self) -> &mut i64;

    /// `HASH_FIND_STR(head, name, item)`: whether the table whose head is
    /// `table` holds `name`. The head is passed through as the C passes
    /// `phash`; `None` is the NULL pointer the C forwards from a NULL name,
    /// which no uthash table can look up.
    fn exists(&mut self, table: usize, name: Option<&[u8]>) -> bool;
}

/// `dup_name()`: the name a context gets, from `obs_context_name_dup()`.
///
/// `None` for a private context without a name; `"__unnamed%04lld"` from the
/// counter, which counts up, for a NULL or empty name; else a copy of `name`.
pub fn dup_name<H: Host>(host: &mut H, name: Option<&[u8]>, private: bool) -> Option<Vec<u8>> {
    let counter = host.unnamed_index();
    name_dup(name, private, counter)
}

/// `context_name_exists()`: `HASH_FIND_STR` of `name` in the table whose head
/// is `table`.
pub fn name_exists<H: Host>(host: &mut H, table: usize, name: Option<&[u8]>) -> bool {
    host.exists(table, name)
}

/// `obs_context_deduplicate_name()`: `None` when the name is free, else the
/// first `"<name> <n>"` from 2 up that the table does not hold (the C's
/// `obs_context_name_deduplicate_table()`).
///
/// The lookup is asked the name itself first, then each candidate in order,
/// and nothing after the free one.
pub fn deduplicate_name<H: Host>(
    host: &mut H,
    table: usize,
    name: Option<&[u8]>,
) -> Option<Vec<u8>> {
    deduplicate(name, |lookup| match lookup {
        Lookup::Name(name) => host.exists(table, name),
        Lookup::Candidate(candidate) => host.exists(table, Some(candidate)),
    })
}
