//! Opaque scenes: the video lock, the update walk and the release go through
//! the C adapter `obs-scenes-prune-fields.c.h` over the scene's static walk.
use crate::scene_prune_sources::{self, PruneScene};
use core::ffi::c_void;

type Removed = unsafe extern "C" fn(param: *mut c_void, item: *mut c_void);
unsafe extern "C" {
    fn obs_scene_prune_video_lock(scene: *mut c_void);
    fn obs_scene_prune_video_unlock(scene: *mut c_void);
    fn obs_scene_prune_walk(scene: *mut c_void, removed: Removed, param: *mut c_void);
    fn obs_scene_prune_release(item: *mut c_void);
}

/// Called by the walk for each removed item, under the video lock.
unsafe extern "C" fn push_removed(param: *mut c_void, item: *mut c_void) {
    // SAFETY: param is the &mut Vec that Scene::walk passed for this walk.
    unsafe { (*param.cast::<Vec<*mut c_void>>()).push(item) };
}

/// A scene pointer as the caller gave it. The original dereferences it with
/// no NULL check, so it is passed on unchecked.
struct Scene(*mut c_void);
impl PruneScene for Scene {
    type Item = *mut c_void;
    fn lock_video(&self) {
        // SAFETY: the caller's live scene, as the original requires.
        unsafe { obs_scene_prune_video_lock(self.0) };
    }
    fn unlock_video(&self) {
        // SAFETY: the same scene, locked by lock_video on this thread.
        unsafe { obs_scene_prune_video_unlock(self.0) };
    }
    fn walk(&self, removed: &mut Vec<*mut c_void>) {
        let param = core::ptr::from_mut(removed).cast();
        // SAFETY: the locked scene; push_removed only runs during this call.
        unsafe { obs_scene_prune_walk(self.0, push_removed, param) };
    }
    fn release(&self, item: *mut c_void) {
        // SAFETY: the walk handed over this item with one reference.
        unsafe { obs_scene_prune_release(item) };
    }
}

/// Drop the scene's items whose sources were removed.
///
/// # Safety
/// `scene` must be a live scene for the call, as in the original C API
/// (which does not accept NULL).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_prune_sources(scene: *mut c_void) {
    scene_prune_sources::prune(&Scene(scene));
}
