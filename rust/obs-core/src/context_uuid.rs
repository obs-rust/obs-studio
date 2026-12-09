//! A context's entry in a UUID table (`libobs/obs-context-uuid.c.h`, #6394).
//!
//! Sources and canvases are found by UUID through a uthash table keyed on
//! `struct obs_context_data`'s `uuid` (link `hh_uuid`), one table per kind,
//! each guarded by its own mutex. Insertion remembers that mutex in the
//! context, then under it adds the context; a UUID already in the table (a
//! scene collection file edited by hand) is warned about and replaced by a
//! fresh one first. Removal takes the context out under the mutex it is
//! given, and does nothing for a NULL context, a context without a UUID or
//! no table.
//!
//! The table stays C-owned, as do the allocator, the UUID generator and the
//! log: [`UuidHost`] wraps the uthash operations, the mutex calls and the
//! field reads and writes; this module decides which calls are made, and in
//! which order.

/// The fields, table operations and locks the UUID pair uses.
pub trait UuidHost {
    type Context: Copy;
    type Mutex: Copy;
    /// The address of a table's head (a `struct obs_context_data *`).
    type Table: Copy;

    /// `context->mutex = mutex`.
    fn set_mutex(&mut self, context: Self::Context, mutex: Self::Mutex);
    fn lock(&mut self, mutex: Self::Mutex);
    fn unlock(&mut self, mutex: Self::Mutex);
    /// `context->uuid != NULL`.
    fn has_uuid(&mut self, context: Self::Context) -> bool;
    /// `HASH_FIND_UUID` of `context->uuid` finds an entry.
    fn taken(&mut self, table: Self::Table, context: Self::Context) -> bool;
    /// The duplicate-UUID warning, naming `context->uuid`.
    fn warn_duplicate(&mut self, context: Self::Context);
    /// `bfree(context->uuid)`, then `context->uuid = os_generate_uuid()`.
    fn regenerate(&mut self, context: Self::Context);
    /// `HASH_ADD_UUID` of `context`.
    fn add(&mut self, table: Self::Table, context: Self::Context);
    /// `HASH_DELETE` of `context` (link `hh_uuid`).
    fn delete(&mut self, table: Self::Table, context: Self::Context);
}

/// `obs_context_data_insert_uuid`: remember `mutex`, then under it add
/// `context` to `table`, with a fresh UUID when its own is taken.
pub fn insert<H: UuidHost>(host: &mut H, context: H::Context, mutex: H::Mutex, table: H::Table) {
    host.set_mutex(context, mutex);

    host.lock(mutex);
    // A duplicate only comes from a hand-edited scene collection file. A
    // generated UUID is not checked again, as in the C.
    if host.taken(table, context) {
        host.warn_duplicate(context);
        host.regenerate(context);
    }
    host.add(table, context);
    host.unlock(mutex);
}

/// `obs_context_data_remove_uuid`: under `mutex`, take `context` out of
/// `table`; nothing for no context, a context without a UUID, or no table.
pub fn remove<H: UuidHost>(
    host: &mut H,
    context: Option<H::Context>,
    mutex: Option<H::Mutex>,
    table: Option<H::Table>,
) {
    let Some(context) = context else {
        return;
    };
    if !host.has_uuid(context) {
        return;
    }
    let Some(table) = table else {
        return;
    };
    // The C locks a NULL mutex here (no caller passes one); this leaves the
    // table alone.
    let Some(mutex) = mutex else {
        return;
    };

    host.lock(mutex);
    host.delete(table, context);
    host.unlock(mutex);
}
