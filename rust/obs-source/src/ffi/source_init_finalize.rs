//! `obs_source_create_internal_finalize()`, the hidden wrapper of the
//! static `obs_source_init_finalize()` that `obs_source_create_internal()`
//! calls (no `EXPORT`; hidden through `rust-hidden.d`). Every read, list
//! link, mutex call and libobs call stays behind the adapters of
//! `obs-source-init-finalize-fields.c.h`.
use core::ffi::c_void;

use crate::source_init_finalize::{self, SourceInitFinalize};

unsafe extern "C" {
    fn obs_source_init_finalize_output_flags(source: *const c_void) -> u32;
    fn obs_source_init_finalize_lock_audio_sources();
    fn obs_source_init_finalize_set_next_to_first(source: *mut c_void);
    fn obs_source_init_finalize_set_prev_next_to_head(source: *mut c_void);
    fn obs_source_init_finalize_has_first() -> bool;
    fn obs_source_init_finalize_link_first_back(source: *mut c_void);
    fn obs_source_init_finalize_set_first(source: *mut c_void);
    fn obs_source_init_finalize_unlock_audio_sources();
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
// them or of the core's audio list, or one call.
impl SourceInitFinalize for Live {
    fn output_flags(&mut self) -> u32 {
        // SAFETY: the live source, through its adapter.
        unsafe { obs_source_init_finalize_output_flags(self.source) }
    }
    fn lock_audio_sources(&mut self) {
        // SAFETY: the core's audio_sources_mutex, through its adapter.
        unsafe { obs_source_init_finalize_lock_audio_sources() }
    }
    fn set_next_to_first(&mut self) {
        // SAFETY: the live source, under audio_sources_mutex.
        unsafe { obs_source_init_finalize_set_next_to_first(self.source) }
    }
    fn set_prev_next_to_head(&mut self) {
        // SAFETY: the live source, under audio_sources_mutex.
        unsafe { obs_source_init_finalize_set_prev_next_to_head(self.source) }
    }
    fn has_first(&mut self) -> bool {
        // SAFETY: the core's list head, under audio_sources_mutex.
        unsafe { obs_source_init_finalize_has_first() }
    }
    fn link_first_back(&mut self) {
        // SAFETY: the live source and the non-NULL head the core just
        // checked, under audio_sources_mutex.
        unsafe { obs_source_init_finalize_link_first_back(self.source) }
    }
    fn set_first(&mut self) {
        // SAFETY: the live source, under audio_sources_mutex.
        unsafe { obs_source_init_finalize_set_first(self.source) }
    }
    fn unlock_audio_sources(&mut self) {
        // SAFETY: the mutex the core locked, through its adapter.
        unsafe { obs_source_init_finalize_unlock_audio_sources() }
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
