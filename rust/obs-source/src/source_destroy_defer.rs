//! Safe core of `libobs/obs-source-destroy-defer.c.h`:
//! `obs_source_destroy_defer()`, the deferred half of a source's destroy
//! that `obs_source_destroy()` queues on the destruction task thread. It is
//! hidden (no `EXPORT`); the port is its hidden export.
//!
//! [`destroy_defer`], in the C's order:
//!
//! - `obs_context_wait()`, so a destroy triggered inside a video tick never
//!   frees the source mid-tick;
//! - the `source_destroy` / `destroy` signals;
//! - with `context.data`: the type's `destroy(data)`, then `context.data`
//!   cleared;
//! - one `LOG_DEBUG` line `"%ssource '%s' destroyed"` (`private ` for a
//!   private source);
//! - `audio_monitor_destroy()`, the push-to-talk and push-to-mute hotkeys
//!   and the mute/unmute and monitoring hotkey pairs unregistered;
//! - every cached async frame decref'd, the cache's count read before each;
//! - in the graphics context: the async and previous async texrenders when
//!   set, every async and previous async plane texture (plane by plane),
//!   the filter and colour space texrenders when set;
//! - the audio data planes, the audio input deques, the resampler, the
//!   output and mix buffers and the preload frame freed; a transition
//!   (`info.type`, read now) runs `obs_transition_free()`;
//! - the seven lists freed, the eight mutexes destroyed, `private_settings`
//!   released, `obs_context_data_free()`, the owned `info.id` and
//!   `info.unversioned_id` freed (when `owns_info_id`), then the source.
//!
//! Every read, store, free, log line and call stays C, reached through
//! [`SourceDestroyDefer`] one access at a time.
//!
//! No intentional differences from C.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

/// `MAX_AV_PLANES`.
pub const MAX_AV_PLANES: usize = 8;
/// `MAX_AUDIO_CHANNELS`.
pub const MAX_AUDIO_CHANNELS: usize = 8;
/// `OBS_SOURCE_TYPE_TRANSITION`.
pub const OBS_SOURCE_TYPE_TRANSITION: u32 = 2;

/// What `obs_source_destroy_defer(source)` reads, stores, frees, logs and
/// calls, in the order it does it. The source and everything it owns are
/// the host's; after [`SourceDestroyDefer::free_source`] the source is gone.
pub trait SourceDestroyDefer {
    /// `obs_context_wait(&source->context)`.
    fn context_wait(&mut self);
    /// `obs_source_dosignal(source, "source_destroy", "destroy")`.
    fn signal_destroy(&mut self);
    /// `source->context.data != NULL`, read now.
    fn has_data(&mut self) -> bool;
    /// `source->info.destroy(source->context.data)`.
    fn type_destroy(&mut self);
    /// `source->context.data = NULL`.
    fn clear_data(&mut self);
    /// `blog(LOG_DEBUG, "%ssource '%s' destroyed", source->context.private
    /// ? "private " : "", source->context.name)`.
    fn log_destroyed(&mut self);
    /// `audio_monitor_destroy(source->monitor)`.
    fn monitor_destroy(&mut self);
    /// `obs_hotkey_unregister(source->push_to_talk_key)`.
    fn unregister_push_to_talk(&mut self);
    /// `obs_hotkey_unregister(source->push_to_mute_key)`.
    fn unregister_push_to_mute(&mut self);
    /// `obs_hotkey_pair_unregister(source->mute_unmute_key)`.
    fn unregister_mute_pair(&mut self);
    /// `obs_hotkey_pair_unregister(source->monitor_on_off_key)`.
    fn unregister_monitor_pair(&mut self);
    /// `source->async_cache.num`, read now.
    fn async_cache_num(&mut self) -> usize;
    /// `obs_source_frame_decref(source->async_cache.array[index].frame)`.
    fn decref_cached_frame(&mut self, index: usize);
    /// `gs_enter_context(obs->video.graphics)`.
    fn enter_graphics(&mut self);
    /// `source->async_texrender != NULL`, read now.
    fn has_async_texrender(&mut self) -> bool;
    /// `gs_texrender_destroy(source->async_texrender)`.
    fn destroy_async_texrender(&mut self);
    /// `source->async_prev_texrender != NULL`, read now.
    fn has_async_prev_texrender(&mut self) -> bool;
    /// `gs_texrender_destroy(source->async_prev_texrender)`.
    fn destroy_async_prev_texrender(&mut self);
    /// `gs_texture_destroy(source->async_textures[plane])`.
    fn destroy_async_texture(&mut self, plane: usize);
    /// `gs_texture_destroy(source->async_prev_textures[plane])`.
    fn destroy_async_prev_texture(&mut self, plane: usize);
    /// `source->filter_texrender != NULL`, read now.
    fn has_filter_texrender(&mut self) -> bool;
    /// `gs_texrender_destroy(source->filter_texrender)`.
    fn destroy_filter_texrender(&mut self);
    /// `source->color_space_texrender != NULL`, read now.
    fn has_color_space_texrender(&mut self) -> bool;
    /// `gs_texrender_destroy(source->color_space_texrender)`.
    fn destroy_color_space_texrender(&mut self);
    /// `gs_leave_context()`.
    fn leave_graphics(&mut self);
    /// `bfree(source->audio_data.data[plane])`.
    fn free_audio_data(&mut self, plane: usize);
    /// `deque_free(&source->audio_input_buf[channel])`.
    fn free_audio_input(&mut self, channel: usize);
    /// `audio_resampler_destroy(source->resampler)`.
    fn destroy_resampler(&mut self);
    /// `bfree(source->audio_output_buf[0][0])`.
    fn free_audio_output(&mut self);
    /// `bfree(source->audio_mix_buf[0])`.
    fn free_audio_mix(&mut self);
    /// `obs_source_frame_destroy(source->async_preload_frame)`.
    fn destroy_preload_frame(&mut self);
    /// `source->info.type`, read now.
    fn info_type(&mut self) -> u32;
    /// `obs_transition_free(source)`.
    fn transition_free(&mut self);
    /// `da_free(source->audio_actions)`.
    fn free_audio_actions(&mut self);
    /// `da_free(source->audio_cb_list)`.
    fn free_audio_cb_list(&mut self);
    /// `da_free(source->caption_cb_list)`.
    fn free_caption_cb_list(&mut self);
    /// `da_free(source->async_cache)`.
    fn free_async_cache(&mut self);
    /// `da_free(source->async_frames)`.
    fn free_async_frames(&mut self);
    /// `da_free(source->filters)`.
    fn free_filters(&mut self);
    /// `da_free(source->media_actions)`.
    fn free_media_actions(&mut self);
    /// `pthread_mutex_destroy(&source->filter_mutex)`.
    fn destroy_filter_mutex(&mut self);
    /// `pthread_mutex_destroy(&source->audio_actions_mutex)`.
    fn destroy_audio_actions_mutex(&mut self);
    /// `pthread_mutex_destroy(&source->audio_buf_mutex)`.
    fn destroy_audio_buf_mutex(&mut self);
    /// `pthread_mutex_destroy(&source->audio_cb_mutex)`.
    fn destroy_audio_cb_mutex(&mut self);
    /// `pthread_mutex_destroy(&source->audio_mutex)`.
    fn destroy_audio_mutex(&mut self);
    /// `pthread_mutex_destroy(&source->caption_cb_mutex)`.
    fn destroy_caption_cb_mutex(&mut self);
    /// `pthread_mutex_destroy(&source->async_mutex)`.
    fn destroy_async_mutex(&mut self);
    /// `pthread_mutex_destroy(&source->media_actions_mutex)`.
    fn destroy_media_actions_mutex(&mut self);
    /// `pthread_mutex_destroy(&source->settings_mutex)`.
    fn destroy_settings_mutex(&mut self);
    /// `obs_data_release(source->private_settings)`.
    fn release_private_settings(&mut self);
    /// `obs_context_data_free(&source->context)`.
    fn context_data_free(&mut self);
    /// `source->owns_info_id`, read now.
    fn owns_info_id(&mut self) -> bool;
    /// `bfree((void *)(uintptr_t)source->info.id)`.
    fn free_info_id(&mut self);
    /// `bfree((void *)(uintptr_t)source->info.unversioned_id)`.
    fn free_unversioned_id(&mut self);
    /// `bfree(source)`.
    fn free_source(&mut self);
}

/// `obs_source_destroy_defer(source)`.
pub fn destroy_defer<H: SourceDestroyDefer>(host: &mut H) {
    // prevents the destruction of sources if destroy triggered inside of
    // a video tick call
    host.context_wait();

    host.signal_destroy();

    if host.has_data() {
        host.type_destroy();
        host.clear_data();
    }

    host.log_destroyed();

    host.monitor_destroy();

    host.unregister_push_to_talk();
    host.unregister_push_to_mute();
    host.unregister_mute_pair();
    host.unregister_monitor_pair();

    let mut index: usize = 0;
    while index < host.async_cache_num() {
        host.decref_cached_frame(index);
        index = index.wrapping_add(1);
    }

    host.enter_graphics();
    if host.has_async_texrender() {
        host.destroy_async_texrender();
    }
    if host.has_async_prev_texrender() {
        host.destroy_async_prev_texrender();
    }
    for plane in 0..MAX_AV_PLANES {
        host.destroy_async_texture(plane);
        host.destroy_async_prev_texture(plane);
    }
    if host.has_filter_texrender() {
        host.destroy_filter_texrender();
    }
    if host.has_color_space_texrender() {
        host.destroy_color_space_texrender();
    }
    host.leave_graphics();

    for plane in 0..MAX_AV_PLANES {
        host.free_audio_data(plane);
    }
    for channel in 0..MAX_AUDIO_CHANNELS {
        host.free_audio_input(channel);
    }
    host.destroy_resampler();
    host.free_audio_output();
    host.free_audio_mix();

    host.destroy_preload_frame();

    if host.info_type() == OBS_SOURCE_TYPE_TRANSITION {
        host.transition_free();
    }

    host.free_audio_actions();
    host.free_audio_cb_list();
    host.free_caption_cb_list();
    host.free_async_cache();
    host.free_async_frames();
    host.free_filters();
    host.free_media_actions();
    host.destroy_filter_mutex();
    host.destroy_audio_actions_mutex();
    host.destroy_audio_buf_mutex();
    host.destroy_audio_cb_mutex();
    host.destroy_audio_mutex();
    host.destroy_caption_cb_mutex();
    host.destroy_async_mutex();
    host.destroy_media_actions_mutex();
    host.destroy_settings_mutex();
    host.release_private_settings();
    host.context_data_free();

    if host.owns_info_id() {
        host.free_info_id();
        host.free_unversioned_id();
    }

    host.free_source();
}
