//! Safe core of `libobs/obs-source-init-finalize.c.h`:
//! `obs_source_init_finalize()`, the step `obs_source_create_internal()`
//! runs on a new source after its initialization and creation. It is
//! static; the C reaches the port through the hidden wrapper
//! `obs_source_create_internal_finalize()`.
//!
//! [`finalize`], in the C's order:
//!
//! - an audio source (`OBS_SOURCE_AUDIO` in `info.output_flags`) goes to
//!   the front of the core's audio source list under
//!   `audio_sources_mutex`: its `next_audio_source` takes the old head, its
//!   `prev_next_audio_source` points at the list head, the old head (when
//!   there is one) has its `prev_next_audio_source` repointed at the new
//!   source's `next_audio_source`, and the list head becomes the source;
//! - a public source (`!context.private`) goes to
//!   `obs_canvas_insert_source(canvas, source)` when it requires a canvas
//!   (`OBS_SOURCE_REQUIRES_CANVAS`, the flags read again), otherwise into
//!   the public name list under `sources_mutex`;
//! - a private source that requires a canvas keeps only
//!   `obs_canvas_get_weak_canvas(canvas)` in `source->canvas`;
//! - every source goes into the UUID list under `sources_mutex`, last.
//!
//! The field stores and reads, the mutex, the list links and the calls
//! stay C, reached through [`SourceInitFinalize`] one access at a time.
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

/// What `obs_source_init_finalize(source, canvas)` reads, links and calls,
/// in the order it does it. The source, the canvas and the core's lists
/// are the host's.
pub trait SourceInitFinalize {
    /// `source->info.output_flags`, read now.
    fn output_flags(&mut self) -> u32;
    /// `pthread_mutex_lock(&obs->data.audio_sources_mutex)`.
    fn lock_audio_sources(&mut self);
    /// `source->next_audio_source = obs->data.first_audio_source`.
    fn set_next_to_first(&mut self);
    /// `source->prev_next_audio_source = &obs->data.first_audio_source`.
    fn set_prev_next_to_head(&mut self);
    /// `obs->data.first_audio_source != NULL`, read now.
    fn has_first(&mut self) -> bool;
    /// `obs->data.first_audio_source->prev_next_audio_source =
    /// &source->next_audio_source`.
    fn link_first_back(&mut self);
    /// `obs->data.first_audio_source = source`.
    fn set_first(&mut self);
    /// `pthread_mutex_unlock(&obs->data.audio_sources_mutex)`.
    fn unlock_audio_sources(&mut self);
    /// `source->context.private`, read now.
    fn is_private(&mut self) -> bool;
    /// `obs_canvas_insert_source(canvas, source)`.
    fn canvas_insert(&mut self);
    /// `obs_context_data_insert_name(&source->context,
    /// &obs->data.sources_mutex, &obs->data.public_sources)`.
    fn insert_name(&mut self);
    /// `source->canvas = obs_canvas_get_weak_canvas(canvas)`.
    fn set_weak_canvas(&mut self);
    /// `obs_context_data_insert_uuid(&source->context,
    /// &obs->data.sources_mutex, &obs->data.sources)`.
    fn insert_uuid(&mut self);
}

/// `is_audio_source(source)`: the flags read now.
fn is_audio_source<H: SourceInitFinalize>(host: &mut H) -> bool {
    host.output_flags() & OBS_SOURCE_AUDIO != 0
}

/// `requires_canvas(source)`: the flags read now.
fn requires_canvas<H: SourceInitFinalize>(host: &mut H) -> bool {
    host.output_flags() & OBS_SOURCE_REQUIRES_CANVAS != 0
}

/// `obs_source_init_finalize(source, canvas)`.
pub fn finalize<H: SourceInitFinalize>(host: &mut H) {
    if is_audio_source(host) {
        host.lock_audio_sources();

        host.set_next_to_first();
        host.set_prev_next_to_head();
        if host.has_first() {
            host.link_first_back();
        }
        host.set_first();

        host.unlock_audio_sources();
    }

    if !host.is_private() {
        if requires_canvas(host) {
            host.canvas_insert();
        } else {
            host.insert_name();
        }
    } else if requires_canvas(host) {
        host.set_weak_canvas();
    }
    host.insert_uuid();
}
