//! `obs_scene_add` of `obs-scene-add.c.h`: puts a source into a scene and
//! announces the new item with the scene's `"item_add"` signal.
//!
//! The safe core decides the order of the original's two steps; C keeps
//! `obs_scene_add_internal()` (the NULL checks, the recursion check, the new
//! item's fields, its hotkeys and the attach, also used by the group calls
//! and `scene_load_item()`) and the signal's calldata and routing behind
//! [`Add`].
//!
//! Intentional difference (#7740): the new item comes with a reference, which
//! is released after the signal, so the signal's handlers get an item that is
//! alive even when another thread has removed it.

/// The steps of `obs_scene_add()`, for one scene and source as the caller
/// passed them (either may be NULL).
pub trait Add {
    /// A new scene item.
    type Item: Copy;
    /// `obs_scene_add_internal(scene, source, NULL, 0)`: the new item, or
    /// `None` when it returned NULL (NULL scene or source, a removed source,
    /// recursion, a failed mutex). It comes with a reference.
    fn add_internal(&self) -> Option<Self::Item>;
    /// `signal_handler_signal(scene->source->context.signals, "item_add",
    /// ...)` with `scene` and `item` in a fixed 128-byte calldata stack.
    fn signal_item_add(&self, item: Self::Item);
    /// `obs_sceneitem_release(item)`: the reference the add gave.
    fn release(&self, item: Self::Item);
}

/// `obs_scene_add(scene, source)`: the new item, announced with
/// `"item_add"`, or `None` (NULL) with no signal when the add failed.
pub fn add<T: Add>(call: &T) -> Option<T::Item> {
    let item = call.add_internal()?;

    call.signal_item_add(item);
    call.release(item);
    Some(item)
}
