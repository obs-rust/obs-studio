//! The fixed-calldata scene signals of `obs-scenes-signals.c.h`:
//! `signal_reorder()`, the `"reorder"` signal of an item's parent scene, and
//! `signal_refresh()`, the `"refresh"` signal of a scene (#7355), and
//! `signal_item_remove()`, the `"item_remove"` signal of a scene with the
//! removed item (#7357).
//!
//! Reorder reads the item's parent once, unchecked (a NULL parent goes on to
//! the signal as in C), and signals it; refresh signals the scene it is
//! given; item remove signals the scene it is given with `"item"` set to the
//! item before `"scene"`, reading neither. Each fires exactly one signal. C
//! keeps the item's `parent` field, the fixed calldata on its own stack, its
//! `"item"` entry and `signal_parent()` (which sets `"scene"` and signals the
//! scene's source) behind [`Signals`]. No intentional differences.

use core::ffi::CStr;

/// The `"reorder"` command.
pub const REORDER: &CStr = c"reorder";
/// The `"refresh"` command.
pub const REFRESH: &CStr = c"refresh";
/// The `"item_remove"` command.
pub const ITEM_REMOVE: &CStr = c"item_remove";

/// The reads and the signals of [`signal_reorder`], [`signal_refresh`] and
/// [`signal_item_remove`].
pub trait Signals {
    /// A scene, possibly NULL.
    type Scene: Copy;
    /// A scene item.
    type Item: Copy;

    /// `item->parent`.
    fn parent(&mut self, item: Self::Item) -> Self::Scene;
    /// `calldata_init_fixed()` over a 128-byte stack, then
    /// `signal_parent(scene, command, &params)`.
    fn signal_parent(&mut self, scene: Self::Scene, command: &'static CStr);
    /// `calldata_init_fixed()` over a 128-byte stack,
    /// `calldata_set_ptr(&params, "item", item)`, then
    /// `signal_parent(scene, command, &params)`.
    fn signal_parent_item(&mut self, scene: Self::Scene, command: &'static CStr, item: Self::Item);
}

/// `signal_reorder(item)`.
pub fn signal_reorder<S: Signals>(s: &mut S, item: S::Item) {
    let parent = s.parent(item);
    s.signal_parent(parent, REORDER);
}

/// `signal_refresh(scene)`.
pub fn signal_refresh<S: Signals>(s: &mut S, scene: S::Scene) {
    s.signal_parent(scene, REFRESH);
}

/// `signal_item_remove(parent, item)`.
pub fn signal_item_remove<S: Signals>(s: &mut S, parent: S::Scene, item: S::Item) {
    s.signal_parent_item(parent, ITEM_REMOVE, item);
}
