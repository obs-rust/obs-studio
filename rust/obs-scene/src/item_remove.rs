//! `obs_sceneitem_remove` of `obs-sceneitem-remove.c.h`: takes an item out of
//! its scene under the scene's full lock, then releases the scene's reference
//! after the unlock.
//!
//! The safe core decides the order of the original's steps; C keeps the
//! item's fields, the scene's locks, `obs_sceneitem_remove_internal()` and
//! the release behind [`Remove`].

/// The steps of `obs_sceneitem_remove()`, for one non-NULL item.
pub trait Remove {
    /// The item's parent scene, as the original passes it on.
    type Scene: Copy;
    /// `item->removed`.
    fn removed(&self) -> bool;
    /// `item->parent`, which the original asserts is a scene with a source.
    fn parent(&self) -> Self::Scene;
    /// `full_lock(scene)`: its video mutex, then its audio mutex.
    fn lock(&self, scene: Self::Scene);
    /// `obs_sceneitem_remove_internal(item)`: marks the item removed,
    /// deselects and hides it, detaches it, signals `"item_remove"` and
    /// clears both transitions.
    fn remove_internal(&self);
    /// `full_unlock(scene)`: its audio mutex, then its video mutex.
    fn unlock(&self, scene: Self::Scene);
    /// `obs_sceneitem_release(item)`: the scene's reference.
    fn release(&self);
}

/// `obs_sceneitem_remove(item)` for a non-NULL item: an item already removed
/// is left alone; otherwise it is removed under its scene's full lock and the
/// scene's reference is released after the unlock.
pub fn remove<T: Remove>(item: &T) {
    if item.removed() {
        return;
    }

    let scene = item.parent();

    item.lock(scene);
    item.remove_internal();
    item.unlock(scene);

    item.release();
}
