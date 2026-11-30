//! Safe core of `libobs/obs-source-destroy.c.h`: `obs_source_destroy()`,
//! the destroy callback a source's context control runs when its last
//! strong reference goes (`obs_source_release()`), and the failure path of
//! `obs_source_create_internal()`. It is declared in `obs-internal.h`
//! without `EXPORT`; the port is its hidden export.
//!
//! [`destroy`], in the C's order:
//!
//! - an invalid (NULL) source returns, logged by `obs_source_valid()`;
//! - `destroying` is set atomically; when it already was `true` the second
//!   destroy logs `Double destroy just occurred. ...` at `LOG_ERROR` and
//!   returns;
//! - an audio source (`OBS_SOURCE_AUDIO` in `info.output_flags`) frees its
//!   `audio_cb_list` under `audio_cb_mutex`; every source frees its
//!   `caption_cb_list` under `caption_cb_mutex`;
//! - a transition (`info.type`) runs `obs_transition_clear()`;
//! - under `audio_sources_mutex`, a source on the audio source list (its
//!   `prev_next_audio_source` set) is unlinked: the previous link takes its
//!   `next_audio_source`, and that next source, when there is one, points
//!   back at the previous link;
//! - a filter with a parent leaves the parent's chain without a release
//!   (`obs_source_filter_remove_refless()`), then the source's own filters
//!   are removed, the first one each time, until none are left;
//! - the source leaves the UUID list; a public source leaves its canvas
//!   when its type requires one (the flags read again), else the public
//!   name list; a private source with a canvas releases its weak canvas and
//!   clears it;
//! - `source_profiler_remove_source()`, then `obs_source_destroy_defer()`
//!   (the Rust export of [`crate::source_destroy_defer`], #6001) is queued
//!   on the destruction task thread.
//!
//! Every read, store, lock, free, log line and call stays C, reached
//! through [`SourceDestroy`] one access at a time.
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

/// `OBS_SOURCE_AUDIO`.
pub const OBS_SOURCE_AUDIO: u32 = 1 << 1;
/// `OBS_SOURCE_REQUIRES_CANVAS`.
pub const OBS_SOURCE_REQUIRES_CANVAS: u32 = 1 << 17;
/// `OBS_SOURCE_TYPE_TRANSITION`.
pub const OBS_SOURCE_TYPE_TRANSITION: u32 = 2;

/// What `obs_source_destroy(source)` reads, stores, locks, frees, logs and
/// calls, in the order it does it. The source, its lists and the core's
/// are the host's.
pub trait SourceDestroy {
    /// `obs_source_valid(source, "obs_source_destroy")`: false (and a debug
    /// line) for a NULL source.
    fn valid(&mut self) -> bool;
    /// `os_atomic_set_long(&source->destroying, true) == true`: whether the
    /// source was already being destroyed.
    fn set_destroying(&mut self) -> bool;
    /// `blog(LOG_ERROR, "Double destroy just occurred. ...")`.
    fn log_double_destroy(&mut self);
    /// `source->info.output_flags`, read now.
    fn output_flags(&mut self) -> u32;
    /// `pthread_mutex_lock(&source->audio_cb_mutex)`.
    fn lock_audio_cb(&mut self);
    /// `da_free(source->audio_cb_list)`.
    fn free_audio_cb_list(&mut self);
    /// `pthread_mutex_unlock(&source->audio_cb_mutex)`.
    fn unlock_audio_cb(&mut self);
    /// `pthread_mutex_lock(&source->caption_cb_mutex)`.
    fn lock_caption_cb(&mut self);
    /// `da_free(source->caption_cb_list)`.
    fn free_caption_cb_list(&mut self);
    /// `pthread_mutex_unlock(&source->caption_cb_mutex)`.
    fn unlock_caption_cb(&mut self);
    /// `source->info.type`, read now.
    fn info_type(&mut self) -> u32;
    /// `obs_transition_clear(source)`.
    fn transition_clear(&mut self);
    /// `pthread_mutex_lock(&obs->data.audio_sources_mutex)`.
    fn lock_audio_sources(&mut self);
    /// `source->prev_next_audio_source != NULL`, read now.
    fn has_prev_next(&mut self) -> bool;
    /// `*source->prev_next_audio_source = source->next_audio_source`.
    fn unlink(&mut self);
    /// `source->next_audio_source != NULL`, read now.
    fn has_next(&mut self) -> bool;
    /// `source->next_audio_source->prev_next_audio_source =
    /// source->prev_next_audio_source`.
    fn link_next_back(&mut self);
    /// `pthread_mutex_unlock(&obs->data.audio_sources_mutex)`.
    fn unlock_audio_sources(&mut self);
    /// `source->filter_parent != NULL`, read now.
    fn has_filter_parent(&mut self) -> bool;
    /// `obs_source_filter_remove_refless(source->filter_parent, source)`.
    fn remove_from_parent(&mut self);
    /// `source->filters.num != 0`, read now.
    fn has_filters(&mut self) -> bool;
    /// `obs_source_filter_remove(source, source->filters.array[0])`.
    fn remove_first_filter(&mut self);
    /// `obs_context_data_remove_uuid(&source->context,
    /// &obs->data.sources_mutex, &obs->data.sources)`.
    fn remove_uuid(&mut self);
    /// `source->context.private`, read now.
    fn is_private(&mut self) -> bool;
    /// `obs_canvas_remove_source(source)`.
    fn canvas_remove(&mut self);
    /// `obs_context_data_remove_name(&source->context,
    /// &obs->data.sources_mutex, &obs->data.public_sources)`.
    fn remove_name(&mut self);
    /// `source->canvas != NULL`, read now.
    fn has_canvas(&mut self) -> bool;
    /// `obs_weak_canvas_release(source->canvas)`.
    fn release_weak_canvas(&mut self);
    /// `source->canvas = NULL`.
    fn clear_canvas(&mut self);
    /// `source_profiler_remove_source(source)`.
    fn profiler_remove(&mut self);
    /// `os_task_queue_queue_task(obs->destruction_task_thread,
    /// (os_task_t)obs_source_destroy_defer, source)`.
    fn queue_defer(&mut self);
}

/// `is_audio_source(source)`: the flags read now.
fn is_audio_source<H: SourceDestroy>(host: &mut H) -> bool {
    host.output_flags() & OBS_SOURCE_AUDIO != 0
}

/// `requires_canvas(source)`: the flags read now.
fn requires_canvas<H: SourceDestroy>(host: &mut H) -> bool {
    host.output_flags() & OBS_SOURCE_REQUIRES_CANVAS != 0
}

/// `obs_source_destroy(source)`.
pub fn destroy<H: SourceDestroy>(host: &mut H) {
    if !host.valid() {
        return;
    }

    if host.set_destroying() {
        host.log_double_destroy();
        return;
    }

    if is_audio_source(host) {
        host.lock_audio_cb();
        host.free_audio_cb_list();
        host.unlock_audio_cb();
    }

    host.lock_caption_cb();
    host.free_caption_cb_list();
    host.unlock_caption_cb();

    if host.info_type() == OBS_SOURCE_TYPE_TRANSITION {
        host.transition_clear();
    }

    host.lock_audio_sources();
    if host.has_prev_next() {
        host.unlink();
        if host.has_next() {
            host.link_next_back();
        }
    }
    host.unlock_audio_sources();

    if host.has_filter_parent() {
        host.remove_from_parent();
    }

    while host.has_filters() {
        host.remove_first_filter();
    }

    host.remove_uuid();
    if !host.is_private() {
        if requires_canvas(host) {
            host.canvas_remove();
        } else {
            host.remove_name();
        }
    } else if host.has_canvas() {
        host.release_weak_canvas();
        host.clear_canvas();
    }

    host.profiler_remove();

    host.queue_defer();
}
