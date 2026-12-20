//! `scene_destroy()` of `obs-scenes-destroy.c.h` (#7353): the `.destroy`
//! callback of the scene and group source types, which `obs_source_destroy()`
//! runs for every scene and group (private ones and duplicates included).
//!
//! It empties the scene first (`remove_all_items()`,
//! [`crate::remove_all_items`]), then destroys the scene's video mutex, then
//! its audio mutex, and last frees the scene (`bfree()`). C keeps the item
//! walk, the mutexes and the free behind [`SceneDestroy`]. No intentional
//! differences.

/// The calls of the scene teardown.
pub trait SceneDestroy {
    /// A scene (or a group's scene).
    type Scene: Copy;

    /// `remove_all_items(scene)`.
    fn remove_all_items(&mut self, scene: Self::Scene);
    /// `pthread_mutex_destroy(&scene->video_mutex)`.
    fn destroy_video_mutex(&mut self, scene: Self::Scene);
    /// `pthread_mutex_destroy(&scene->audio_mutex)`.
    fn destroy_audio_mutex(&mut self, scene: Self::Scene);
    /// `bfree(scene)`.
    fn free(&mut self, scene: Self::Scene);
}

/// `scene_destroy(data)`.
pub fn scene_destroy<T: SceneDestroy>(t: &mut T, scene: T::Scene) {
    t.remove_all_items(scene);
    t.destroy_video_mutex(scene);
    t.destroy_audio_mutex(scene);
    t.free(scene);
}
