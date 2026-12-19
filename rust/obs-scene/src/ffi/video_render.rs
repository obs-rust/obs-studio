//! `scene_video_render()` over the private adapter
//! `libobs/obs-scenes-video-render-fields.c.h`, which keeps the scenes' and
//! items' fields, the video mutex, the release list (on the caller's
//! stack), `scene_size_changed()`, `update_transforms_and_prune_sources()`,
//! the blend state calls, `scene_transition_active()` and `render_item()`
//! in C. No layout is mirrored: the scene, the items and the release list
//! stay opaque.
use crate::scene_video_render::{self, VideoRender};
use core::ffi::c_void;

unsafe extern "C" {
    fn obs_scene_video_render_list_init(ctx: *mut c_void);
    fn obs_scene_video_render_video_lock(scene: *mut c_void);
    fn obs_scene_video_render_video_unlock(scene: *mut c_void);
    fn obs_scene_video_render_is_group(scene: *const c_void) -> bool;
    fn obs_scene_video_render_size_changed(scene: *mut c_void) -> bool;
    fn obs_scene_video_render_update_transforms(
        ctx: *mut c_void,
        scene: *mut c_void,
        size_changed: bool,
    );
    fn obs_scene_video_render_blend_push();
    fn obs_scene_video_render_blend_reset();
    fn obs_scene_video_render_blend_pop();
    fn obs_scene_video_render_first_item(scene: *const c_void) -> *mut c_void;
    fn obs_scene_video_render_next(item: *const c_void) -> *mut c_void;
    fn obs_scene_video_render_user_visible(item: *mut c_void) -> bool;
    fn obs_scene_video_render_hide_transition_active(item: *mut c_void) -> bool;
    fn obs_scene_video_render_item(item: *mut c_void);
    fn obs_scene_video_render_release_removed(ctx: *mut c_void);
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

/// The adapter, with the caller's release list storage.
struct Live {
    ctx: *mut c_void,
}

// SAFETY (every call below): the scene is the live one the caller passed,
// on the graphics thread (the blend state calls need its context); every
// item is one the adapter just read from its list under its video lock,
// passed on unchanged and in the original's order; the context is the
// caller's release list storage, started first and released last.
impl VideoRender for Live {
    type Scene = Scene;
    type Item = Item;

    fn list_init(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_scene_video_render_list_init(self.ctx) }
    }

    fn video_lock(&mut self, scene: Scene) {
        // SAFETY: see the impl.
        unsafe { obs_scene_video_render_video_lock(scene.0) }
    }

    fn video_unlock(&mut self, scene: Scene) {
        // SAFETY: see the impl; the core took the lock.
        unsafe { obs_scene_video_render_video_unlock(scene.0) }
    }

    fn is_group(&mut self, scene: Scene) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_video_render_is_group(scene.0) }
    }

    fn size_changed(&mut self, scene: Scene) -> bool {
        // SAFETY: see the impl; under the video lock.
        unsafe { obs_scene_video_render_size_changed(scene.0) }
    }

    fn update_transforms(&mut self, scene: Scene, size_changed: bool) {
        // SAFETY: see the impl; under the video lock, with the started list.
        unsafe { obs_scene_video_render_update_transforms(self.ctx, scene.0, size_changed) }
    }

    fn blend_push(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_scene_video_render_blend_push() }
    }

    fn blend_reset(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_scene_video_render_blend_reset() }
    }

    fn blend_pop(&mut self) {
        // SAFETY: see the impl; the core pushed first.
        unsafe { obs_scene_video_render_blend_pop() }
    }

    fn first_item(&mut self, scene: Scene) -> Option<Item> {
        // SAFETY: see the impl.
        non_null(unsafe { obs_scene_video_render_first_item(scene.0) })
    }

    fn next(&mut self, item: Item) -> Option<Item> {
        // SAFETY: see the impl.
        non_null(unsafe { obs_scene_video_render_next(item.0) })
    }

    fn user_visible(&mut self, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_video_render_user_visible(item.0) }
    }

    fn hide_transition_active(&mut self, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_video_render_hide_transition_active(item.0) }
    }

    fn render_item(&mut self, item: Item) {
        // SAFETY: see the impl.
        unsafe { obs_scene_video_render_item(item.0) }
    }

    fn release_removed(&mut self) {
        // SAFETY: see the impl; after the lock is dropped.
        unsafe { obs_scene_video_render_release_removed(self.ctx) }
    }
}

/// `scene_video_render(data, effect)`: hidden (`rust-hidden.d`); the static
/// `scene_video_render()` of `obs-scenes-video-render-fields.c.h`, the
/// scene and group source types' `.video_render`, calls it with release
/// list storage on its own stack. `effect` is unused, as in the original.
///
/// # Safety
/// As the original: `data` is a live scene, on the graphics thread; `ctx`
/// is the adapter's release list storage, unstarted.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_video_render_run(
    ctx: *mut c_void,
    data: *mut c_void,
    _effect: *mut c_void,
) {
    scene_video_render::video_render(&mut Live { ctx }, Scene(data));
}
