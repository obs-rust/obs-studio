//! Safe core of `libobs/obs-registry-by-name.c.h`: the public name lookup
//! shared by `obs_get_output_by_name()`, `obs_get_encoder_by_name()` and
//! `obs_get_service_by_name()`.
use core::ffi::CStr;

/// One registry kind's context list as the name lookup sees it: its list
/// mutex, list head, optional uthash table on the head, per-entry privacy
/// flag, name, `next` link and safe reference acquisition.
pub trait NameRegistry {
    /// A `struct obs_context_data *` handle of the kind, passed by identity.
    type Entry: Copy;

    /// Locks this kind's list mutex.
    fn lock(&mut self);

    /// Unlocks this kind's list mutex.
    fn unlock(&mut self);

    /// Reads the list head (`obs->data.first_*`), under the lock.
    fn first(&mut self) -> Option<Self::Entry>;

    /// Returns whether the head entry has an active uthash table
    /// (`first->hh.tbl != NULL`), under the lock.
    fn has_hash_table(&mut self, first: Self::Entry) -> bool;

    /// Looks up `name` in the head's uthash table (`HASH_FIND_STR`), under the
    /// lock.
    fn hash_find(&mut self, first: Self::Entry, name: &CStr) -> Option<Self::Entry>;

    /// Returns `entry->private`, under the lock.
    fn is_private(&mut self, entry: Self::Entry) -> bool;

    /// Reads `entry->name` as a NUL-terminated C string, under the lock.
    fn entry_name(&mut self, entry: Self::Entry) -> Option<&CStr>;

    /// Reads `entry->next`, under the lock.
    fn next(&mut self, entry: Self::Entry) -> Option<Self::Entry>;

    /// Acquires a reference on `entry` via the kind's `obs_*_get_ref`, under
    /// the lock.
    fn addref_safe(&mut self, entry: Self::Entry);
}

/// Looks up a public entry by exact case-sensitive `name` under the registry's
/// lock, matching `get_context_by_name()` in `libobs/obs-context-name-lookup.h`.
pub fn get_context_by_name<R: NameRegistry>(
    _registry: &mut R,
    _name: Option<&CStr>,
) -> Option<R::Entry> {
    todo!("implement registry name lookup")
}
