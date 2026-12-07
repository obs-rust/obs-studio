//! `scene_create()`, `scene_getname()` and `group_getname()` of
//! `obs-scene-type-create.c.h`: the `create` and `get_name` callbacks of the
//! scene and group source types, behind every scene and group creation
//! (`obs_scene_create()`, `obs_source_create("group", ...)`, a loaded scene
//! collection) and their display names.
//!
//! The safe core runs the original's steps in order: allocate the record
//! (with its source); a source of the group type is a group, with its custom
//! size on; the scene signals on the source's handler; the recursive audio,
//! then video mutex, each failure logged and answered by freeing the record
//! (the audio mutex is not destroyed when the video one fails, as in C);
//! then `absolute_coordinates` from the core's private data. C keeps the
//! record's layout, the allocation, the type comparison, the signal array,
//! the mutexes, the log lines and the private data behind [`Create`], so no
//! layout is mirrored.

use core::ffi::CStr;

/// One of the record's two mutexes, in the order the original initializes
/// them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mutex {
    /// `scene->audio_mutex`, first.
    Audio,
    /// `scene->video_mutex`, after the audio one.
    Video,
}

/// The steps of `scene_create(settings, source)` for one source.
pub trait Create {
    /// A non-NULL scene record.
    type Scene: Copy;
    /// `bzalloc(sizeof(struct obs_scene))`, then `scene->source = source`.
    fn alloc(&mut self) -> Self::Scene;
    /// `strcmp(source->info.id, group_info.id) == 0`.
    fn is_group_type(&mut self) -> bool;
    /// `scene->is_group = true`, then
    /// `os_atomic_store_bool(&scene->custom_size, true)`.
    fn mark_group(&mut self, scene: Self::Scene);
    /// `signal_handler_add_array(obs_source_get_signal_handler(source),
    /// obs_scene_signals)`.
    fn add_signals(&mut self);
    /// `pthread_mutex_init_recursive(&scene->audio_mutex)` or
    /// `(&scene->video_mutex) == 0`.
    fn init_mutex(&mut self, scene: Self::Scene, mutex: Mutex) -> bool;
    /// `blog(LOG_ERROR, "scene_create: Couldn't initialize audio mutex")` or
    /// `"... video mutex"`.
    fn log_init_failed(&mut self, mutex: Mutex);
    /// `obs_data_get_bool(obs->data.private_data, "AbsoluteCoordinates")`.
    fn absolute_coordinates(&mut self) -> bool;
    /// `scene->absolute_coordinates = value`.
    fn set_absolute_coordinates(&mut self, scene: Self::Scene, value: bool);
    /// `bfree(scene)`.
    fn free(&mut self, scene: Self::Scene);
}

/// `scene_create(settings, source)`: the record, or `None` for NULL after a
/// mutex failed to initialize. `settings` is unused, as in C.
pub fn scene_create<T: Create>(create: &mut T) -> Option<T::Scene> {
    let scene = create.alloc();
    if create.is_group_type() {
        create.mark_group(scene);
    }
    create.add_signals();
    for mutex in [Mutex::Audio, Mutex::Video] {
        if !create.init_mutex(scene, mutex) {
            create.log_init_failed(mutex);
            create.free(scene);
            return None;
        }
    }
    let absolute = create.absolute_coordinates();
    create.set_absolute_coordinates(scene, absolute);
    Some(scene)
}

/// `scene_getname(unused)`: the scene type's display name.
#[must_use]
pub fn scene_name() -> &'static CStr {
    c"Scene"
}

/// `group_getname(unused)`: the group type's display name.
#[must_use]
pub fn group_name() -> &'static CStr {
    c"Group"
}
