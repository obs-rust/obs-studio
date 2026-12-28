//! `obs_source_destroy_defer()`, the deferred half of a source's destroy
//! that `obs_source_destroy()` queues on the destruction thread (hidden, no
//! `EXPORT`; hidden through `rust-hidden.d`). Every read, store, free, log
//! line and libobs call stays behind the adapters of
//! `obs-source-destroy-defer-fields.c.h`, except the async frames, which
//! [`super::async_frames`] owns (#7690).
use core::ffi::c_void;

use super::async_frames::{AsyncFrames, Source};
use crate::source_destroy_defer::{self, SourceDestroyDefer};

unsafe extern "C" {
    fn obs_source_destroy_defer_context_wait(source: *mut c_void);
    fn obs_source_destroy_defer_signal_destroy(source: *mut c_void);
    fn obs_source_destroy_defer_has_data(source: *const c_void) -> bool;
    fn obs_source_destroy_defer_type_destroy(source: *mut c_void);
    fn obs_source_destroy_defer_clear_data(source: *mut c_void);
    fn obs_source_destroy_defer_log_destroyed(source: *const c_void);
    fn obs_source_destroy_defer_monitor_destroy(source: *mut c_void);
    fn obs_source_destroy_defer_unregister_push_to_talk(source: *mut c_void);
    fn obs_source_destroy_defer_unregister_push_to_mute(source: *mut c_void);
    fn obs_source_destroy_defer_unregister_mute_pair(source: *mut c_void);
    fn obs_source_destroy_defer_unregister_monitor_pair(source: *mut c_void);
    fn obs_source_destroy_defer_enter_graphics();
    fn obs_source_destroy_defer_has_async_texrender(source: *const c_void) -> bool;
    fn obs_source_destroy_defer_destroy_async_texrender(source: *mut c_void);
    fn obs_source_destroy_defer_has_async_prev_texrender(source: *const c_void) -> bool;
    fn obs_source_destroy_defer_destroy_async_prev_texrender(source: *mut c_void);
    fn obs_source_destroy_defer_destroy_async_texture(source: *mut c_void, plane: usize);
    fn obs_source_destroy_defer_destroy_async_prev_texture(source: *mut c_void, plane: usize);
    fn obs_source_destroy_defer_has_filter_texrender(source: *const c_void) -> bool;
    fn obs_source_destroy_defer_destroy_filter_texrender(source: *mut c_void);
    fn obs_source_destroy_defer_has_color_space_texrender(source: *const c_void) -> bool;
    fn obs_source_destroy_defer_destroy_color_space_texrender(source: *mut c_void);
    fn obs_source_destroy_defer_leave_graphics();
    fn obs_source_destroy_defer_free_audio_data(source: *mut c_void, plane: usize);
    fn obs_source_destroy_defer_free_audio_input(source: *mut c_void, channel: usize);
    fn obs_source_destroy_defer_destroy_resampler(source: *mut c_void);
    fn obs_source_destroy_defer_free_audio_output(source: *mut c_void);
    fn obs_source_destroy_defer_free_audio_mix(source: *mut c_void);
    fn obs_source_destroy_defer_destroy_preload_frame(source: *mut c_void);
    fn obs_source_destroy_defer_info_type(source: *const c_void) -> u32;
    fn obs_source_destroy_defer_transition_free(source: *mut c_void);
    fn obs_source_destroy_defer_free_audio_actions(source: *mut c_void);
    fn obs_source_destroy_defer_free_audio_cb_list(source: *mut c_void);
    fn obs_source_destroy_defer_free_caption_cb_list(source: *mut c_void);
    fn obs_source_destroy_defer_free_filters(source: *mut c_void);
    fn obs_source_destroy_defer_free_media_actions(source: *mut c_void);
    fn obs_source_destroy_defer_destroy_filter_mutex(source: *mut c_void);
    fn obs_source_destroy_defer_destroy_audio_actions_mutex(source: *mut c_void);
    fn obs_source_destroy_defer_destroy_audio_buf_mutex(source: *mut c_void);
    fn obs_source_destroy_defer_destroy_audio_cb_mutex(source: *mut c_void);
    fn obs_source_destroy_defer_destroy_audio_mutex(source: *mut c_void);
    fn obs_source_destroy_defer_destroy_caption_cb_mutex(source: *mut c_void);
    fn obs_source_destroy_defer_destroy_async_mutex(source: *mut c_void);
    fn obs_source_destroy_defer_destroy_media_actions_mutex(source: *mut c_void);
    fn obs_source_destroy_defer_destroy_settings_mutex(source: *mut c_void);
    fn obs_source_destroy_defer_release_private_settings(source: *mut c_void);
    fn obs_source_destroy_defer_context_data_free(source: *mut c_void);
    fn obs_source_destroy_defer_owns_info_id(source: *const c_void) -> bool;
    fn obs_source_destroy_defer_free_info_id(source: *mut c_void);
    fn obs_source_destroy_defer_free_unversioned_id(source: *mut c_void);
    fn obs_source_destroy_defer_free_source(source: *mut c_void);
}

/// The source as the queue passed it.
struct Live {
    source: *mut c_void,
}

impl Live {
    /// The source's async frames. No lock, as in the C: nothing else can
    /// reach a source in its destroy.
    fn frames(&self) -> Option<AsyncFrames> {
        // SAFETY: the valid source the queue passed, which only this thread
        // still uses.
        unsafe { Source::new(self.source).map(|source| AsyncFrames::held(source)) }
    }
}

// Every adapter call below takes the source the queue passed, as the
// original used it; each adapter is one access of it or of the core's
// graphics context, or one call. The core frees the source last.
impl SourceDestroyDefer for Live {
    fn context_wait(&mut self) {
        // SAFETY: the valid source's context, as the original waited on it.
        unsafe { obs_source_destroy_defer_context_wait(self.source) }
    }
    fn signal_destroy(&mut self) {
        // SAFETY: the valid source, as the original signalled it.
        unsafe { obs_source_destroy_defer_signal_destroy(self.source) }
    }
    fn has_data(&mut self) -> bool {
        // SAFETY: the valid source, through its adapter.
        unsafe { obs_source_destroy_defer_has_data(self.source) }
    }
    fn type_destroy(&mut self) {
        // SAFETY: the valid source, whose data the core just found set.
        unsafe { obs_source_destroy_defer_type_destroy(self.source) }
    }
    fn clear_data(&mut self) {
        // SAFETY: the valid source, through its adapter.
        unsafe { obs_source_destroy_defer_clear_data(self.source) }
    }
    fn log_destroyed(&mut self) {
        // SAFETY: the valid source's privacy and name, in one log line.
        unsafe { obs_source_destroy_defer_log_destroyed(self.source) }
    }
    fn monitor_destroy(&mut self) {
        // SAFETY: the valid source's monitor, as the original destroyed it.
        unsafe { obs_source_destroy_defer_monitor_destroy(self.source) }
    }
    fn unregister_push_to_talk(&mut self) {
        // SAFETY: the valid source's hotkey id.
        unsafe { obs_source_destroy_defer_unregister_push_to_talk(self.source) }
    }
    fn unregister_push_to_mute(&mut self) {
        // SAFETY: the valid source's hotkey id.
        unsafe { obs_source_destroy_defer_unregister_push_to_mute(self.source) }
    }
    fn unregister_mute_pair(&mut self) {
        // SAFETY: the valid source's hotkey pair id.
        unsafe { obs_source_destroy_defer_unregister_mute_pair(self.source) }
    }
    fn unregister_monitor_pair(&mut self) {
        // SAFETY: the valid source's hotkey pair id.
        unsafe { obs_source_destroy_defer_unregister_monitor_pair(self.source) }
    }
    fn async_cache_num(&mut self) -> usize {
        self.frames().map_or(0, |frames| frames.cached())
    }
    fn decref_cached_frame(&mut self, index: usize) {
        if let Some(frame) = self.frames().and_then(|frames| frames.entry_frame(index)) {
            // SAFETY: the entry's own reference. The core visits each entry
            // once and then frees the cache's array, and nothing else reaches
            // a source in its destroy.
            unsafe { frame.release() };
        }
    }
    fn enter_graphics(&mut self) {
        // SAFETY: the core's graphics context.
        unsafe { obs_source_destroy_defer_enter_graphics() }
    }
    fn has_async_texrender(&mut self) -> bool {
        // SAFETY: the valid source, through its adapter.
        unsafe { obs_source_destroy_defer_has_async_texrender(self.source) }
    }
    fn destroy_async_texrender(&mut self) {
        // SAFETY: the valid source's texrender the core just found set, in the graphics context.
        unsafe { obs_source_destroy_defer_destroy_async_texrender(self.source) }
    }
    fn has_async_prev_texrender(&mut self) -> bool {
        // SAFETY: the valid source, through its adapter.
        unsafe { obs_source_destroy_defer_has_async_prev_texrender(self.source) }
    }
    fn destroy_async_prev_texrender(&mut self) {
        // SAFETY: the valid source's texrender the core just found set, in the graphics context.
        unsafe { obs_source_destroy_defer_destroy_async_prev_texrender(self.source) }
    }
    fn destroy_async_texture(&mut self, plane: usize) {
        // SAFETY: the valid source and a plane under MAX_AV_PLANES, in the graphics context.
        unsafe { obs_source_destroy_defer_destroy_async_texture(self.source, plane) }
    }
    fn destroy_async_prev_texture(&mut self, plane: usize) {
        // SAFETY: the valid source and a plane under MAX_AV_PLANES, in the graphics context.
        unsafe { obs_source_destroy_defer_destroy_async_prev_texture(self.source, plane) }
    }
    fn has_filter_texrender(&mut self) -> bool {
        // SAFETY: the valid source, through its adapter.
        unsafe { obs_source_destroy_defer_has_filter_texrender(self.source) }
    }
    fn destroy_filter_texrender(&mut self) {
        // SAFETY: the valid source's texrender the core just found set, in the graphics context.
        unsafe { obs_source_destroy_defer_destroy_filter_texrender(self.source) }
    }
    fn has_color_space_texrender(&mut self) -> bool {
        // SAFETY: the valid source, through its adapter.
        unsafe { obs_source_destroy_defer_has_color_space_texrender(self.source) }
    }
    fn destroy_color_space_texrender(&mut self) {
        // SAFETY: the valid source's texrender the core just found set, in the graphics context.
        unsafe { obs_source_destroy_defer_destroy_color_space_texrender(self.source) }
    }
    fn leave_graphics(&mut self) {
        // SAFETY: the graphics context the core entered.
        unsafe { obs_source_destroy_defer_leave_graphics() }
    }
    fn free_audio_data(&mut self, plane: usize) {
        // SAFETY: the valid source and a plane under MAX_AV_PLANES.
        unsafe { obs_source_destroy_defer_free_audio_data(self.source, plane) }
    }
    fn free_audio_input(&mut self, channel: usize) {
        // SAFETY: the valid source and a channel under MAX_AUDIO_CHANNELS.
        unsafe { obs_source_destroy_defer_free_audio_input(self.source, channel) }
    }
    fn destroy_resampler(&mut self) {
        // SAFETY: the valid source's resampler, as the original destroyed it.
        unsafe { obs_source_destroy_defer_destroy_resampler(self.source) }
    }
    fn free_audio_output(&mut self) {
        // SAFETY: the valid source's buffer, as the original freed it.
        unsafe { obs_source_destroy_defer_free_audio_output(self.source) }
    }
    fn free_audio_mix(&mut self) {
        // SAFETY: the valid source's buffer, as the original freed it.
        unsafe { obs_source_destroy_defer_free_audio_mix(self.source) }
    }
    fn destroy_preload_frame(&mut self) {
        // SAFETY: the valid source's preload frame, as the original destroyed it.
        unsafe { obs_source_destroy_defer_destroy_preload_frame(self.source) }
    }
    fn info_type(&mut self) -> u32 {
        // SAFETY: the valid source, through its adapter.
        unsafe { obs_source_destroy_defer_info_type(self.source) }
    }
    fn transition_free(&mut self) {
        // SAFETY: the valid transition, as the original passed it.
        unsafe { obs_source_destroy_defer_transition_free(self.source) }
    }
    fn free_audio_actions(&mut self) {
        // SAFETY: the valid source's list.
        unsafe { obs_source_destroy_defer_free_audio_actions(self.source) }
    }
    fn free_audio_cb_list(&mut self) {
        // SAFETY: the valid source's list.
        unsafe { obs_source_destroy_defer_free_audio_cb_list(self.source) }
    }
    fn free_caption_cb_list(&mut self) {
        // SAFETY: the valid source's list.
        unsafe { obs_source_destroy_defer_free_caption_cb_list(self.source) }
    }
    fn free_async_cache(&mut self) {
        if let Some(frames) = self.frames() {
            frames.free_cache_array();
        }
    }
    fn free_async_frames(&mut self) {
        if let Some(frames) = self.frames() {
            frames.free_queue_array();
        }
    }
    fn free_filters(&mut self) {
        // SAFETY: the valid source's list.
        unsafe { obs_source_destroy_defer_free_filters(self.source) }
    }
    fn free_media_actions(&mut self) {
        // SAFETY: the valid source's list.
        unsafe { obs_source_destroy_defer_free_media_actions(self.source) }
    }
    fn destroy_filter_mutex(&mut self) {
        // SAFETY: the valid source's mutex, held by no one now.
        unsafe { obs_source_destroy_defer_destroy_filter_mutex(self.source) }
    }
    fn destroy_audio_actions_mutex(&mut self) {
        // SAFETY: the valid source's mutex, held by no one now.
        unsafe { obs_source_destroy_defer_destroy_audio_actions_mutex(self.source) }
    }
    fn destroy_audio_buf_mutex(&mut self) {
        // SAFETY: the valid source's mutex, held by no one now.
        unsafe { obs_source_destroy_defer_destroy_audio_buf_mutex(self.source) }
    }
    fn destroy_audio_cb_mutex(&mut self) {
        // SAFETY: the valid source's mutex, held by no one now.
        unsafe { obs_source_destroy_defer_destroy_audio_cb_mutex(self.source) }
    }
    fn destroy_audio_mutex(&mut self) {
        // SAFETY: the valid source's mutex, held by no one now.
        unsafe { obs_source_destroy_defer_destroy_audio_mutex(self.source) }
    }
    fn destroy_caption_cb_mutex(&mut self) {
        // SAFETY: the valid source's mutex, held by no one now.
        unsafe { obs_source_destroy_defer_destroy_caption_cb_mutex(self.source) }
    }
    fn destroy_async_mutex(&mut self) {
        // SAFETY: the valid source's mutex, held by no one now.
        unsafe { obs_source_destroy_defer_destroy_async_mutex(self.source) }
    }
    fn destroy_media_actions_mutex(&mut self) {
        // SAFETY: the valid source's mutex, held by no one now.
        unsafe { obs_source_destroy_defer_destroy_media_actions_mutex(self.source) }
    }
    fn destroy_settings_mutex(&mut self) {
        // SAFETY: the valid source's mutex, held by no one now.
        unsafe { obs_source_destroy_defer_destroy_settings_mutex(self.source) }
    }
    fn release_private_settings(&mut self) {
        // SAFETY: the valid source's settings reference.
        unsafe { obs_source_destroy_defer_release_private_settings(self.source) }
    }
    fn context_data_free(&mut self) {
        // SAFETY: the valid source's context, as the original freed it.
        unsafe { obs_source_destroy_defer_context_data_free(self.source) }
    }
    fn owns_info_id(&mut self) -> bool {
        // SAFETY: the valid source, through its adapter.
        unsafe { obs_source_destroy_defer_owns_info_id(self.source) }
    }
    fn free_info_id(&mut self) {
        // SAFETY: the valid source's own id copy, as the core just found.
        unsafe { obs_source_destroy_defer_free_info_id(self.source) }
    }
    fn free_unversioned_id(&mut self) {
        // SAFETY: the valid source's own id copy, as the core just found.
        unsafe { obs_source_destroy_defer_free_unversioned_id(self.source) }
    }
    fn free_source(&mut self) {
        // SAFETY: the valid source, freed last; the core does not touch it again.
        unsafe { obs_source_destroy_defer_free_source(self.source) }
    }
}

/// `void obs_source_destroy_defer(struct obs_source *source)`.
///
/// # Safety
/// As the original: `source` is a live source that `obs_source_destroy()`
/// queued on the destruction thread, with its mutexes, lists and context
/// initialized; it is freed and must not be used afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_destroy_defer(source: *mut c_void) {
    source_destroy_defer::destroy_defer(&mut Live { source });
}
