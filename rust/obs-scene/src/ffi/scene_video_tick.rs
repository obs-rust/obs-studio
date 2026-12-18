//! `scene_video_tick()` over the private adapter
//! `libobs/obs-scene-video-tick-fields.c.h`, which keeps the scenes' and
//! items' fields, the mutexes, `gs_texrender_reset()`,
//! `obs_source_active()` and `apply_scene_item_audio_actions()` in C. No
//! layout is mirrored: the scene and the items stay opaque.
use crate::scene_video_tick::{self, VideoTick};
use core::ffi::c_void;

unsafe extern "C" {
    fn obs_scene_video_tick_video_lock(scene: *mut c_void);
    fn obs_scene_video_tick_video_unlock(scene: *mut c_void);
    fn obs_scene_video_tick_audio_lock(scene: *mut c_void);
    fn obs_scene_video_tick_audio_unlock(scene: *mut c_void);
    fn obs_scene_video_tick_first_item(scene: *const c_void) -> *mut c_void;
    fn obs_scene_video_tick_next(item: *const c_void) -> *mut c_void;
    fn obs_scene_video_tick_has_texrender(item: *const c_void) -> bool;
    fn obs_scene_video_tick_reset_texrender(item: *mut c_void);
    fn obs_scene_video_tick_source_active(scene: *const c_void) -> bool;
    fn obs_scene_video_tick_apply_audio_actions(item: *mut c_void);
}

/// The scene the caller passed.
#[derive(Clone, Copy)]
struct Scene(*mut c_void);

/// An item of the scene's list, as the adapter read it.
#[derive(Clone, Copy)]
struct Item(*mut c_void);

fn non_null(ptr: *mut c_void) -> Option<Item> {
    (!ptr.is_null()).then_some(Item(ptr))
}

/// The adapter.
struct Live;

// SAFETY (every call below): the scene is the live one the caller passed,
// and every item is one the adapter just read from its list under the lock
// the original holds for that walk, passed on unchanged and in the
// original's order.
impl VideoTick for Live {
    type Scene = Scene;
    type Item = Item;

    fn video_lock(&mut self, scene: Scene) {
        // SAFETY: see the impl.
        unsafe { obs_scene_video_tick_video_lock(scene.0) }
    }

    fn video_unlock(&mut self, scene: Scene) {
        // SAFETY: see the impl; the caller took the lock.
        unsafe { obs_scene_video_tick_video_unlock(scene.0) }
    }

    fn audio_lock(&mut self, scene: Scene) {
        // SAFETY: see the impl.
        unsafe { obs_scene_video_tick_audio_lock(scene.0) }
    }

    fn audio_unlock(&mut self, scene: Scene) {
        // SAFETY: see the impl; the caller took the lock.
        unsafe { obs_scene_video_tick_audio_unlock(scene.0) }
    }

    fn first_item(&mut self, scene: Scene) -> Option<Item> {
        // SAFETY: see the impl.
        non_null(unsafe { obs_scene_video_tick_first_item(scene.0) })
    }

    fn next(&mut self, item: Item) -> Option<Item> {
        // SAFETY: see the impl.
        non_null(unsafe { obs_scene_video_tick_next(item.0) })
    }

    fn has_texrender(&mut self, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_video_tick_has_texrender(item.0) }
    }

    fn reset_texrender(&mut self, item: Item) {
        // SAFETY: see the impl; the core asked `has_texrender` first.
        unsafe { obs_scene_video_tick_reset_texrender(item.0) }
    }

    fn source_active(&mut self, scene: Scene) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_video_tick_source_active(scene.0) }
    }

    fn apply_audio_actions(&mut self, item: Item) {
        // SAFETY: see the impl.
        unsafe { obs_scene_video_tick_apply_audio_actions(item.0) }
    }
}

/// `scene_video_tick(data, seconds)`: hidden (`rust-hidden.d`); the static
/// `scene_video_tick()` of `obs-scene-video-tick-fields.c.h`, the scene and
/// group source types' `.video_tick`, calls it. `seconds` is unused, as in
/// the original.
///
/// # Safety
/// As the original: `data` is a live scene.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_video_tick(data: *mut c_void, _seconds: f32) {
    scene_video_tick::video_tick(&mut Live, Scene(data));
}
