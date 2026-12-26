//! A context's rename (`libobs/obs-context-setname.c.h`, #6402).
//!
//! Renaming a source, canvas or encoder replaces its context's name under
//! the context's own rename-cache mutex. The old name is not freed but kept
//! in the context's rename cache, because callers may still hold it. A
//! context that is found by name (public sources, named canvases, a
//! canvas's own sources) is renamed in its table: under the table's mutex,
//! then the rename-cache mutex, it is taken out of the table, renamed, and
//! put back; a requested name already in the table is replaced by a unique one,
//! and warned about. A NULL requested name is never deduplicated: it
//! takes the next unnamed name, as an empty one does.
//!
//! A rename hands out the old and the new name, both read under the
//! rename-cache mutex: the context's name read before or after the rename can
//! be another thread's (#7748).
//!
//! Intentional difference: the C warns with both mutexes held. The log handler
//! is code of another module, which may ask for the same table on another thread
//! and wait for it, so here the warning comes after the unlock (#7702).
//!
//! The table stays C-owned, as do the allocator, the unnamed and unique-name
//! rules and the log: [`RenameHost`] wraps the uthash operations, the mutex
//! calls and the field reads and writes; this module decides which calls
//! are made, and in which order.

/// The fields, table operations and locks the rename pair uses.
pub trait RenameHost {
    type Context: Copy;
    type Mutex: Copy;
    /// The address of a table's head (a `struct obs_context_data *`).
    type Table: Copy;
    /// The requested name, as the caller passed it (never NULL here).
    type Requested: Copy;
    /// A new `bmalloc`'d name.
    type Name: Copy;

    /// `context->mutex`: the mutex of the table the context is in, `None`
    /// when it was never set.
    fn table_mutex(&mut self, context: Self::Context) -> Option<Self::Mutex>;
    /// `&context->rename_cache_mutex`.
    fn rename_mutex(&mut self, context: Self::Context) -> Self::Mutex;
    fn lock(&mut self, mutex: Self::Mutex);
    fn unlock(&mut self, mutex: Self::Mutex);
    /// `HASH_DEL` of `context` (link `hh`).
    fn delete(&mut self, table: Self::Table, context: Self::Context);
    /// `context->name`, `None` for NULL.
    fn name(&mut self, context: Self::Context) -> Option<Self::Name>;
    /// `da_push_back(context->rename_cache, &context->name)`.
    fn cache_name(&mut self, context: Self::Context);
    /// `obs_context_deduplicate_name(*table, name)`: `None` when the name is
    /// free.
    fn deduplicate(&mut self, table: Self::Table, name: Self::Requested) -> Option<Self::Name>;
    /// The duplicate-name warning, naming `name` and `new_name`.
    fn warn_duplicate(&mut self, name: Self::Requested, new_name: Self::Name);
    /// `context->name = new_name`, taking it.
    fn assign(&mut self, context: Self::Context, new_name: Self::Name);
    /// `context->name = dup_name(name, context->private)`.
    fn assign_dup(&mut self, context: Self::Context, name: Option<Self::Requested>);
    /// `HASH_ADD_STR` of `context`.
    fn add(&mut self, table: Self::Table, context: Self::Context);
}

/// The old and the new name of one rename. Both stay valid until the context
/// is freed: a replaced name stays in the rename cache.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Names<N> {
    pub previous: Option<N>,
    pub new: Option<N>,
}

/// A requested name that was taken, and the one the context got instead. A later
/// rename keeps that one until the context is freed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use = "warn about it after the unlock"]
pub struct Duplicate<R, N> {
    pub requested: R,
    pub unique: N,
}

/// The warning a rename in a locked table leaves to its caller, if any.
pub type RenameWarning<H> =
    Option<Duplicate<<H as RenameHost>::Requested, <H as RenameHost>::Name>>;

/// `obs_context_data_setname`: under the rename-cache mutex, keep the old
/// name in the rename cache and take a copy of `name`.
pub fn setname<H: RenameHost>(
    host: &mut H,
    context: H::Context,
    name: Option<H::Requested>,
) -> Names<H::Name> {
    let rename_mutex = host.rename_mutex(context);

    host.lock(rename_mutex);
    let previous = host.name(context);
    if previous.is_some() {
        host.cache_name(context);
    }
    host.assign_dup(context, name);
    let new = host.name(context);
    host.unlock(rename_mutex);
    Names { previous, new }
}

/// What [`setname_ht`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Renamed<N> {
    /// Renamed in its table.
    Renamed(Names<N>),
    /// The context has no table mutex (it was never put in a table): the
    /// caller broke the contract, nothing was touched.
    Broken,
}

/// `obs_context_data_setname_ht`: under the table's mutex, then the
/// rename-cache mutex, take `context` out of `table`, rename it (made
/// unique when the requested name is taken) and add it again.
pub fn setname_ht<H: RenameHost>(
    host: &mut H,
    context: H::Context,
    name: Option<H::Requested>,
    table: H::Table,
) -> Renamed<H::Name> {
    let Some(table_mutex) = host.table_mutex(context) else {
        return Renamed::Broken;
    };

    host.lock(table_mutex);
    let (names, duplicate) = setname_in_locked_table(host, context, name, table);
    host.unlock(table_mutex);
    if let Some(Duplicate { requested, unique }) = duplicate {
        host.warn_duplicate(requested, unique);
    }
    Renamed::Renamed(names)
}

/// The rename inside [`setname_ht`], for a caller that holds the lock of
/// `table` itself.
pub fn setname_in_locked_table<H: RenameHost>(
    host: &mut H,
    context: H::Context,
    name: Option<H::Requested>,
    table: H::Table,
) -> (Names<H::Name>, RenameWarning<H>) {
    let rename_mutex = host.rename_mutex(context);
    host.lock(rename_mutex);

    host.delete(table, context);
    let previous = host.name(context);
    if previous.is_some() {
        host.cache_name(context);
    }

    // A NULL name takes the unnamed name, as an empty one does, without
    // asking whether it is taken.
    let duplicate = name.and_then(|requested| {
        host.deduplicate(table, requested)
            .map(|unique| Duplicate { requested, unique })
    });
    match duplicate {
        Some(Duplicate { unique, .. }) => host.assign(context, unique),
        None => host.assign_dup(context, name),
    }

    host.add(table, context);
    let new = host.name(context);

    host.unlock(rename_mutex);
    (Names { previous, new }, duplicate)
}
