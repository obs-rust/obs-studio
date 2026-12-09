//! A context's place on the core's object lists
//! (`libobs/obs-context-list.c.h`, #6387).
//!
//! Encoders, outputs and services sit on intrusive, doubly linked lists owned
//! by the core: each `struct obs_context_data` holds `next` and `prev_next`
//! (the address of the pointer that points at it: the list head or the
//! previous entry's `next`), and the list mutex it was inserted under.
//! Insertion is at the head; removal fixes the neighbours and clears
//! `prev_next`, so a second removal does nothing; waiting takes and drops the
//! list mutex so a walker that holds it finishes first. `next` and `mutex`
//! keep their values after removal, as the C leaves them.
//!
//! The list itself stays C-owned: [`ListHost`] reads and writes the three
//! fields and the slots, and locks the mutex.

/// The fields and locks the list operations use. A slot is the address of a
/// `struct obs_context_data *`: a list head or an entry's `next`.
pub trait ListHost {
    type Context: Copy;
    type Mutex: Copy;
    type Slot: Copy;

    fn mutex(&mut self, context: Self::Context) -> Option<Self::Mutex>;
    fn set_mutex(&mut self, context: Self::Context, mutex: Self::Mutex);
    fn lock(&mut self, mutex: Self::Mutex);
    fn unlock(&mut self, mutex: Self::Mutex);
    fn prev_next(&mut self, context: Self::Context) -> Option<Self::Slot>;
    fn set_prev_next(&mut self, context: Self::Context, slot: Option<Self::Slot>);
    fn set_next(&mut self, context: Self::Context, next: Option<Self::Context>);
    /// The slot `&context->next`.
    fn next_slot(&mut self, context: Self::Context) -> Self::Slot;
    fn read(&mut self, slot: Self::Slot) -> Option<Self::Context>;
    fn write(&mut self, slot: Self::Slot, context: Option<Self::Context>);
}

/// `obs_context_data_insert`: remember `mutex`, then under it link `context`
/// at the head `first`.
pub fn insert<H: ListHost>(host: &mut H, context: H::Context, mutex: H::Mutex, first: H::Slot) {
    host.set_mutex(context, mutex);

    host.lock(mutex);
    host.set_prev_next(context, Some(first));
    let next = host.read(first);
    host.set_next(context, next);
    host.write(first, Some(context));
    if let Some(next) = next {
        let slot = host.next_slot(context);
        host.set_prev_next(next, Some(slot));
    }
    host.unlock(mutex);
}

/// `obs_context_data_remove`: unlink `context` under its mutex; nothing for
/// an unlinked one.
pub fn remove<H: ListHost>(host: &mut H, context: H::Context) {
    let Some(_) = host.prev_next(context) else {
        return;
    };
    // An entry inserted under no mutex cannot be linked: insert stores the
    // mutex before it links.
    let Some(mutex) = host.mutex(context) else {
        return;
    };

    host.lock(mutex);
    // Read again under the lock, as the C does. A concurrent removal that
    // cleared it in between (no caller does that) would make the C write
    // through NULL; here it leaves the list alone.
    let Some(prev_next) = host.prev_next(context) else {
        host.unlock(mutex);
        return;
    };
    let next_slot = host.next_slot(context);
    let next = host.read(next_slot);
    host.write(prev_next, next);
    if let Some(next) = next {
        host.set_prev_next(next, Some(prev_next));
    }
    host.set_prev_next(context, None);
    host.unlock(mutex);
}

/// `obs_context_wait`: take and drop the list mutex, at once when the
/// context never got into a list.
pub fn wait<H: ListHost>(host: &mut H, context: H::Context) {
    let Some(mutex) = host.mutex(context) else {
        return;
    };
    host.lock(mutex);
    host.unlock(mutex);
}
