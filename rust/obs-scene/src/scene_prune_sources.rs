//! `obs_scene_prune_sources`: under the scene's video lock, one transform
//! update walk collects the items whose sources were removed; after the
//! unlock each collected item is released, in walk order. The walk
//! (`update_transforms_and_prune_sources()`, with its group recursion,
//! transform updates and `item_remove` signals) and the release stay in C.

/// Native operations on a live scene, without borrowing its private layout.
pub trait PruneScene {
    /// An item the walk took out of the scene, owning one reference.
    type Item;
    /// Lock the scene's video mutex.
    fn lock_video(&self);
    /// Unlock the scene's video mutex.
    fn unlock_video(&self);
    /// Run the update walk from the top of the scene (no group item, no scene
    /// size change), appending each removed item in the order C collects it.
    fn walk(&self, removed: &mut Vec<Self::Item>);
    /// Drop the reference the walk handed over (`obs_sceneitem_release`).
    fn release(&self, item: Self::Item);
}

/// Prune the scene's removed sources: lock, walk, unlock, then release.
pub fn prune(scene: &impl PruneScene) {
    let mut removed = Vec::new();
    scene.lock_video();
    scene.walk(&mut removed);
    scene.unlock_video();
    for item in removed {
        scene.release(item);
    }
}
