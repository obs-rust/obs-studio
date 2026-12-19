//! `scene_video_render()` of `obs-scenes-video-render.c.h`: the scene and
//! group source types' `.video_render` (#7302).
//!
//! The render starts the caller's release list, then takes the scene's
//! video lock. A scene that is not a group reads whether its size changed
//! (`scene_size_changed()`) and runs the prune and transform walk
//! (`update_transforms_and_prune_sources()`, #7178) with the release list
//! and no group; a group's scene leaves that walk to its top-level scene.
//! Then the blend state is pushed and reset, and the items render in list
//! order: an item renders (`render_item()`) when it is user-visible, or,
//! hidden, while its hide transition is still running (the hide transition
//! is only asked about for a hidden item). The blend state is popped, the
//! video lock dropped, and only then are the items the walk removed
//! released and the list freed, outside the lock (releasing a source under
//! a scene mutex could cross-lock with the graphics mutex).
//!
//! The safe core decides the order and the branches; C keeps the scene's
//! and items' fields, the lock, the release list, `scene_size_changed()`,
//! the walk, the blend state calls, the transition test and `render_item()`
//! behind [`VideoRender`]. `effect` is unused, as in the original. No
//! intentional differences.

/// The fields and calls of the render.
pub trait VideoRender {
    /// A scene (or a group's scene).
    type Scene: Copy;
    /// A scene item.
    type Item: Copy;

    /// `da_init(remove_items)`: the caller's release list starts empty.
    fn list_init(&mut self);
    /// `pthread_mutex_lock(&scene->video_mutex)`.
    fn video_lock(&mut self, scene: Self::Scene);
    /// `pthread_mutex_unlock(&scene->video_mutex)`.
    fn video_unlock(&mut self, scene: Self::Scene);
    /// `scene->is_group`.
    fn is_group(&mut self, scene: Self::Scene) -> bool;
    /// `scene_size_changed(scene)`.
    fn size_changed(&mut self, scene: Self::Scene) -> bool;
    /// `update_transforms_and_prune_sources(scene, &remove_items, NULL,
    /// size_changed)`.
    fn update_transforms(&mut self, scene: Self::Scene, size_changed: bool);
    /// `gs_blend_state_push()`.
    fn blend_push(&mut self);
    /// `gs_reset_blend_state()`.
    fn blend_reset(&mut self);
    /// `gs_blend_state_pop()`.
    fn blend_pop(&mut self);
    /// `scene->first_item`, `None` for NULL.
    fn first_item(&mut self, scene: Self::Scene) -> Option<Self::Item>;
    /// `item->next`, `None` for NULL.
    fn next(&mut self, item: Self::Item) -> Option<Self::Item>;
    /// `os_atomic_load_bool(&item->user_visible)`.
    fn user_visible(&mut self, item: Self::Item) -> bool;
    /// `scene_transition_active(item->hide_transition)`.
    fn hide_transition_active(&mut self, item: Self::Item) -> bool;
    /// `render_item(item)`.
    fn render_item(&mut self, item: Self::Item);
    /// `obs_sceneitem_release()` of every item in the release list, in
    /// order, then `da_free(remove_items)`.
    fn release_removed(&mut self);
}

/// `scene_video_render(scene, effect)`.
pub fn video_render<T: VideoRender>(t: &mut T, scene: T::Scene) {
    t.list_init();

    t.video_lock(scene);

    if !t.is_group(scene) {
        let size_changed = t.size_changed(scene);
        t.update_transforms(scene, size_changed);
    }

    t.blend_push();
    t.blend_reset();

    let mut item = t.first_item(scene);
    while let Some(it) = item {
        if t.user_visible(it) || t.hide_transition_active(it) {
            t.render_item(it);
        }
        item = t.next(it);
    }

    t.blend_pop();

    t.video_unlock(scene);

    t.release_removed();
}
