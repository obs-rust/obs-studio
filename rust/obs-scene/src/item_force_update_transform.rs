//! `obs_sceneitem_force_update_transform`: one atomic exchange clears the
//! item's pending-transform flag, and only a set flag rebuilds the transform
//! at once. The rebuild (`update_item_transform(item, false)`, with its defer
//! check, size reads and `item_transform` signal) stays in C.

/// Native operations on a live item, without borrowing its private layout.
pub trait ForcedTransform {
    /// Clear the pending flag with one atomic exchange; return the old value.
    fn take_pending(&self) -> bool;
    /// Rebuild the transform now, as `update_item_transform(item, false)`.
    fn update_transform(&self);
}

/// A NULL item (`None`) is silently ignored, with no diagnostic.
pub fn force(item: Option<&impl ForcedTransform>) {
    if let Some(item) = item
        && item.take_pending()
    {
        item.update_transform();
    }
}
