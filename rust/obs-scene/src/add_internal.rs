//! `obs_scene_add_internal()` of `obs-scenes-add-internal.c.h` (#7295): a
//! new scene item, linked into its scene. `obs_scene_add()`,
//! `obs_scene_add_group2()`, `obs_scene_insert_group()`,
//! `obs_sceneitem_group_ungroup()` and `scene_load_item()` reach it.
//!
//! In the original's order:
//!
//! 1. The time of the item's first audio action is taken.
//! 2. A NULL scene answers NULL with nothing else done.
//! 3. The source's reference is taken; a NULL answer logs an error and
//!    answers NULL.
//! 4. A removed source, a failed item mutex or a refused active child (the
//!    add would recurse) logs its warning, releases the reference and answers
//!    NULL; the refused child destroys the mutex first.
//! 5. The item is allocated with the given id, or the scene's next one, and
//!    its defaults, with two references: the scene's, and the caller's; `is_group` and `is_scene` come from the source's type id
//!    ([`crate::kind`]); it takes the scene's coordinate mode and the scene's
//!    dimensions as its scale reference, and a relative item converts its
//!    (zero) position from absolute.
//! 6. A source with audio starts hidden with one queued `visible` action at
//!    the time of step 1; any other source starts visible.
//! 7. Under the scene's full lock, the item goes right after `insert_after`,
//!    or at the end of the list.
//! 8. A scene that is not private registers the item's visibility hotkeys
//!    under the source's name; the item always connects to the source's
//!    `rename` signal. The new item is the answer; the caller releases it.
//!
//! The safe core decides and orders the calls; C keeps the allocation, the
//! fields, the mutex, the logs and the libobs calls behind [`AddInternal`].
//!
//! Intentional differences:
//!
//! - #7740: from step 7 on, another thread can find the item and remove it.
//!   The C gave the item the scene's reference only, so step 8, and what the
//!   callers do with the item, could use freed memory. Here the item has a
//!   second reference, which the caller releases when it is done with the
//!   item. Until then nothing frees the item, so its hotkeys and its handler
//!   go with it whenever it was removed.
//! - #7739: `insert_after` can have left the scene when the lock is held. The
//!   new item then goes to the end of the list; the C linked it to an item
//!   that is not in the list.

/// The fields and calls of `obs_scene_add_internal()`.
pub trait AddInternal {
    /// A scene.
    type Scene: Copy + PartialEq;
    /// A source (the one passed may be NULL).
    type Source: Copy;
    /// A scene item.
    type Item: Copy;
    /// A source name, passed through.
    type Name: Copy;

    /// `os_gettime_ns()`.
    fn now(&mut self) -> u64;
    /// `obs_source_get_ref(source)`; `None` for NULL.
    fn source_get_ref(&mut self, source: Self::Source) -> Option<Self::Source>;
    /// `blog(LOG_ERROR, "Tried to add a NULL source to a scene")`.
    fn log_null_source(&mut self);
    /// `os_atomic_load_bool(&source->removed)`.
    fn source_removed(&mut self, source: Self::Source) -> bool;
    /// `blog(LOG_WARNING, "Tried to add a removed source to a scene")`.
    fn log_removed_source(&mut self);
    /// `pthread_mutex_init(&mutex, NULL) == 0` for the item's actions mutex.
    fn mutex_init(&mut self) -> bool;
    /// `blog(LOG_WARNING, "Failed to create scene item mutex")`.
    fn log_mutex_failed(&mut self);
    /// `scene->source`.
    fn scene_source(&mut self, scene: Self::Scene) -> Self::Source;
    /// `obs_source_add_active_child(parent, child)`.
    fn add_active_child(&mut self, parent: Self::Source, child: Self::Source) -> bool;
    /// `blog(LOG_WARNING, "Failed to add source to scene due to infinite
    /// source recursion")`.
    fn log_recursion(&mut self);
    /// `pthread_mutex_destroy(&mutex)`.
    fn mutex_destroy(&mut self);
    /// `obs_source_release(source)`.
    fn source_release(&mut self, source: Self::Source);
    /// `item->id = ++scene->id_counter`, under the full lock.
    fn assign_next_id(&mut self, scene: Self::Scene, item: Self::Item);
    /// `bzalloc()` of the item and its defaults: source, id, parent, two
    /// references (the scene's and the caller's), top-left alignment, the actions mutex, user-visible,
    /// unlocked, new private settings, no hotkey pair, one active
    /// reference, scale 1 and identity draw and box transforms.
    fn item_alloc(&mut self, scene: Self::Scene, source: Self::Source, id: i64) -> Self::Item;
    /// `(is_group, is_scene)` of the source's type id.
    fn source_kind(&mut self, source: Self::Source) -> (bool, bool);
    /// `item->is_group = is_group; item->is_scene = is_scene`.
    fn set_kind(&mut self, item: Self::Item, is_group: bool, is_scene: bool);
    /// `scene->absolute_coordinates`.
    fn scene_absolute(&mut self, scene: Self::Scene) -> bool;
    /// `item->absolute_coordinates = absolute`.
    fn set_absolute(&mut self, item: Self::Item, absolute: bool);
    /// `get_scene_dimensions(item, &x, &y)`.
    fn scene_dimensions(&mut self, item: Self::Item) -> (f32, f32);
    /// `item->scale_ref = (x, y)`.
    fn set_scale_ref(&mut self, item: Self::Item, x: f32, y: f32);
    /// `pos_from_absolute(&item->pos, &item->pos, item)`.
    fn pos_from_absolute(&mut self, item: Self::Item);
    /// `source_has_audio(source)`.
    fn source_has_audio(&mut self, source: Self::Source) -> bool;
    /// `os_atomic_set_bool(&item->visible, visible)`.
    fn set_visible(&mut self, item: Self::Item, visible: bool);
    /// `da_push_back(item->audio_actions, &action)` with a `visible` action
    /// at `timestamp`.
    fn push_show_action(&mut self, item: Self::Item, timestamp: u64);
    /// `full_lock(scene)`.
    fn full_lock(&mut self, scene: Self::Scene);
    /// `full_unlock(scene)`.
    fn full_unlock(&mut self, scene: Self::Scene);
    /// `item->parent`, `None` for NULL.
    fn parent(&mut self, item: Self::Item) -> Option<Self::Scene>;
    /// `scene->first_item`.
    fn first_item(&mut self, scene: Self::Scene) -> Option<Self::Item>;
    /// `scene->first_item = item`.
    fn set_first_item(&mut self, scene: Self::Scene, item: Self::Item);
    /// `item->next`.
    fn next(&mut self, item: Self::Item) -> Option<Self::Item>;
    /// `item->next = next`.
    fn set_next(&mut self, item: Self::Item, next: Option<Self::Item>);
    /// `item->prev = prev`.
    fn set_prev(&mut self, item: Self::Item, prev: Option<Self::Item>);
    /// `scene->source->context.private`.
    fn scene_private(&mut self, scene: Self::Scene) -> bool;
    /// `obs_source_get_name(source)`.
    fn source_name(&mut self, source: Self::Source) -> Self::Name;
    /// `init_hotkeys(scene, item, name)`.
    fn init_hotkeys(&mut self, scene: Self::Scene, item: Self::Item, name: Self::Name);
    /// `signal_handler_connect(obs_source_get_signal_handler(source),
    /// "rename", obs_sceneitem_hotkey_renamed, item)`.
    fn connect_rename(&mut self, source: Self::Source, item: Self::Item);
}

/// `obs_scene_add_internal(scene, source, insert_after, id)`; `None` is a
/// NULL scene, item or answer. The caller releases the answer.
pub fn add_internal<T: AddInternal>(
    t: &mut T,
    scene: Option<T::Scene>,
    source: T::Source,
    insert_after: Option<T::Item>,
    id: i64,
) -> Option<T::Item> {
    let timestamp = t.now();
    let scene = scene?;

    let Some(source) = t.source_get_ref(source) else {
        t.log_null_source();
        return None;
    };

    if t.source_removed(source) {
        t.log_removed_source();
        t.source_release(source);
        return None;
    }

    if !t.mutex_init() {
        t.log_mutex_failed();
        t.source_release(source);
        return None;
    }

    let scene_source = t.scene_source(scene);
    if !t.add_active_child(scene_source, source) {
        t.log_recursion();
        t.mutex_destroy();
        t.source_release(source);
        return None;
    }

    let item = t.item_alloc(scene, source, id);
    let (is_group, is_scene) = t.source_kind(source);
    t.set_kind(item, is_group, is_scene);
    let absolute = t.scene_absolute(scene);
    t.set_absolute(item, absolute);
    let (x, y) = t.scene_dimensions(item);
    t.set_scale_ref(item, x, y);

    // Ensure the initial position is still the top-left corner in relative
    // mode.
    if !absolute {
        t.pos_from_absolute(item);
    }

    if t.source_has_audio(source) {
        t.set_visible(item, false);
        t.push_show_action(item, timestamp);
    } else {
        t.set_visible(item, true);
    }

    t.full_lock(scene);
    // Under the lock: another thread can add to this scene too (#7765).
    if id == 0 {
        t.assign_next_id(scene, item);
    }
    link(t, scene, item, insert_after);
    t.full_unlock(scene);

    if !t.scene_private(scene) {
        let name = t.source_name(source);
        t.init_hotkeys(scene, item, name);
    }
    t.connect_rename(source, item);

    Some(item)
}

/// The list step, under the full lock: right after `insert_after` when it is
/// still in the scene, or at the end.
fn link<T: AddInternal>(t: &mut T, scene: T::Scene, item: T::Item, insert_after: Option<T::Item>) {
    if let Some(after) = insert_after.filter(|&after| t.parent(after) == Some(scene)) {
        if let Some(next) = t.next(after) {
            t.set_prev(next, Some(item));
        }
        let next = t.next(after);
        t.set_next(item, next);
        t.set_prev(item, Some(after));
        t.set_next(after, Some(item));
        return;
    }

    let Some(mut last) = t.first_item(scene) else {
        t.set_first_item(scene, item);
        return;
    };
    while let Some(next) = t.next(last) {
        last = next;
    }
    t.set_next(last, Some(item));
    t.set_prev(item, Some(last));
}
