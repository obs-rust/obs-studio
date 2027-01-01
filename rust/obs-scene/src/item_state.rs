//! The Rust-owned state of a scene item (#7704, step 1): whether it was
//! removed, its active reference count and whether the user made it
//! visible.
//!
//! The values live here, behind `struct obs_scene_item.state`. The C fields
//! `removed`, `active_refs` and `user_visible` stay as a one-way mirror
//! (class M in `docs/rust-port/ownership-field-classes.md`), because
//! unchanged C tests read them on items libobs made. Every change writes the
//! state and then the mirror under one lock, so the mirror never shows a
//! different order of changes than the state. Reads never take the lock and
//! never read the mirror.
use core::ffi::c_long;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

/// Where a change is mirrored: the item's C fields.
pub trait Mirror {
    /// Store the C `removed` field.
    fn removed(&self, removed: bool);
    /// Store the C `active_refs` field.
    fn active_refs(&self, refs: c_long);
    /// Store the C `user_visible` field.
    fn user_visible(&self, visible: bool);
}

/// A scene item's removed flag, active reference count and user visibility.
#[derive(Debug)]
pub struct ItemState {
    /// Orders the changes, so the mirror sees them in the state's order.
    write: Mutex<()>,
    removed: AtomicBool,
    /// Holds a C `long`; arithmetic wraps at its width, as the C atomics do.
    active_refs: AtomicI64,
    user_visible: AtomicBool,
}

impl ItemState {
    /// The state of a new item: not removed, visible, one active reference,
    /// as `obs_scene_add_internal()` starts it. The mirror gets the same.
    pub fn new(mirror: &impl Mirror) -> Self {
        let state = Self {
            write: Mutex::new(()),
            removed: AtomicBool::new(false),
            active_refs: AtomicI64::new(1),
            user_visible: AtomicBool::new(true),
        };
        mirror.removed(false);
        mirror.user_visible(true);
        mirror.active_refs(1);
        state
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ()> {
        // The guarded data is `()`, so a panic while held leaves nothing
        // inconsistent.
        self.write
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    /// Whether the item was removed from its scene.
    pub fn removed(&self) -> bool {
        self.removed.load(Ordering::SeqCst)
    }

    /// Mark the item removed. It is never unmarked.
    pub fn set_removed(&self, mirror: &impl Mirror) {
        let _guard = self.lock();
        self.removed.store(true, Ordering::SeqCst);
        mirror.removed(true);
    }

    /// The active reference count.
    pub fn active_refs(&self) -> c_long {
        // Only `store_refs` writes it, with a value that fits a C `long`.
        self.active_refs.load(Ordering::SeqCst) as c_long
    }

    #[allow(clippy::useless_conversion, reason = "a C `long` is `i32` on Windows")]
    fn store_refs(&self, refs: c_long, mirror: &impl Mirror) {
        self.active_refs.store(i64::from(refs), Ordering::SeqCst);
        mirror.active_refs(refs);
    }

    /// Add `delta` to the active reference count and return the new count,
    /// as `os_atomic_inc_long()` and `os_atomic_dec_long()` do.
    pub fn add_active_refs(&self, delta: c_long, mirror: &impl Mirror) -> c_long {
        let _guard = self.lock();
        let refs = self.active_refs().wrapping_add(delta);
        self.store_refs(refs, mirror);
        refs
    }

    /// Set the active reference count.
    pub fn set_active_refs(&self, refs: c_long, mirror: &impl Mirror) {
        let _guard = self.lock();
        self.store_refs(refs, mirror);
    }

    /// Whether the user made the item visible.
    pub fn user_visible(&self) -> bool {
        self.user_visible.load(Ordering::SeqCst)
    }

    /// Set the user visibility.
    pub fn set_user_visible(&self, visible: bool, mirror: &impl Mirror) {
        let _guard = self.lock();
        self.user_visible.store(visible, Ordering::SeqCst);
        mirror.user_visible(visible);
    }
}
