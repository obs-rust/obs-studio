//! `scene_video_tick()` of `obs-scene-video-tick.c.h`: the scene and group
//! source types' `.video_tick` (#7164).
//!
//! Under the scene's video lock the tick walks the items and resets each
//! item's `item_render` texrender, so a texture-rendered item renders again
//! in the next frame. Then, when the scene's source is not active (a scene
//! that is only showing: the Studio Mode preview, a projector, the
//! multiview), the audio thread never mixes it, so the tick applies every
//! item's queued audio actions itself, with no buffer
//! (`apply_scene_item_audio_actions(item, NULL, 0, 0)`), walking the items
//! again from the first under the audio lock. The second walk reads the
//! list afresh: an item added or removed between the two locks is seen.
//!
//! The safe core decides the walks, the order and the branches; C keeps the
//! scene's and items' fields, the locks, `gs_texrender_reset()`,
//! `obs_source_active()` and `apply_scene_item_audio_actions()` behind
//! [`VideoTick`]. `seconds` is unused, as in the original. No intentional
//! differences.

/// The fields and calls of the tick.
pub trait VideoTick {
    /// A scene (or a group's scene).
    type Scene: Copy;
    /// A scene item.
    type Item: Copy;

    /// `pthread_mutex_lock(&scene->video_mutex)`.
    fn video_lock(&mut self, scene: Self::Scene);
    /// `pthread_mutex_unlock(&scene->video_mutex)`.
    fn video_unlock(&mut self, scene: Self::Scene);
    /// `pthread_mutex_lock(&scene->audio_mutex)`.
    fn audio_lock(&mut self, scene: Self::Scene);
    /// `pthread_mutex_unlock(&scene->audio_mutex)`.
    fn audio_unlock(&mut self, scene: Self::Scene);
    /// `scene->first_item`, `None` for NULL.
    fn first_item(&mut self, scene: Self::Scene) -> Option<Self::Item>;
    /// `item->next`, `None` for NULL.
    fn next(&mut self, item: Self::Item) -> Option<Self::Item>;
    /// `item->item_render != NULL`.
    fn has_texrender(&mut self, item: Self::Item) -> bool;
    /// `gs_texrender_reset(item->item_render)`.
    fn reset_texrender(&mut self, item: Self::Item);
    /// `obs_source_active(scene->source)`.
    fn source_active(&mut self, scene: Self::Scene) -> bool;
    /// `apply_scene_item_audio_actions(item, NULL, 0, 0)`.
    fn apply_audio_actions(&mut self, item: Self::Item);
}

/// `scene_video_tick(scene, seconds)`.
pub fn video_tick<T: VideoTick>(t: &mut T, scene: T::Scene) {
    t.video_lock(scene);
    let mut item = t.first_item(scene);
    while let Some(it) = item {
        if t.has_texrender(it) {
            t.reset_texrender(it);
        }
        item = t.next(it);
    }
    t.video_unlock(scene);

    if !t.source_active(scene) {
        t.audio_lock(scene);
        let mut item = t.first_item(scene);
        while let Some(it) = item {
            t.apply_audio_actions(it);
            item = t.next(it);
        }
        t.audio_unlock(scene);
    }
}
