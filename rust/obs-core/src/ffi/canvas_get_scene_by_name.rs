//! C ABI for `obs_canvas_get_scene_by_name()` over C-owned source lookup,
//! scene conversion and source release (`libobs/obs-canvas-get-scene-by-name-fields.c.h`).
use crate::canvas_get_scene_by_name::{self, Host};
use core::ffi::{c_char, c_void};
use core::ptr::{self, NonNull};

unsafe extern "C" {
    fn obs_canvas_get_scene_by_name_source(canvas: *mut c_void, name: *const c_char)
    -> *mut c_void;
    fn obs_canvas_get_scene_by_name_from_source(source: *const c_void) -> *mut c_void;
    fn obs_canvas_get_scene_by_name_release_source(source: *mut c_void);
}

struct Live;

impl Host for Live {
    type Canvas = *mut c_void;
    type Name = *const c_char;
    type Source = NonNull<c_void>;
    type Scene = NonNull<c_void>;

    fn get_source_by_name(
        &mut self,
        canvas: Self::Canvas,
        name: Self::Name,
    ) -> Option<Self::Source> {
        // SAFETY: the entry point borrows `canvas` and `name` under the same
        // contract as `obs_canvas_get_source_by_name()`, which returns NULL or
        // a newly retained strong source reference.
        NonNull::new(unsafe { obs_canvas_get_scene_by_name_source(canvas, name) })
    }

    fn scene_from_source(&mut self, source: Option<Self::Source>) -> Option<Self::Scene> {
        let ptr = source.map_or(ptr::null(), |s| s.as_ptr().cast_const());
        // SAFETY: `source` is either NULL or the retained reference just
        // returned by `get_source_by_name()`.
        NonNull::new(unsafe { obs_canvas_get_scene_by_name_from_source(ptr) })
    }

    fn release_source(&mut self, source: Option<Self::Source>) {
        let ptr = source.map_or(ptr::null_mut(), NonNull::as_ptr);
        // SAFETY: `source` is either NULL (no-op) or the retained reference
        // from `get_source_by_name()`, released once on failed conversion.
        unsafe { obs_canvas_get_scene_by_name_release_source(ptr) };
    }
}

/// Look up a scene by name on `canvas`, returning a retained reference or NULL.
/// `EXPORT` in `obs.h` (`rust-exports.d`).
///
/// # Safety
/// `canvas` and `name` must satisfy the same lifetime and synchronization
/// contracts as `obs_canvas_get_source_by_name()`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_canvas_get_scene_by_name(
    canvas: *mut c_void,
    name: *const c_char,
) -> *mut c_void {
    canvas_get_scene_by_name::get_scene_by_name(&mut Live, canvas, name)
        .map_or(ptr::null_mut(), NonNull::as_ptr)
}
