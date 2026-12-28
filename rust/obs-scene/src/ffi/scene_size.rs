//! `scene_getwidth` and `scene_getheight`, the `get_width` and `get_height`
//! callbacks of `scene_info` and `group_info`, over the private adapter
//! `libobs/obs-scene-size-fields.c.h`, which keeps the scene's fields, the
//! atomic size loads, the weak canvas read (`canvas_getwidth()` /
//! `canvas_getheight()`) and the main canvas mix in C. No layout is mirrored.
use crate::scene_size::{self, Axis, Size};
use core::ffi::c_void;
use core::ptr::NonNull;

unsafe extern "C" {
    fn obs_scene_size_custom(scene: *mut c_void) -> bool;
    fn obs_scene_size_load_cx(scene: *mut c_void) -> u32;
    fn obs_scene_size_load_cy(scene: *mut c_void) -> u32;
    fn obs_scene_size_canvas(scene: *mut c_void) -> *mut c_void;
    fn obs_scene_size_canvas_release(weak: *mut c_void);
    fn obs_scene_size_canvas_width(weak: *mut c_void) -> u32;
    fn obs_scene_size_canvas_height(weak: *mut c_void) -> u32;
    fn obs_scene_size_main_mix() -> bool;
    fn obs_scene_size_main_width() -> u32;
    fn obs_scene_size_main_height() -> u32;
}

/// A non-NULL weak canvas reference of this call's own.
struct Canvas(NonNull<c_void>);

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: the reference the adapter's canvas read took, dropped once.
        unsafe { obs_scene_size_canvas_release(self.0.as_ptr()) }
    }
}

/// One call's scene (the source type's data), passed through as given.
struct Libobs {
    scene: *mut c_void,
}

impl Size for Libobs {
    type Canvas = Canvas;

    fn custom_size(&mut self) -> bool {
        // SAFETY: the source type's data, a live scene for the call.
        unsafe { obs_scene_size_custom(self.scene) }
    }

    fn stored(&mut self, axis: Axis) -> u32 {
        // SAFETY: as in `custom_size`; the loads are atomic.
        unsafe {
            match axis {
                Axis::Width => obs_scene_size_load_cx(self.scene),
                Axis::Height => obs_scene_size_load_cy(self.scene),
            }
        }
    }

    fn canvas(&mut self) -> Option<Canvas> {
        // SAFETY: a live scene, whose source outlives it.
        NonNull::new(unsafe { obs_scene_size_canvas(self.scene) }).map(Canvas)
    }

    fn canvas_base(&mut self, canvas: Canvas, axis: Axis) -> u32 {
        // SAFETY: this call's own weak canvas reference; the adapter takes a
        // strong reference for the read and answers 0 when there is no canvas.
        unsafe {
            match axis {
                Axis::Width => obs_scene_size_canvas_width(canvas.0.as_ptr()),
                Axis::Height => obs_scene_size_canvas_height(canvas.0.as_ptr()),
            }
        }
    }

    fn main_mix(&mut self) -> bool {
        // SAFETY: reads the core's main canvas, which lives while libobs is
        // started, as the original does.
        unsafe { obs_scene_size_main_mix() }
    }

    fn main_base(&mut self, axis: Axis) -> u32 {
        // SAFETY: only after `main_mix` answered true, as in the original;
        // the adapter reads the mix again, as the original does.
        unsafe {
            match axis {
                Axis::Width => obs_scene_size_main_width(),
                Axis::Height => obs_scene_size_main_height(),
            }
        }
    }
}

/// `scene_getwidth(data)`, the `get_width` of `scene_info` and `group_info`.
/// Hidden (`rust-hidden.d`), as the C is not `EXPORT`.
///
/// # Safety
/// As the original: `data` is a live scene (the source type's data) of a
/// started libobs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn scene_getwidth(data: *mut c_void) -> u32 {
    scene_size::scene_size(&mut Libobs { scene: data }, Axis::Width)
}

/// `scene_getheight(data)`, the `get_height` of `scene_info` and
/// `group_info`. Hidden (`rust-hidden.d`), as the C is not `EXPORT`.
///
/// # Safety
/// As [`scene_getwidth`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn scene_getheight(data: *mut c_void) -> u32 {
    scene_size::scene_size(&mut Libobs { scene: data }, Axis::Height)
}
