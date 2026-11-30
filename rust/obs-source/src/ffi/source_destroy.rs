//! `obs_source_destroy()`, the destroy callback a source's context control
//! runs when its last strong reference goes (declared in `obs-internal.h`
//! without `EXPORT`; hidden through `rust-hidden.d`). Every read, store,
//! lock, list free, log line and libobs call stays behind the adapters of
//! `obs-source-destroy-fields.c.h`, whose queue adapter names the hidden
//! export `obs_source_destroy_defer()` of `ffi::source_destroy_defer`.
use core::ffi::c_void;

use crate::source_destroy::{self, SourceDestroy};

unsafe extern "C" {
    fn obs_source_destroy_valid(source: *mut c_void) -> bool;
    fn obs_source_destroy_set_destroying(source: *mut c_void) -> bool;
    fn obs_source_destroy_log_double_destroy();
    fn obs_source_destroy_output_flags(source: *const c_void) -> u32;
    fn obs_source_destroy_lock_audio_cb(source: *mut c_void);
    fn obs_source_destroy_free_audio_cb_list(source: *mut c_void);
    fn obs_source_destroy_unlock_audio_cb(source: *mut c_void);
    fn obs_source_destroy_lock_caption_cb(source: *mut c_void);
    fn obs_source_destroy_free_caption_cb_list(source: *mut c_void);
    fn obs_source_destroy_unlock_caption_cb(source: *mut c_void);
    fn obs_source_destroy_info_type(source: *const c_void) -> u32;
    fn obs_source_destroy_transition_clear(source: *mut c_void);
    fn obs_source_destroy_lock_audio_sources();
    fn obs_source_destroy_has_prev_next(source: *const c_void) -> bool;
    fn obs_source_destroy_unlink(source: *mut c_void);
    fn obs_source_destroy_has_next(source: *const c_void) -> bool;
    fn obs_source_destroy_link_next_back(source: *mut c_void);
    fn obs_source_destroy_unlock_audio_sources();
    fn obs_source_destroy_has_filter_parent(source: *const c_void) -> bool;
    fn obs_source_destroy_remove_from_parent(source: *mut c_void);
    fn obs_source_destroy_has_filters(source: *const c_void) -> bool;
    fn obs_source_destroy_remove_first_filter(source: *mut c_void);
    fn obs_source_destroy_remove_uuid(source: *mut c_void);
    fn obs_source_destroy_is_private(source: *const c_void) -> bool;
    fn obs_source_destroy_canvas_remove(source: *mut c_void);
    fn obs_source_destroy_remove_name(source: *mut c_void);
    fn obs_source_destroy_has_canvas(source: *const c_void) -> bool;
    fn obs_source_destroy_release_weak_canvas(source: *mut c_void);
    fn obs_source_destroy_clear_canvas(source: *mut c_void);
    fn obs_source_destroy_profiler_remove(source: *mut c_void);
    fn obs_source_destroy_queue_defer(source: *mut c_void);
}

/// The source as the caller passed it.
struct Live {
    source: *mut c_void,
}

// Every adapter call below takes the source the ABI caller passed, as the
// original used it, after the core's validity check (except that check);
// each adapter is one access of it or of the core's audio list, or one
// call.
impl SourceDestroy for Live {
    fn valid(&mut self) -> bool {
        // SAFETY: the live source or NULL, as the caller passed it; the adapter logs and rejects NULL.
        unsafe { obs_source_destroy_valid(self.source) }
    }
    fn set_destroying(&mut self) -> bool {
        // SAFETY: the valid source, through its adapter.
        unsafe { obs_source_destroy_set_destroying(self.source) }
    }
    fn log_double_destroy(&mut self) {
        // SAFETY: one log line.
        unsafe { obs_source_destroy_log_double_destroy() }
    }
    fn output_flags(&mut self) -> u32 {
        // SAFETY: the valid source, through its adapter.
        unsafe { obs_source_destroy_output_flags(self.source) }
    }
    fn lock_audio_cb(&mut self) {
        // SAFETY: the valid source's audio_cb_mutex.
        unsafe { obs_source_destroy_lock_audio_cb(self.source) }
    }
    fn free_audio_cb_list(&mut self) {
        // SAFETY: the valid source's list, under audio_cb_mutex.
        unsafe { obs_source_destroy_free_audio_cb_list(self.source) }
    }
    fn unlock_audio_cb(&mut self) {
        // SAFETY: the mutex the core locked.
        unsafe { obs_source_destroy_unlock_audio_cb(self.source) }
    }
    fn lock_caption_cb(&mut self) {
        // SAFETY: the valid source's caption_cb_mutex.
        unsafe { obs_source_destroy_lock_caption_cb(self.source) }
    }
    fn free_caption_cb_list(&mut self) {
        // SAFETY: the valid source's list, under caption_cb_mutex.
        unsafe { obs_source_destroy_free_caption_cb_list(self.source) }
    }
    fn unlock_caption_cb(&mut self) {
        // SAFETY: the mutex the core locked.
        unsafe { obs_source_destroy_unlock_caption_cb(self.source) }
    }
    fn info_type(&mut self) -> u32 {
        // SAFETY: the valid source, through its adapter.
        unsafe { obs_source_destroy_info_type(self.source) }
    }
    fn transition_clear(&mut self) {
        // SAFETY: the valid source, as the original passed it.
        unsafe { obs_source_destroy_transition_clear(self.source) }
    }
    fn lock_audio_sources(&mut self) {
        // SAFETY: the core's audio_sources_mutex.
        unsafe { obs_source_destroy_lock_audio_sources() }
    }
    fn has_prev_next(&mut self) -> bool {
        // SAFETY: the valid source, under audio_sources_mutex.
        unsafe { obs_source_destroy_has_prev_next(self.source) }
    }
    fn unlink(&mut self) {
        // SAFETY: the valid source and the link the core just checked, under audio_sources_mutex.
        unsafe { obs_source_destroy_unlink(self.source) }
    }
    fn has_next(&mut self) -> bool {
        // SAFETY: the valid source, under audio_sources_mutex.
        unsafe { obs_source_destroy_has_next(self.source) }
    }
    fn link_next_back(&mut self) {
        // SAFETY: the valid source and the non-NULL next source the core just checked, under audio_sources_mutex.
        unsafe { obs_source_destroy_link_next_back(self.source) }
    }
    fn unlock_audio_sources(&mut self) {
        // SAFETY: the mutex the core locked.
        unsafe { obs_source_destroy_unlock_audio_sources() }
    }
    fn has_filter_parent(&mut self) -> bool {
        // SAFETY: the valid source, through its adapter.
        unsafe { obs_source_destroy_has_filter_parent(self.source) }
    }
    fn remove_from_parent(&mut self) {
        // SAFETY: the valid source and the parent the core just checked.
        unsafe { obs_source_destroy_remove_from_parent(self.source) }
    }
    fn has_filters(&mut self) -> bool {
        // SAFETY: the valid source, through its adapter.
        unsafe { obs_source_destroy_has_filters(self.source) }
    }
    fn remove_first_filter(&mut self) {
        // SAFETY: the valid source, whose chain the core just found not empty.
        unsafe { obs_source_destroy_remove_first_filter(self.source) }
    }
    fn remove_uuid(&mut self) {
        // SAFETY: the valid source, through its adapter.
        unsafe { obs_source_destroy_remove_uuid(self.source) }
    }
    fn is_private(&mut self) -> bool {
        // SAFETY: the valid source, through its adapter.
        unsafe { obs_source_destroy_is_private(self.source) }
    }
    fn canvas_remove(&mut self) {
        // SAFETY: the valid source, as the original passed it.
        unsafe { obs_source_destroy_canvas_remove(self.source) }
    }
    fn remove_name(&mut self) {
        // SAFETY: the valid source, through its adapter.
        unsafe { obs_source_destroy_remove_name(self.source) }
    }
    fn has_canvas(&mut self) -> bool {
        // SAFETY: the valid source, through its adapter.
        unsafe { obs_source_destroy_has_canvas(self.source) }
    }
    fn release_weak_canvas(&mut self) {
        // SAFETY: the valid source and the weak canvas the core just checked.
        unsafe { obs_source_destroy_release_weak_canvas(self.source) }
    }
    fn clear_canvas(&mut self) {
        // SAFETY: the valid source, through its adapter.
        unsafe { obs_source_destroy_clear_canvas(self.source) }
    }
    fn profiler_remove(&mut self) {
        // SAFETY: the valid source, as the original passed it.
        unsafe { obs_source_destroy_profiler_remove(self.source) }
    }
    fn queue_defer(&mut self) {
        // SAFETY: the valid source, queued as the original queued it.
        unsafe { obs_source_destroy_queue_defer(self.source) }
    }
}

/// `void obs_source_destroy(struct obs_source *source)`.
///
/// # Safety
/// As the original: `source` is NULL or a live source whose last strong
/// reference went (or that `obs_source_create_internal()` failed to make),
/// with its mutexes, lists and control initialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_destroy(source: *mut c_void) {
    source_destroy::destroy(&mut Live { source });
}
