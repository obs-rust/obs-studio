//! Safe core of `libobs/obs-source-async-update.c.h`: what
//! `source_render_video()` runs once per render for an async source before
//! it draws, the hidden `obs_source_update_async_video()` (declared in
//! `obs-source.c.h` without `EXPORT`), and its two steps.
//!
//! - [`update_async_video`]: only when `async_rendered` is false; it is set,
//!   then, under `async_mutex`, `obs_source_get_frame()` and, with a frame,
//!   its `async_update_texture`, read and cleared: `async_tick()` sets both
//!   under the same lock, so a frame it brings during the draw keeps its own
//!   flag (#7690). With a frame: [`check_to_swap_bgrx_bgra`];
//!   `async_decoupled`, and `async_unbuffered` only where
//!   [`crate::async_upload::reanchor_reads_unbuffered`] reads it (it is set
//!   without a lock); on [`crate::async_upload::reanchor`], under
//!   `audio_buf_mutex`, the frame time, the frame's timestamp,
//!   `timing_adjust` (their wrapping difference) and `timing_set`. When
//!   `async_update_texture` was set, `set_async_texture_size()` for the
//!   frame and, when it returns true, `update_async_textures()`, then
//!   `async_textures_stale` cleared
//!   atomically. `obs_source_show_preloaded_video()` can remake the
//!   textures for another frame between `async_tick()` and the render, so
//!   the textures are fitted to the frame before the upload reads it
//!   (obs-rust/obs-studio#7435); the C original does the same. Then the frame's timestamp again into
//!   `async_last_rendered_ts`, and `obs_source_release_frame()`.
//! - [`check_to_swap_bgrx_bgra`]: the first texture's color format and the
//!   frame's format into [`crate::async_upload::bgr_swap`]; on a swap,
//!   [`recreate_async_texture`].
//! - [`recreate_async_texture`]: the first texture's width, then its
//!   height (each reads `async_textures[0]`), the texture destroyed, and a
//!   dynamic one-level texture of the new format and that size created in
//!   its place.
//!
//! Every decision is [`crate::async_upload`]. The fields, the mutex, the
//! textures, the frame and every call stay C, reached through the [`Host`]
//! trait one access at a time.
//!
//! Intentional difference from the original C, made in both builds
//! (`obs-source-async-update.c.h` has it too): `async_update_texture` is
//! taken with the frame, not cleared after the upload (#7690).

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::unreachable
)]

use crate::async_upload;

/// The source's fields, `audio_buf_mutex`, its first texture, the frame and
/// the calls the update makes, in the C's terms.
pub trait Host {
    /// A live, non-null source.
    type Source: Copy;
    /// A non-null `struct obs_source_frame *`.
    type Frame: Copy;
    /// `async_mutex`, held; dropping it unlocks.
    type Guard<'a>
    where
        Self: 'a;
    /// `audio_buf_mutex`, held: the fields it guards are read and written
    /// through it, and dropping it is
    /// `pthread_mutex_unlock(&source->audio_buf_mutex)`.
    type Buffers<'a>
    where
        Self: 'a;

    /// `pthread_mutex_lock(&source->async_mutex)`.
    fn lock_async(&self, source: Self::Source) -> Self::Guard<'_>;
    /// `source->async_rendered`.
    fn async_rendered(&self, source: Self::Source) -> bool;
    /// `source->async_rendered = rendered`.
    fn set_async_rendered(&self, source: Self::Source, rendered: bool);
    /// `obs_source_get_frame(source)`; `None` is NULL.
    fn get_frame(&self, source: Self::Source) -> Option<Self::Frame>;
    /// `obs_source_release_frame(source, frame)`.
    fn release_frame(&self, source: Self::Source, frame: Self::Frame);
    /// `gs_texture_get_color_format(source->async_textures[0])`, as `int`.
    fn texture_color_format(&self, source: Self::Source) -> i32;
    /// `gs_texture_get_width(source->async_textures[0])`.
    fn texture_width(&self, source: Self::Source) -> u32;
    /// `gs_texture_get_height(source->async_textures[0])`.
    fn texture_height(&self, source: Self::Source) -> u32;
    /// `gs_texture_destroy(source->async_textures[0])`.
    fn destroy_texture(&self, source: Self::Source);
    /// `source->async_textures[0] = gs_texture_create(cx, cy, format, 1,
    /// NULL, GS_DYNAMIC)`, `format` a `gs_color_format`.
    fn create_texture(&self, source: Self::Source, cx: u32, cy: u32, format: i32);
    /// `frame->format`, as `int`.
    fn frame_format(&self, frame: Self::Frame) -> i32;
    /// `frame->timestamp`.
    fn timestamp(&self, frame: Self::Frame) -> u64;
    /// `source->async_decoupled`.
    fn async_decoupled(&self, source: Self::Source) -> bool;
    /// `source->async_unbuffered`.
    fn async_unbuffered(&self, source: Self::Source) -> bool;
    /// `pthread_mutex_lock(&source->audio_buf_mutex)`.
    fn lock_audio(&self, source: Self::Source) -> Self::Buffers<'_>;
    /// `obs_video_stats_frame_time(&obs->video.stats)`.
    fn frame_time(&self) -> u64;
    /// `source->timing_adjust = adjust`.
    fn set_timing_adjust(&self, buffers: &Self::Buffers<'_>, adjust: u64);
    /// `source->timing_set = set`.
    fn set_timing_set(&self, buffers: &Self::Buffers<'_>, set: bool);
    /// `source->async_update_texture`.
    fn async_update_texture(&self, source: Self::Source) -> bool;
    /// `source->async_update_texture = update`.
    fn set_async_update_texture(&self, source: Self::Source, update: bool);
    /// `set_async_texture_size(source, frame)`: the textures fitted to the
    /// frame (nothing happens when they already fit); whether the first
    /// texture exists.
    fn fit_textures(&self, source: Self::Source, frame: Self::Frame) -> bool;
    /// `update_async_textures(source, frame, source->async_textures,
    /// source->async_texrender)` (the result is not looked at).
    fn update_async_textures(&self, source: Self::Source, frame: Self::Frame);
    /// `os_atomic_set_bool(&source->async_textures_stale, stale)`.
    fn set_async_textures_stale(&self, source: Self::Source, stale: bool);
    /// `source->async_last_rendered_ts = ts`.
    fn set_async_last_rendered_ts(&self, source: Self::Source, ts: u64);
}

/// `obs_source_update_async_video(source)`.
pub fn update_async_video<H: Host>(host: &H, source: H::Source) {
    if host.async_rendered(source) {
        return;
    }
    host.set_async_rendered(source, true);

    let taken = {
        let _async_mutex = host.lock_async(source);
        host.get_frame(source).map(|frame| {
            let update_texture = host.async_update_texture(source);
            if update_texture {
                host.set_async_update_texture(source, false);
            }
            (frame, update_texture)
        })
    };
    let Some((frame, update_texture)) = taken else {
        return;
    };
    check_to_swap_bgrx_bgra(host, source, frame);

    // async_unbuffered is set without a lock: read it only where it was,
    // for a decoupled source.
    let decoupled = host.async_decoupled(source);
    let unbuffered =
        async_upload::reanchor_reads_unbuffered(decoupled) && host.async_unbuffered(source);
    if async_upload::reanchor(decoupled, unbuffered) {
        let buffers = host.lock_audio(source);
        let adjust = host.frame_time().wrapping_sub(host.timestamp(frame));
        host.set_timing_adjust(&buffers, adjust);
        host.set_timing_set(&buffers, true);
    }

    if update_texture {
        if host.fit_textures(source, frame) {
            host.update_async_textures(source, frame);
        }
        host.set_async_textures_stale(source, false);
    }

    let ts = host.timestamp(frame);
    host.set_async_last_rendered_ts(source, ts);
    host.release_frame(source, frame);
}

/// `check_to_swap_bgrx_bgra(source, frame)`.
pub fn check_to_swap_bgrx_bgra<H: Host>(host: &H, source: H::Source, frame: H::Frame) {
    let format = host.texture_color_format(source);
    if let Some(swap) = async_upload::bgr_swap(format, host.frame_format(frame)) {
        recreate_async_texture(host, source, swap);
    }
}

/// `recreate_async_texture(source, format)`, `format` a `gs_color_format`.
pub fn recreate_async_texture<H: Host>(host: &H, source: H::Source, format: i32) {
    let cx = host.texture_width(source);
    let cy = host.texture_height(source);
    host.destroy_texture(source);
    host.create_texture(source, cx, cy, format);
}
