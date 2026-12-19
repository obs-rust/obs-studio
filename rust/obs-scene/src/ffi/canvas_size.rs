//! The weak canvas size reads over the private adapter
//! `libobs/obs-scenes-canvas-size-fields.c.h`, which keeps
//! `obs_weak_canvas_get_canvas()`, `obs_canvas_release()` and the canvas's
//! `ovi` base size in C. No layout is mirrored: the canvas and its weak
//! reference stay opaque. A NULL reference is passed through, as in the
//! original (`obs_weak_canvas_get_canvas()` answers NULL for it).
use core::ffi::c_void;
use core::ptr::NonNull;

use crate::canvas_size::{self, CanvasSize};

unsafe extern "C" {
    fn obs_scene_canvas_size_upgrade(weak: *mut c_void) -> *mut c_void;
    fn obs_scene_canvas_size_base_width(canvas: *const c_void) -> u32;
    fn obs_scene_canvas_size_base_height(canvas: *const c_void) -> u32;
    fn obs_scene_canvas_size_release(canvas: *mut c_void);
}

/// The weak canvas reference the caller passed.
#[derive(Clone, Copy)]
struct Weak(*mut c_void);

/// A strong canvas reference [`Live::upgrade`] took.
#[derive(Clone, Copy)]
struct Canvas(NonNull<c_void>);

/// The adapter.
struct Live;

// SAFETY (every call below): the weak reference is the one the caller
// passed, of a started libobs, and the canvas is the live one its upgrade
// answered, held until the release, as in the original.
impl CanvasSize for Live {
    type Weak = Weak;
    type Canvas = Canvas;

    fn upgrade(&mut self, weak: Weak) -> Option<Canvas> {
        // SAFETY: see the impl.
        NonNull::new(unsafe { obs_scene_canvas_size_upgrade(weak.0) }).map(Canvas)
    }

    fn base_width(&mut self, canvas: Canvas) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_scene_canvas_size_base_width(canvas.0.as_ptr()) }
    }

    fn base_height(&mut self, canvas: Canvas) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_scene_canvas_size_base_height(canvas.0.as_ptr()) }
    }

    fn release(&mut self, canvas: Canvas) {
        // SAFETY: see the impl; the reference is released once.
        unsafe { obs_scene_canvas_size_release(canvas.0.as_ptr()) }
    }
}

/// `canvas_getwidth(weak)`, the static of `obs-scenes-canvas-size.c.h`.
/// Hidden (`rust-hidden.d`), as the C is static.
///
/// # Safety
/// As the original: `weak` is NULL or a weak canvas reference of a started
/// libobs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_canvas_width_run(weak: *mut c_void) -> u32 {
    canvas_size::canvas_width(&mut Live, Weak(weak))
}

/// `canvas_getheight(weak)`. Hidden, as the C is static.
///
/// # Safety
/// As [`obs_scene_canvas_width_run`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_canvas_height_run(weak: *mut c_void) -> u32 {
    canvas_size::canvas_height(&mut Live, Weak(weak))
}
