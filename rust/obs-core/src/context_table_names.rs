//! A context's entry in a name table (`libobs/obs-context-table-names.c.h`,
//! #6398).
//!
//! Public sources, named canvases and each canvas's own sources are found by
//! name through a uthash table keyed on `struct obs_context_data`'s `name`
//! (link `hh`), each table guarded by its own mutex. Insertion remembers that
//! mutex in the context, then under it adds the context; a name already in
//! the table is replaced by a unique one first, and warned about. Removal
//! takes the context out under the mutex it is given, and does nothing for a
//! NULL context or one that was never added (an object that failed to
//! initialize).
//!
//! Intentional difference: the C warns with the table's mutex held. The log
//! handler is code of another module, which may ask for the same table on
//! another thread and wait for it, so here the warning comes after the unlock
//! (#7702).
//!
//! The table stays C-owned, as do the allocator, the unique-name rule and
//! the log: [`NameHost`] wraps the uthash operations, the mutex calls and
//! the field reads and writes; this module decides which calls are made, and
//! in which order.

/// The fields, table operations and locks the name pair uses.
pub trait NameHost {
    type Context: Copy;
    type Mutex: Copy;
    /// The address of a table's head (a `struct obs_context_data *`).
    type Table: Copy;
    /// A new `bmalloc`'d name.
    type Name: Copy;

    /// `context->mutex = mutex`.
    fn set_mutex(&mut self, context: Self::Context, mutex: Self::Mutex);
    fn lock(&mut self, mutex: Self::Mutex);
    fn unlock(&mut self, mutex: Self::Mutex);
    /// `obs_context_deduplicate_name(*table, context->name)`: `None` when the
    /// name is free.
    fn deduplicate(&mut self, table: Self::Table, context: Self::Context) -> Option<Self::Name>;
    /// The duplicate-name warning, then `bfree()` of the name that was taken.
    fn warn_duplicate(&mut self, duplicate: Duplicate<Self::Name>);
    /// `context->name = new_name`, returning the old one.
    fn replace(&mut self, context: Self::Context, new_name: Self::Name) -> Self::Name;
    /// `HASH_ADD_STR` of `context`.
    fn add(&mut self, table: Self::Table, context: Self::Context);
    /// `context->hh.tbl != NULL`.
    fn listed(&mut self, context: Self::Context) -> bool;
    /// `HASH_DELETE` of `context` (link `hh`).
    fn delete(&mut self, table: Self::Table, context: Self::Context);
}

/// A name that was taken, and the one the context got instead. A later rename
/// keeps that one until the context is freed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use = "warn about it after the unlock"]
pub struct Duplicate<N> {
    pub taken: N,
    pub unique: N,
}

/// `obs_context_data_insert_name`: remember `mutex`, then under it add
/// `context` to `table`, renamed when its name is taken.
pub fn insert<H: NameHost>(host: &mut H, context: H::Context, mutex: H::Mutex, table: H::Table) {
    host.set_mutex(context, mutex);

    host.lock(mutex);
    let duplicate = insert_in_locked_table(host, context, table);
    host.unlock(mutex);
    if let Some(duplicate) = duplicate {
        host.warn_duplicate(duplicate);
    }
}

/// The insert inside [`insert`], for a caller that holds the lock of `table`
/// itself.
pub fn insert_in_locked_table<H: NameHost>(
    host: &mut H,
    context: H::Context,
    table: H::Table,
) -> Option<Duplicate<H::Name>> {
    // The context is not created yet, so the old name does not go to the rename
    // cache.
    let duplicate = host.deduplicate(table, context).map(|unique| Duplicate {
        taken: host.replace(context, unique),
        unique,
    });
    host.add(table, context);
    duplicate
}

/// What [`remove`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Removed {
    /// Taken out of the table.
    Removed,
    /// Nothing to do: no context, or one never added.
    Nothing,
    /// A listed context with no table or no mutex: the caller broke the
    /// contract, the table is left alone.
    Broken,
}

/// `obs_context_data_remove_name`: under `mutex`, take `context` out of
/// `table`; nothing for no context or one that was never added.
pub fn remove<H: NameHost>(
    host: &mut H,
    context: Option<H::Context>,
    mutex: Option<H::Mutex>,
    table: Option<H::Table>,
) -> Removed {
    let Some(context) = context else {
        return Removed::Nothing;
    };
    if !host.listed(context) {
        return Removed::Nothing;
    }
    let (Some(table), Some(mutex)) = (table, mutex) else {
        return Removed::Broken;
    };

    host.lock(mutex);
    host.delete(table, context);
    host.unlock(mutex);
    Removed::Removed
}
