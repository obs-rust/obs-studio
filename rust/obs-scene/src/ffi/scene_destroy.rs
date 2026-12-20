//! `scene_destroy()` over the private adapter
//! `libobs/obs-scenes-destroy-fields.c.h`, which keeps `remove_all_items()`,
//! the scene's two `pthread_mutex_destroy()` calls and `bfree()` in C. No
//! layout is mirrored: the scene stays opaque.
use core::ffi::c_void;

use crate::scene_destroy::{self, SceneDestroy};

unsafe extern "C" {
    fn obs_scene_destroy_remove_all_items(scene: *mut c_void);
    fn obs_scene_destroy_video_mutex(scene: *mut c_void);
    fn obs_scene_destroy_audio_mutex(scene: *mut c_void);
    fn obs_scene_destroy_free(scene: *mut c_void);
}

/// The scene being destroyed.
#[derive(Clone, Copy)]
struct Scene(*mut c_void);

/// The adapter.
struct Live;

// SAFETY (every call below): the scene is the live one `obs_source_destroy()`
// passed to the type's destroy, which nothing else uses any more; the core
// makes each call once and in the original's order, so the mutexes are
// destroyed after the items are gone and the scene is freed last.
impl SceneDestroy for Live {
    type Scene = Scene;

    fn remove_all_items(&mut self, scene: Scene) {
        // SAFETY: see the impl.
        unsafe { obs_scene_destroy_remove_all_items(scene.0) }
    }

    fn destroy_video_mutex(&mut self, scene: Scene) {
        // SAFETY: see the impl; the item walk released the lock.
        unsafe { obs_scene_destroy_video_mutex(scene.0) }
    }

    fn destroy_audio_mutex(&mut self, scene: Scene) {
        // SAFETY: see the impl.
        unsafe { obs_scene_destroy_audio_mutex(scene.0) }
    }

    fn free(&mut self, scene: Scene) {
        // SAFETY: see the impl; nothing reads the scene after this.
        unsafe { obs_scene_destroy_free(scene.0) }
    }
}

/// `scene_destroy(data)`, the static `.destroy` of `scene_info` and
/// `group_info`. Hidden (`rust-hidden.d`), as the C is static; the static
/// wrapper of `obs-scenes-destroy-fields.c.h` calls it.
///
/// # Safety
/// As the original: `data` is a live `struct obs_scene` that its source's
/// destroy hands over, with no other user left.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_destroy_run(data: *mut c_void) {
    scene_destroy::scene_destroy(&mut Live, Scene(data));
}
