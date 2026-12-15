//! Safe core of `libobs/obs-registry-by-name.c.h`: the public name lookup
//! shared by `obs_get_output_by_name()`, `obs_get_encoder_by_name()` and
//! `obs_get_service_by_name()`.
//!
//! Under the kind's list mutex (`outputs_mutex`, `encoders_mutex` or
//! `services_mutex`), the list head (`first_*`) is read. If the head carries
//! an active uthash table (`first->hh.tbl != NULL`), the name is looked up via
//! `HASH_FIND_STR`; otherwise the list is walked from its head along each
//! `next`, skipping private entries (`entry->private`) and stopping at the
//! first public entry whose `name` matches byte-for-byte (`strcmp`). When a
//! match is found, the kind's `obs_*_get_ref` (`obs_*_addref_safe_`) is called
//! under the lock. Last, the mutex is unlocked and its answer is returned: the
//! matched handle with one more reference, or `None` for a miss and for an
//! entry still listed after its last reference is gone, whose destroy is
//! running. That entry used to be handed out without a reference (#6486).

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
    /// the lock: `entry` itself, or `None` when its last reference is already
    /// gone.
    fn addref_safe(&mut self, entry: Self::Entry) -> Option<Self::Entry>;
}

/// Looks up a public entry by exact case-sensitive `name` under the registry's
/// lock, matching `get_context_by_name()` in `libobs/obs-context-name-lookup.h`.
pub fn get_context_by_name<R: NameRegistry>(
    registry: &mut R,
    name: Option<&CStr>,
) -> Option<R::Entry> {
    registry.lock();

    let found = match registry.first() {
        Some(head) if registry.has_hash_table(head) => {
            name.and_then(|target| registry.hash_find(head, target))
        }
        mut current => {
            let mut matched = None;
            while let Some(entry) = current {
                if !registry.is_private(entry)
                    && let Some(target) = name
                    && registry.entry_name(entry) == Some(target)
                {
                    matched = Some(entry);
                    break;
                }
                current = registry.next(entry);
            }
            matched
        }
    };

    let referenced = found.and_then(|entry| registry.addref_safe(entry));

    registry.unlock();
    referenced
}
