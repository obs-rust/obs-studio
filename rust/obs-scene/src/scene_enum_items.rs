//! `obs_scene_enum_items` of `obs-scene-enum-items.c.h`: walks a scene's
//! items, handing each to a callback, under the scene's full lock.
//!
//! The safe core decides the original's steps and their order: the lock, a
//! snapshot of the item list holding a reference on every item, the visits
//! (skipping an item no longer in the scene's list, read before anything
//! else of it, or already marked removed; a callback returning false stops
//! the walk), the releases and the unlock. C keeps the lock, the item links,
//! the `removed` flag and the references behind [`Walk`], so no layout is
//! mirrored.
//!
//! The original walks the scene's list before every visit to learn whether
//! the item is still in it. Here the scene's list generation answers that
//! while no item has left the scene, and only then is the list walked
//! (#7448). `item->parent` cannot answer it: once an item is in another
//! scene, that scene's lock protects its fields, not this one's.

/// Snapshots of up to this many items stay on the stack.
const INLINE_ITEMS: usize = 64;

/// The steps of `obs_scene_enum_items()` for one non-NULL scene and callback.
pub trait Walk {
    /// A scene item.
    type Item: Copy + PartialEq;
    /// `full_lock(scene)`: the scene's video, then audio mutex (recursive).
    fn lock(&mut self);
    /// `full_unlock(scene)`.
    fn unlock(&mut self);
    /// `scene->first_item`.
    fn first(&mut self) -> Option<Self::Item>;
    /// `item->next`, for an item in the scene's list.
    fn next(&mut self, item: Self::Item) -> Option<Self::Item>;
    /// `obs_sceneitem_addref(item)`.
    fn addref(&mut self, item: Self::Item);
    /// `obs_sceneitem_release(item)`.
    fn release(&mut self, item: Self::Item);
    /// `item->removed`, for an item in the scene's list.
    fn removed(&mut self, item: Self::Item) -> bool;
    /// The scene's list generation, which changes whenever an item leaves
    /// the scene's list.
    fn generation(&mut self) -> i64;
    /// `callback(scene, item, param)`; false stops the walk.
    fn visit(&mut self, item: Self::Item) -> bool;
}

/// `scene_has_item(scene, item)`: whether `item` is in the scene's list,
/// comparing pointers and following the links of the scene's own items only.
/// Called with the scene locked.
pub fn scene_has_item<T: Walk>(walk: &mut T, item: T::Item) -> bool {
    let mut cur = walk.first();
    while let Some(listed) = cur {
        if listed == item {
            return true;
        }
        cur = walk.next(listed);
    }
    false
}

/// The items a walk holds, in list order: the first [`INLINE_ITEMS`] on the
/// stack, the rest on the heap.
struct Snapshot<I> {
    inline: [Option<I>; INLINE_ITEMS],
    len: usize,
    spill: Vec<I>,
}

impl<I: Copy> Snapshot<I> {
    fn new() -> Self {
        Self {
            inline: [None; INLINE_ITEMS],
            len: 0,
            spill: Vec::new(),
        }
    }

    fn push(&mut self, item: I) {
        if let Some(slot) = self.inline.get_mut(self.len) {
            *slot = Some(item);
            self.len += 1;
        } else {
            self.spill.push(item);
        }
    }

    fn iter(&self) -> impl Iterator<Item = I> + '_ {
        let inline = self.inline.iter().take(self.len).copied().flatten();
        inline.chain(self.spill.iter().copied())
    }
}

/// `obs_scene_enum_items(scene, callback, param)`; `None` is a NULL scene or
/// callback, which calls nothing.
pub fn enum_items<T: Walk>(walk: Option<&mut T>) {
    let Some(walk) = walk else {
        return;
    };

    walk.lock();

    // The callback may remove items other than the current one, or move them
    // to another scene (a group), so walk a snapshot that holds a reference
    // to every item and skip the ones no longer in this scene, deciding
    // membership by the scene's own list before reading anything else of the
    // item.
    let mut items = Snapshot::new();
    let mut item = walk.first();
    while let Some(listed) = item {
        walk.addref(listed);
        items.push(listed);
        item = walk.next(listed);
    }

    // Only a callback can change the list while the lock is held, so the
    // generation is read again after each one.
    let taken = walk.generation();
    let mut unchanged = true;
    for item in items.iter() {
        if !(unchanged || scene_has_item(walk, item)) || walk.removed(item) {
            continue;
        }
        if !walk.visit(item) {
            break;
        }
        unchanged = unchanged && walk.generation() == taken;
    }

    for item in items.iter() {
        walk.release(item);
    }
    drop(items);

    walk.unlock();
}
