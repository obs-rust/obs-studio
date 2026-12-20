//! Tick callback registration and per-frame dispatch over the C-owned array
//! and recursive draw lock.
//!
//! New registrations occupy index zero. The graphics thread dispatches from
//! the end, so ordinary callbacks run oldest first. Removal erases just the
//! first stored pair (the newest duplicate). The same recursive lock covers
//! each registration operation and the entire C dispatch; callbacks may
//! reenter registration.
//!
//! Dispatch walks the array as the pass began: it reads the live length once,
//! copies those rows, walks the copy in reverse, and runs each row only if its
//! `(tick, param)` pair is still registered when its turn comes. One added
//! during the pass first runs in the next frame; one removed before its turn
//! does not run (#6898). Dispatch itself takes no lock: its caller
//! (`tick_sources()`) already holds the recursive `draw_callbacks_mutex`.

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

/// Storage operations, performed only while the existing draw lock is held.
pub trait Registry {
    /// Callback identity includes both function and parameter.
    type Entry: Copy + Eq;
    fn lock(&mut self);
    fn unlock(&mut self);
    fn len(&self) -> usize;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    fn get(&self, index: usize) -> Self::Entry;
    fn insert(&mut self, index: usize, entry: Self::Entry);
    fn erase(&mut self, index: usize);
}

/// Add without deduplicating, while holding the existing C recursive mutex.
pub fn add<R: Registry>(registry: &mut R, entry: R::Entry) {
    registry.lock();
    registry.insert(0, entry);
    registry.unlock();
}

/// Remove the first stored matching pair; missing entries are harmless.
pub fn remove<R: Registry>(registry: &mut R, entry: R::Entry) {
    registry.lock();
    for index in 0..registry.len() {
        if registry.get(index) == entry {
            registry.erase(index);
            break;
        }
    }
    registry.unlock();
}

/// Dispatch one graphics-frame pass over a snapshot of the live callbacks.
///
/// Reads the length once, copies that many rows, and walks the copy from the
/// last index down. Before each call the entry is looked up in the live
/// registry by `(function, parameter)` equality; a missing entry is skipped.
/// The caller holds the recursive draw lock; this function never locks, so a
/// callback may reenter registration on the same thread.
pub fn dispatch<R: Registry>(registry: &R, mut call: impl FnMut(R::Entry)) {
    let num = registry.len();
    let mut snapshot = Vec::with_capacity(num);
    for index in 0..num {
        snapshot.push(registry.get(index));
    }

    for index in (0..snapshot.len()).rev() {
        let Some(entry) = snapshot.get(index).copied() else {
            continue;
        };
        let still_registered = (0..registry.len()).any(|live| registry.get(live) == entry);
        if still_registered {
            call(entry);
        }
    }
}
