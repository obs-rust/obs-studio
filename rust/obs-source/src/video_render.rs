//! Safe core of `libobs/obs-source-video-render.c.h`:
//! `obs_source_video_render()` (`obs.h`, `EXPORT`), which every scene item,
//! projector, preview and filter target draws a source through, and its
//! steps.
//!
//! - [`video_render`]: the `obs_source_valid()` check (its `LOG_DEBUG` line
//!   for NULL), then [`render_video`] between `obs_source_get_ref()` and
//!   `obs_source_release()`; nothing when no reference can be taken.
//! - [`render_video`] (`source_render_video()`): the type, and the output
//!   flags when [`render_route::video_reads_flags`] says so, for the "no
//!   video" check ([`render_route::video_none`]: a filter with a parent skips
//!   itself); the type and flags read again for the async check, with
//!   `rendering_filter` only when [`render_route::async_reads_rendering_filter`]
//!   asks, then the deinterlace update (deinterlacing on) and the async
//!   update; `context.data`, and `enabled` only with data, for the inactive
//!   check (a filter with a parent skips itself); then the debug marker
//!   bracket around the one draw [`draw_route`] picks.
//! - [`draw_route`] (`source_draw_route()`): `filters.num`,
//!   `rendering_filter`, `video_render`, `filter_target` and the deinterlace
//!   mode, each read only when [`render_route::draw_next`] asks for it.
//! - [`type_format`] (`get_type_format()`): the marker's format for the
//!   type. The marker exists only when `GS_USE_DEBUG_MARKERS` is on
//!   ([`DEBUG_MARKERS`]), as in the C.
//!
//! Every decision is [`render_route`]'s. The fields, the reference, the
//! skip, the updates and the draws stay C, reached through the [`Host`]
//! trait one access at a time. The filter chain and the filter target draw
//! through `obs_source_video_render()` again.
//!
//! No intentional differences from C.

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

use core::ffi::CStr;

use crate::render_route::{self, Draw};

/// `GS_USE_DEBUG_MARKERS` (`graphics.h`, 0): whether the debug marker is
/// drawn. The fields adapter checks the value at compile time.
pub const DEBUG_MARKERS: bool = false;

/// The source's fields, its reference, the skip, the updates and the draws,
/// in the C's terms.
pub trait Host {
    /// A non-null source as the C passes it.
    type Source: Copy;

    /// `obs_source_valid(source, "obs_source_video_render")`: false (and
    /// its `LOG_DEBUG` line) for NULL (`None`).
    fn valid(&self, source: Option<Self::Source>) -> bool;
    /// `obs_source_get_ref(source)`; `None` when the source is being
    /// destroyed.
    fn get_ref(&self, source: Self::Source) -> Option<Self::Source>;
    /// `obs_source_release(source)`.
    fn release(&self, source: Self::Source);
    /// `(int)source->info.type`.
    fn source_type(&self, source: Self::Source) -> i32;
    /// `source->info.output_flags`.
    fn output_flags(&self, source: Self::Source) -> u32;
    /// `source->filter_parent != NULL`.
    fn has_filter_parent(&self, source: Self::Source) -> bool;
    /// `obs_source_skip_video_filter(source)`.
    fn skip_video_filter(&self, source: Self::Source);
    /// `source->rendering_filter`.
    fn rendering_filter(&self, source: Self::Source) -> bool;
    /// `deinterlacing_enabled(source)`: the deinterlace mode is not
    /// `OBS_DEINTERLACE_MODE_DISABLE`.
    fn deinterlacing(&self, source: Self::Source) -> bool;
    /// `deinterlace_update_async_video(source)`.
    fn deinterlace_update_async_video(&self, source: Self::Source);
    /// `obs_source_update_async_video(source)`.
    fn update_async_video(&self, source: Self::Source);
    /// `source->context.data != NULL`.
    fn has_data(&self, source: Self::Source) -> bool;
    /// `source->enabled`.
    fn enabled(&self, source: Self::Source) -> bool;
    /// `source->filters.num != 0`.
    fn has_filters(&self, source: Self::Source) -> bool;
    /// `source->info.video_render != NULL`.
    fn has_video_render(&self, source: Self::Source) -> bool;
    /// `source->filter_target`; `None` is NULL.
    fn filter_target(&self, source: Self::Source) -> Option<Self::Source>;
    /// `obs_source_render_filters(source)`.
    fn render_filters(&self, source: Self::Source);
    /// `obs_source_main_render(source)`.
    fn main_render(&self, source: Self::Source);
    /// `obs_source_video_render(target)`, the filter target's draw; `None`
    /// is NULL.
    fn video_render(&self, target: Option<Self::Source>);
    /// `deinterlace_render(source)`.
    fn deinterlace_render(&self, source: Self::Source);
    /// `obs_source_render_async_video(source)`.
    fn render_async_video(&self, source: Self::Source);
    /// `GS_USE_DEBUG_MARKERS`.
    fn debug_markers(&self) -> bool {
        DEBUG_MARKERS
    }
    /// `GS_DEBUG_MARKER_BEGIN_FORMAT(GS_DEBUG_COLOR_SOURCE, format,
    /// obs_source_get_name(source))`.
    fn marker_begin(&self, format: &'static CStr, source: Self::Source);
    /// `GS_DEBUG_MARKER_END()`.
    fn marker_end(&self);
}

/// `get_type_format(type)`: the debug marker's format for a source type.
pub fn type_format(source_type: i32) -> &'static CStr {
    let _ = source_type;
    todo!("get_type_format")
}

/// `obs_source_video_render(source)`.
pub fn video_render<H: Host>(host: &H, source: Option<H::Source>) {
    let _ = (host, source);
    todo!("obs_source_video_render")
}

/// `source_render_video(source)`, on the reference
/// [`video_render`] took.
pub fn render_video<H: Host>(host: &H, source: H::Source) {
    let _ = (host, source);
    todo!("source_render_video")
}

/// `source_draw_route(source)`: the draw, each `Read*` step reading one
/// value in the old order, only when the route asks for it.
pub fn draw_route<H: Host>(host: &H, source: H::Source) -> Draw {
    let _ = (host, source, render_route::draw(false));
    todo!("source_draw_route")
}
