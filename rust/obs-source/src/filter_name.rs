//! Safe core of `libobs/obs-source-filter-name.c.h`: `get_new_filter_name()`
//! and `filter_compatible()`, the free name and the compatibility check of a
//! filter copy (`obs_source_copy_filters()`,
//! `obs_source_copy_single_filter()`, `obs_source_duplicate_filters()`) and
//! of `obs_source_filter_add()`. Both are declared in `obs-internal.h`
//! without `EXPORT`.
//!
//! [`new_filter_name`]: the caller's name is tried first (a NULL or empty
//! name is tried as NULL, as `dstr_copy()` leaves it), then
//! `"<name> N"` with N from [`crate::source_duplicate::filter_number`] of
//! the count of names found taken so far, asking
//! `obs_source_get_filter_by_name()` each time and releasing every filter
//! it returns. The caller's name is read again for every retry, as the C's
//! `dstr_printf()` reads it; a NULL name prints as `(null)`, as the C
//! library prints a NULL `%s`. The last name tried is returned as a new
//! libobs allocation the caller frees with `bfree()`, or `None` (NULL) when
//! the first try was NULL and found nothing.
//!
//! [`filter_compatible`]: `info.output_flags` of the source, then of the
//! filter, through [`crate::source_filter_chain::compatible`].
//!
//! The lookup, the release, the field reads and the allocation stay C (and
//! bmem), reached through [`NewName`] and [`OutputFlags`] one access at a
//! time. The C builds each try in one `dstr` it grows in place; the core
//! builds each try on its own and allocates the returned copy once, after
//! the last lookup, so the caller gets the same bytes from the same
//! allocator.
//!
//! No intentional differences from C.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

use std::ffi::{CStr, CString};

/// What `get_new_filter_name(dst, name)` asks of libobs, in the order it
/// asks. The destination and the name pointer are the host's.
pub trait NewName {
    /// A filter `obs_source_get_filter_by_name()` returned, with a reference.
    type Filter;
    /// The returned name, a libobs allocation.
    type Name;
    /// The caller's `name`, read now: `None` for NULL.
    fn name(&mut self) -> Option<CString>;
    /// `obs_source_get_filter_by_name(dst, candidate)`, `None` for NULL.
    fn lookup(&mut self, candidate: Option<&CStr>) -> Option<Self::Filter>;
    /// `obs_source_release(filter)`.
    fn release(&mut self, filter: Self::Filter);
    /// A new libobs allocation (`bmalloc`) holding `name` and its NUL.
    fn alloc(&mut self, name: &CStr) -> Self::Name;
}

/// What `filter_compatible(source, filter)` reads.
pub trait OutputFlags {
    /// A source handle.
    type Source: Copy;
    /// `source->info.output_flags`, read now.
    fn output_flags(&self, source: Self::Source) -> u32;
}

/// What a NULL `%s` prints as: glibc, the macOS libc and the MSVC CRT
/// all print `(null)`.
const NULL_TEXT: &[u8] = b"(null)";

/// `"%s %d"` of `name` and `number`.
fn numbered(name: Option<&CStr>, number: i32) -> CString {
    let mut text = name.map_or(NULL_TEXT, CStr::to_bytes).to_vec();
    text.push(b' ');
    text.extend_from_slice(number.to_string().as_bytes());
    // The name is a C string and the number is digits: no NUL inside.
    CString::new(text).unwrap_or_default()
}

/// `get_new_filter_name()`.
pub fn new_filter_name<H: NewName>(host: &mut H) -> Option<H::Name> {
    // dstr_copy(): NULL and "" leave the string NULL.
    let mut candidate = host.name().filter(|name| !name.is_empty());
    let mut inc: i32 = 0;
    while let Some(existing) = host.lookup(candidate.as_deref()) {
        host.release(existing);
        // ++inc; an int would overflow only after INT_MAX lookups.
        inc = inc.saturating_add(1);
        let name = host.name();
        candidate = Some(numbered(
            name.as_deref(),
            crate::source_duplicate::filter_number(inc),
        ));
    }
    candidate.map(|name| host.alloc(&name))
}

/// `filter_compatible(source, filter)`.
pub fn filter_compatible<H: OutputFlags>(host: &H, source: H::Source, filter: H::Source) -> bool {
    let source_flags = host.output_flags(source);
    let filter_flags = host.output_flags(filter);
    crate::source_filter_chain::compatible(source_flags, filter_flags)
}
