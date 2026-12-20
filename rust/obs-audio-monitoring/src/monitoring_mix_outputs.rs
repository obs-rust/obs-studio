//! Output registry of the low-latency monitoring mix
//! (`libobs/audio-monitoring/monitoring-mix-outputs.c.h`, #7364).
//!
//! Every monitoring backend and raw-audio output connects a callback that
//! the mix hands each mixed block to. Connect and disconnect take a mutex
//! and publish one of two snapshots; dispatch walks the active snapshot with
//! no lock and no allocation, so a hardware audio callback can drive it.
//! A publish waits until no dispatch can still read the snapshot it is about
//! to overwrite next time.

use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

/// Entries a snapshot holds; registrations past it stay registered but are
/// not dispatched until earlier ones disconnect (the C's
/// `mmix_outputs_max_snapshot_entries`).
pub const MAX_SNAPSHOT_ENTRIES: usize = 256;

struct Snapshot<T> {
    entries: [T; MAX_SNAPSHOT_ENTRIES],
    count: usize,
}

/// A deduplicating list with a lock-free double-buffered read side.
pub struct SnapshotRegistry<T: Copy> {
    entries: Mutex<Vec<T>>,
    snapshots: [UnsafeCell<Snapshot<T>>; 2],
    active: AtomicUsize,
    readers: AtomicUsize,
}

// SAFETY: the snapshots are written only by the mutex holder, into the
// inactive one, and only after every reader of it has left (`publish`);
// readers only read the active one.
unsafe impl<T: Copy + Send> Send for SnapshotRegistry<T> {}
// SAFETY: as above.
unsafe impl<T: Copy + Send> Sync for SnapshotRegistry<T> {}

impl<T: Copy + PartialEq> SnapshotRegistry<T> {
    /// An empty registry; `empty` fills the unused snapshot slots.
    #[must_use]
    pub fn new(empty: T) -> Self {
        let snapshot = || {
            UnsafeCell::new(Snapshot {
                entries: [empty; MAX_SNAPSHOT_ENTRIES],
                count: 0,
            })
        };
        Self {
            entries: Mutex::new(Vec::new()),
            snapshots: [snapshot(), snapshot()],
            active: AtomicUsize::new(0),
            readers: AtomicUsize::new(0),
        }
    }

    /// Appends `entry` unless an equal one is registered. Either way the
    /// entry is registered afterwards.
    pub fn connect(&self, entry: T) {
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        if entries.contains(&entry) {
            return;
        }
        entries.push(entry);
        self.publish(&entries);
    }

    /// Removes the first entry equal to `entry`; no-op when none is.
    pub fn disconnect(&self, entry: &T) {
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(index) = entries.iter().position(|e| e == entry) {
            entries.remove(index);
            self.publish(&entries);
        }
    }

    /// Calls `f` for every entry of the active snapshot, in connect order.
    /// Takes no lock; must not connect or disconnect from inside `f` (the
    /// publish would wait for this very reader).
    pub fn for_each(&self, mut f: impl FnMut(&T)) {
        self.readers.fetch_add(1, Ordering::SeqCst);
        let index = self.active.load(Ordering::SeqCst);
        // SAFETY: a writer only writes the inactive snapshot, and only after
        // the readers count it observed reached zero; this reader counted
        // itself before loading `active`.
        let snapshot = unsafe { &*self.snapshots[index].get() };
        for entry in &snapshot.entries[..snapshot.count] {
            f(entry);
        }
        self.readers.fetch_sub(1, Ordering::SeqCst);
    }

    /// Called with `entries` locked.
    fn publish(&self, entries: &[T]) {
        let next = self.active.load(Ordering::SeqCst) ^ 1;
        let count = entries.len().min(MAX_SNAPSHOT_ENTRIES);
        // SAFETY: the mutex serializes writers; `next` is inactive and the
        // previous publish waited out every reader that could still see it.
        let snapshot = unsafe { &mut *self.snapshots[next].get() };
        snapshot.entries[..count].copy_from_slice(&entries[..count]);
        snapshot.count = count;
        self.active.store(next, Ordering::SeqCst);
        self.wait_readers_quiescent();
    }

    fn wait_readers_quiescent(&self) {
        while self.readers.load(Ordering::SeqCst) > 0 {
            std::thread::yield_now();
        }
    }
}

impl<T: Copy> Drop for SnapshotRegistry<T> {
    fn drop(&mut self) {
        // `&mut self` already rules out a running reader.
        debug_assert_eq!(self.readers.load(Ordering::SeqCst), 0);
    }
}
