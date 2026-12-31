//! `obs_source_create_internal_finalize()`, the hidden wrapper of the
//! static `obs_source_init_finalize()` that `obs_source_create_internal()`
//! calls (no `EXPORT`; hidden through `rust-hidden.d`). Every read and libobs
//! call stays behind the adapters of `obs-source-init-finalize-fields.c.h`;
//! the audio source list goes through its owner, [`AudioSources`].
use core::ffi::c_void;
use core::ptr::NonNull;

use crate::source_init_finalize::{self, SourceInitFinalize};
use obs_core::ffi::source_audio_list::AudioSources;

unsafe extern "C" {
    fn obs_source_init_finalize_output_flags(source: *const c_void) -> u32;
    fn obs_source_init_finalize_is_private(source: *const c_void) -> bool;
    fn obs_source_init_finalize_canvas_insert(source: *mut c_void, canvas: *mut c_void);
    fn obs_source_init_finalize_insert_name(source: *mut c_void);
    fn obs_source_init_finalize_set_weak_canvas(source: *mut c_void, canvas: *mut c_void);
    fn obs_source_init_finalize_insert_uuid(source: *mut c_void);
}

/// The live source and the canvas, as the caller passed them.
struct Live {
    source: *mut c_void,
    canvas: *mut c_void,
}

// Every adapter call below takes the live source (and canvas) the ABI
// caller passed, as the original used them; each adapter is one access of
// them or one call.
impl SourceInitFinalize for Live {
    fn output_flags(&mut self) -> u32 {
        // SAFETY: the live source, through its adapter.
        unsafe { obs_source_init_finalize_output_flags(self.source) }
    }
    fn link_audio_source(&mut self) {
        // SAFETY: the live core and the live, new source, which is on no list;
        // `obs_source_destroy()` takes it off.
        unsafe { AudioSources::lock().link_front(NonNull::new_unchecked(self.source)) };
    }
    fn is_private(&mut self) -> bool {
        // SAFETY: the live source, through its adapter.
        unsafe { obs_source_init_finalize_is_private(self.source) }
    }
    fn canvas_insert(&mut self) {
        // SAFETY: the live source and the caller's canvas, as the original
        // passed them.
        unsafe { obs_source_init_finalize_canvas_insert(self.source, self.canvas) }
    }
    fn insert_name(&mut self) {
        // SAFETY: the live source, through its adapter.
        unsafe { obs_source_init_finalize_insert_name(self.source) }
    }
    fn set_weak_canvas(&mut self) {
        // SAFETY: the live source and the caller's canvas, as the original
        // passed them.
        unsafe { obs_source_init_finalize_set_weak_canvas(self.source, self.canvas) }
    }
    fn insert_uuid(&mut self) {
        // SAFETY: the live source, through its adapter.
        unsafe { obs_source_init_finalize_insert_uuid(self.source) }
    }
}

/// `void obs_source_create_internal_finalize(struct obs_source *source,
/// obs_canvas_t *canvas)`.
///
/// # Safety
/// As the original: `source` is a live, initialized source and `canvas`
/// is the canvas `obs_source_create_internal()` chose (a live canvas when
/// the source requires one).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_create_internal_finalize(
    source: *mut c_void,
    canvas: *mut c_void,
) {
    source_init_finalize::finalize(&mut Live { source, canvas });
}
