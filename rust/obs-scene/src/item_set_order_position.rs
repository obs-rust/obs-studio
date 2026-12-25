//! Safe core of `libobs/obs-scene-item-set-order-position.c.h`:
//! `obs_sceneitem_set_order_position()`, which moves a scene item to a
//! position counted from the bottom of its parent scene's list.
//!
//! It runs over the seams of [`crate::item_set_order`] (the parent
//! reference, the full lock, `detach_sceneitem()`, `attach_sceneitem()`,
//! the links and `signal_reorder()`, all C-owned), plus the scene's first
//! item read after the detach. Where the item goes is
//! [`crate::item_order::position`], the rule the C asks through
//! `obs_scene_item_order_position()`.

use crate::item_order::{Position, position as order_position};
use crate::item_set_order::SetOrderScene;

/// The scene list of [`SetOrderScene`] and its head.
pub trait SetOrderPositionScene: SetOrderScene {
    /// `scene->first_item`: the bottom item, under the lock.
    fn first(&mut self, scene: Self::Scene) -> Option<Self::Item>;
}

/// `obs_sceneitem_set_order_position()`. A NULL item (`None`) or one whose
/// parent gives no reference returns before any lock. Under the full lock
/// the item is detached, the scene's first item read, and the item attached
/// again at the bottom ([`Position::Bottom`]: position 0 or an otherwise
/// empty scene) or after the item `steps` links above the first, the walk
/// stopping at the last item. Then the lock is released, `reorder`
/// signalled and the reference released. Position 1 and every negative
/// position attach right after the first item (characterized, not
/// endorsed).
pub fn set_order_position<S: SetOrderPositionScene>(
    scene_list: &mut S,
    item: Option<S::Item>,
    position: i32,
) {
    let Some(item) = item else {
        return;
    };
    let Some(scene) = scene_list.parent_ref(item) else {
        return;
    };

    scene_list.lock(scene);

    // As in `set_order`, an intentional difference (#7738).
    if !scene_list.in_scene(item, scene) {
        scene_list.unlock(scene);
        scene_list.release(scene);
        return;
    }

    scene_list.detach(item);

    let first = scene_list.first(scene);
    let after = match order_position(position, first.is_some()) {
        Position::Bottom => None,
        // `first` is Some here: an empty scene is the bottom.
        Position::After { steps } => first.map(|mut after| {
            for _ in 0..steps {
                match scene_list.next(after) {
                    Some(next) => after = next,
                    None => break,
                }
            }
            after
        }),
    };
    scene_list.attach(scene, item, after);

    scene_list.unlock(scene);

    scene_list.signal_reorder(scene);
    scene_list.release(scene);
}
