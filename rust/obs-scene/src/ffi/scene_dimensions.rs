//! `get_scene_dimensions()` over the private adapter
//! `libobs/obs-scenes-scene-dimensions-fields.c.h`, which keeps the item's
//! parent, the scene's group flag and weak canvas reference, the main canvas
//! mix, the weak canvas reads and the scene size callbacks in C. No layout is
//! mirrored: the item, scenes, canvases and mix stay opaque.
use crate::scene_dimensions::{self, Dimensions};
use core::ffi::c_void;
use core::ptr::NonNull;

unsafe extern "C" {
    fn obs_scene_dimensions_parent(item: *const c_void) -> *mut c_void;
    fn obs_scene_dimensions_is_group(scene: *const c_void) -> bool;
    fn obs_scene_dimensions_canvas(scene: *const c_void) -> *mut c_void;
    fn obs_scene_dimensions_canvas_release(weak: *mut c_void);
    fn obs_scene_dimensions_main_mix() -> *const c_void;
    fn obs_scene_dimensions_mix_width(mix: *const c_void) -> u32;
    fn obs_scene_dimensions_mix_height(mix: *const c_void) -> u32;
    fn obs_scene_dimensions_canvas_width(weak: *mut c_void) -> u32;
    fn obs_scene_dimensions_canvas_height(weak: *mut c_void) -> u32;
    fn obs_scene_dimensions_scene_width(scene: *mut c_void) -> u32;
    fn obs_scene_dimensions_scene_height(scene: *mut c_void) -> u32;
}

/// The scene item the caller passed.
#[derive(Clone, Copy)]
struct Item(*const c_void);

/// A non-NULL scene: the item's parent.
#[derive(Clone, Copy)]
struct Scene(NonNull<c_void>);

/// A non-NULL weak canvas reference of this call's own.
struct Canvas(NonNull<c_void>);

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: the reference the adapter's canvas read took, dropped once.
        unsafe { obs_scene_dimensions_canvas_release(self.0.as_ptr()) }
    }
}

/// The main canvas's non-NULL mix.
#[derive(Clone, Copy)]
struct Mix(NonNull<c_void>);

/// The adapter.
struct Live;

fn weak(canvas: &Option<Canvas>) -> *mut c_void {
    canvas
        .as_ref()
        .map_or(core::ptr::null_mut(), |canvas| canvas.0.as_ptr())
}

// SAFETY (every call below): the item is the live scene item the caller
// passed, the scene its parent read from it (live while the item is in it,
// as in the original), the weak reference one this call holds, and the mix the main canvas's, read just before,
// all of a started libobs.
impl Dimensions for Live {
    type Item = Item;
    type Scene = Scene;
    type Canvas = Canvas;
    type Mix = Mix;

    fn parent(&mut self, item: Item) -> Option<Scene> {
        // SAFETY: see the impl.
        NonNull::new(unsafe { obs_scene_dimensions_parent(item.0) }).map(Scene)
    }

    fn is_group(&mut self, scene: Scene) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_dimensions_is_group(scene.0.as_ptr()) }
    }

    fn canvas(&mut self, scene: Scene) -> Option<Canvas> {
        // SAFETY: see the impl.
        NonNull::new(unsafe { obs_scene_dimensions_canvas(scene.0.as_ptr()) }).map(Canvas)
    }

    fn main_mix(&mut self) -> Option<Mix> {
        // SAFETY: see the impl; the adapter checks the main canvas for NULL.
        NonNull::new(unsafe { obs_scene_dimensions_main_mix() }.cast_mut()).map(Mix)
    }

    fn mix_width(&mut self, mix: Mix) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_scene_dimensions_mix_width(mix.0.as_ptr()) }
    }

    fn mix_height(&mut self, mix: Mix) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_scene_dimensions_mix_height(mix.0.as_ptr()) }
    }

    fn canvas_width(&mut self, canvas: Option<Canvas>) -> u32 {
        // SAFETY: see the impl; the adapter takes a strong reference for the
        // read and answers 0 for NULL or a canvas that is gone.
        unsafe { obs_scene_dimensions_canvas_width(weak(&canvas)) }
    }

    fn canvas_height(&mut self, canvas: Option<Canvas>) -> u32 {
        // SAFETY: as in `canvas_width`.
        unsafe { obs_scene_dimensions_canvas_height(weak(&canvas)) }
    }

    fn scene_width(&mut self, scene: Scene) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_scene_dimensions_scene_width(scene.0.as_ptr()) }
    }

    fn scene_height(&mut self, scene: Scene) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_scene_dimensions_scene_height(scene.0.as_ptr()) }
    }
}

/// `get_scene_dimensions(item, x, y)`, the static of `obs-scene.c.h` that
/// its coordinate conversions and `obs_scene_add_internal()` call. Hidden
/// (`rust-hidden.d`), as the C is static.
///
/// # Safety
/// As the original: `item` is a live scene item of a started libobs, and `x`
/// and `y` are writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_dimensions_run(item: *const c_void, x: *mut f32, y: *mut f32) {
    let (cx, cy) = scene_dimensions::scene_dimensions(&mut Live, Item(item));
    // SAFETY: the caller's outputs.
    unsafe {
        x.write(cx);
        y.write(cy);
    }
}
