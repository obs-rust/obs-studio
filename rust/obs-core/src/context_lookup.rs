//! `get_context_by_uuid()`, `obs_source_addref_safe_()`,
//! `obs_canvas_addref_safe_()`, `obs_get_source_by_name()`,
//! `obs_get_source_by_uuid()`, `obs_get_canvas_by_name()`,
//! `obs_get_canvas_by_uuid()`, `obs_canvas_get_source_by_name()` and
//! `obs_get_transition_by_name()`, from `libobs/obs-context-lookup.c.h`: the
//! lookups that hand a context out with one reference taken on a hit.
//!
//! Six of the seven are one table, one lock and one reference. The two UUID
//! tables (`obs->data.sources`, `obs->data.canvases`) are uthash tables keyed
//! on the context's UUID under `sources_mutex` and `canvases_mutex`; the three
//! name tables (`public_sources` and `named_canvases` under `sources_mutex`
//! and `canvases_mutex`, a canvas's own `sources` under its own mutex) are
//! looked up by [`crate::registry_by_name::get_context_by_name`], the walk
//! they share with the output, encoder and service getters. A name lookup
//! takes a source's name in `public_sources` first and falls back to the main
//! canvas's scenes, for backwards compatibility with callers that only ever
//! knew the main canvas's list.
//!
//! The UUID rule is the one the C gained after a short key made `HASH_FIND`
//! read up to 35 bytes past its terminator: a key is hashed and compared only
//! when it is exactly [`UUID_STR_LENGTH`] bytes. [`uuid_key`] measures the
//! bytes up to the terminator and refuses anything else, so a shorter key is
//! neither hashed nor compared, and a 32-byte key that happens to be a prefix
//! of a stored UUID can no longer match on those bytes.
//!
//! A NULL UUID, a NULL name and a NULL canvas are refused before the first
//! table read. The C compares a NULL name with `strcmp` and takes the address
//! of a NULL canvas's mutex, both undefined, so no caller can observe the
//! difference: what it gets is the NULL an empty table would have given.
//!
//! `obs_get_transition_by_name()` is the odd one: transitions are private, so
//! they are not in the name table at all. It walks the UUID table's own chain
//! (`source->context.hh_uuid.next`) under `sources_mutex`, matches
//! `info.type == OBS_SOURCE_TYPE_TRANSITION` and the name byte for byte, and
//! assigns the result of the addref back to `source`.
//!
//! Every lookup returns the addref's answer: a context still listed after its
//! last reference is gone is being destroyed, and it reads as not found. The
//! UUID and name lookups used to return it whether or not its reference could
//! be taken, handing the caller a dying context without a reference (#6486).
//!
//! [`Host`] and [`TransitionList`] are the seams: the table, its lock, the
//! UUID lookup, the reference helper and the fields read stay C, and this
//! module decides which call is made, on which table, and in which order.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

use crate::registry_by_name::{NameRegistry, get_context_by_name};
use core::ffi::CStr;

/// `UUID_STR_LENGTH` (`libobs/util/platform.h`): the length of every UUID a
/// context carries, and the byte count `HASH_FIND_UUID` hashes and compares.
pub const UUID_STR_LENGTH: usize = 36;

/// A UUID table: one of the core's hash tables, the mutex that guards it and
/// the reference helper its kind takes.
pub trait UuidTable {
    /// A `struct obs_context_data *`: a source's or a canvas's first member,
    /// so the context's address is the handle's.
    type Context: Copy;

    /// `pthread_mutex_lock()` on the table's mutex.
    fn lock(&mut self);
    /// `pthread_mutex_unlock()` on the table's mutex.
    fn unlock(&mut self);
    /// `HASH_FIND_UUID()`: the context keyed on `uuid`, which is always
    /// exactly [`UUID_STR_LENGTH`] bytes.
    fn find_uuid(&mut self, uuid: &[u8; UUID_STR_LENGTH]) -> Option<Self::Context>;
    /// `obs_source_addref_safe_()` or `obs_canvas_addref_safe_()`: one more
    /// strong reference, or `None` for a context that is being destroyed.
    fn addref_safe(&mut self, context: Self::Context) -> Option<Self::Context>;
}

/// The core's source list as `obs_get_transition_by_name()` reads it.
pub trait TransitionList {
    /// A `struct obs_source *`.
    type Source: Copy;

    /// `pthread_mutex_lock(&obs->data.sources_mutex)`.
    fn lock(&mut self);
    /// `pthread_mutex_unlock(&obs->data.sources_mutex)`.
    fn unlock(&mut self);
    /// `obs->data.sources`: the head of the UUID table.
    fn first(&mut self) -> Option<Self::Source>;
    /// `source->info.type == OBS_SOURCE_TYPE_TRANSITION`.
    fn is_transition(&mut self, source: Self::Source) -> bool;
    /// `source->context.name`.
    fn source_name(&mut self, source: Self::Source) -> Option<&CStr>;
    /// `(void *)source->context.hh_uuid.next`: the walk follows the UUID
    /// table's chain, not the name list's `next`.
    fn next(&mut self, source: Self::Source) -> Option<Self::Source>;
    /// `obs_source_addref_safe_()`: one more strong reference, or `None` for a
    /// source that is being destroyed, which the C assigns back over `source`.
    fn addref_safe(&mut self, source: Self::Source) -> Option<Self::Source>;
}

/// The fixed-size key a UUID table is keyed on: the bytes before the
/// terminator, when there are exactly [`UUID_STR_LENGTH`] of them.
///
/// [`CStr::to_bytes`] stops at the terminator, so a shorter string is measured
/// without reading past it, and only a key of the table's own length is ever
/// hashed or compared: `HASH_FIND` reads its key at that length whatever the
/// caller passed, which is the over-read this refuses to set up.
pub fn uuid_key(uuid: Option<&CStr>) -> Option<&[u8; UUID_STR_LENGTH]> {
    <&[u8; UUID_STR_LENGTH]>::try_from(uuid?.to_bytes()).ok()
}

/// `get_context_by_uuid()`: the context `uuid` keys in `table`, with one
/// reference taken on a hit, under the table's mutex; `None` for a context
/// that is being destroyed. The one UUID lookup `obs_get_source_by_uuid()` and
/// `obs_get_canvas_by_uuid()` share.
pub fn context_by_uuid<T: UuidTable>(table: &mut T, uuid: Option<&CStr>) -> Option<T::Context> {
    let key = uuid_key(uuid)?;

    table.lock();

    let found = table.find_uuid(key);
    let referenced = found.and_then(|context| table.addref_safe(context));

    table.unlock();
    referenced
}

/// `obs_get_source_by_uuid()`: the source with `uuid`, with one reference
/// taken on a hit.
pub fn source_by_uuid<T: UuidTable>(sources: &mut T, uuid: Option<&CStr>) -> Option<T::Context> {
    context_by_uuid(sources, uuid)
}

/// `obs_get_canvas_by_uuid()`: the canvas with `uuid`, with one reference
/// taken on a hit.
pub fn canvas_by_uuid<T: UuidTable>(canvases: &mut T, uuid: Option<&CStr>) -> Option<T::Context> {
    context_by_uuid(canvases, uuid)
}

/// `obs_get_source_by_name()`: the public source with `name`, else the main
/// canvas's, with one reference taken on a hit.
///
/// The fallback is the C's backwards compatibility: a caller that only knows
/// the main canvas's scene list still finds its scenes by name. The second
/// lookup's result is returned as it is, so a source found there is the one
/// whose reference was taken.
pub fn source_by_name<R: NameRegistry>(
    public_sources: &mut R,
    main_canvas_sources: &mut R,
    name: Option<&CStr>,
) -> Option<R::Entry> {
    let name = name?;

    match get_context_by_name(public_sources, Some(name)) {
        Some(found) => Some(found),
        None => get_context_by_name(main_canvas_sources, Some(name)),
    }
}

/// `obs_get_canvas_by_name()`: the named canvas `name`, with one reference
/// taken on a hit.
pub fn canvas_by_name<R: NameRegistry>(
    named_canvases: &mut R,
    name: Option<&CStr>,
) -> Option<R::Entry> {
    get_context_by_name(named_canvases, Some(name?))
}

/// `obs_canvas_get_source_by_name()`: the source `name` on `canvas`, with one
/// reference taken on a hit.
pub fn canvas_source_by_name<R: NameRegistry>(
    canvas_sources: &mut R,
    name: Option<&CStr>,
) -> Option<R::Entry> {
    get_context_by_name(canvas_sources, Some(name?))
}

/// `obs_get_transition_by_name()`: the transition called `name`, with one
/// reference taken on a hit and NULL for a transition that is being destroyed.
///
/// Transitions are private, so the name tables never hold them: the walk is
/// the UUID table's chain, filtered on the source type and then on the name.
pub fn transition_by_name<T: TransitionList>(
    sources: &mut T,
    name: Option<&CStr>,
) -> Option<T::Source> {
    let name = name?;

    sources.lock();

    let mut current = sources.first();
    let mut found = None;
    while let Some(source) = current {
        if sources.is_transition(source) && sources.source_name(source) == Some(name) {
            found = sources.addref_safe(source);
            break;
        }

        current = sources.next(source);
    }

    sources.unlock();
    found
}
