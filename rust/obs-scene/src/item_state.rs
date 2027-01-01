//! The Rust-owned state of a scene item (#7704, step 1): whether it was
//! removed, its active reference count and whether the user made it
//! visible. RED stub: keeps nothing and mirrors nothing.
use core::ffi::c_long;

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
pub struct ItemState;

impl ItemState {
    /// The state of a new item (stub).
    pub fn new(_mirror: &impl Mirror) -> Self {
        Self
    }

    /// Whether the item was removed (stub).
    pub fn removed(&self) -> bool {
        false
    }

    /// Mark the item removed (stub).
    pub fn set_removed(&self, _mirror: &impl Mirror) {}

    /// The active reference count (stub).
    pub fn active_refs(&self) -> c_long {
        0
    }

    /// Add to the active reference count (stub).
    pub fn add_active_refs(&self, _delta: c_long, _mirror: &impl Mirror) -> c_long {
        0
    }

    /// Set the active reference count (stub).
    pub fn set_active_refs(&self, _refs: c_long, _mirror: &impl Mirror) {}

    /// Whether the user made the item visible (stub).
    pub fn user_visible(&self) -> bool {
        false
    }

    /// Set the user visibility (stub).
    pub fn set_user_visible(&self, _visible: bool, _mirror: &impl Mirror) {}
}
