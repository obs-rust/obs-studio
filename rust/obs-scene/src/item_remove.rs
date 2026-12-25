//! `obs_sceneitem_remove` of `obs-sceneitem-remove.c.h`: takes an item out of
//! its scene under the scene's full lock, then releases the scene's reference
//! after the unlock.
//!
//! The safe core decides the order of the original's steps; C keeps the
//! item's fields, the scene's locks, `obs_sceneitem_remove_internal()` and
//! the release behind [`Remove`].
//!
//! Intentional difference (#7738): the C reads `item->removed` and
//! `item->parent` before the lock only, so two threads could both take the
//! item out and both release the scene's one reference. Here both are read
//! again under the lock.

/// The steps of `obs_sceneitem_remove()`, for one non-NULL item.
pub trait Remove {
    /// The item's parent scene, as the original passes it on.
    type Scene: Copy + PartialEq;
    /// `item->removed`.
    fn removed(&self) -> bool;
    /// `item->parent`, `None` for an item in no scene.
    fn parent(&self) -> Option<Self::Scene>;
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

/// `obs_sceneitem_remove(item)` for a non-NULL item: an item already removed,
/// or in no scene, is left alone; otherwise it is removed under its scene's
/// full lock and the scene's reference is released after the unlock.
///
/// The item can be removed or moved to another scene (a group) until the lock
/// is held. A removed one is left alone, and a moved one is removed from the
/// scene it is in by then. Each repeat follows a move by another thread.
///
/// The caller keeps the item and its scene alive, as in the original.
pub fn remove<T: Remove>(item: &T) {
    while !item.removed() {
        let Some(scene) = item.parent() else {
            return;
        };

        item.lock(scene);
        let here = !item.removed() && item.parent() == Some(scene);
        if here {
            item.remove_internal();
        }
        item.unlock(scene);

        if here {
            item.release();
            return;
        }
    }
}
