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
//! trait one access at a time. The filter chain draws through
//! `obs_source_video_render()` again, the filter target through
//! [`render_video`].
//!
//! The target is drawn with a reference taken under its parent's lock, so a
//! filter that another thread removes stays alive meanwhile (#7703). Upstream
//! draws the bare pointer; the C reference does as the Rust.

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
    /// `obs_filter_get_target_ref(source)`: the target with a reference,
    /// read under its parent's `filter_mutex`; `None` when it is gone.
    fn filter_target_ref(&self, source: Self::Source) -> Option<Self::Source>;
    /// `obs_source_render_filters(source)`.
    fn render_filters(&self, source: Self::Source);
    /// `obs_source_main_render(source)`.
    fn main_render(&self, source: Self::Source);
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
    match source_type {
        render_route::TYPE_INPUT => c"Input: %s",
        render_route::TYPE_FILTER => c"Filter: %s",
        render_route::TYPE_TRANSITION => c"Transition: %s",
        render_route::TYPE_SCENE => c"Scene: %s",
        _ => c"[Unknown]: %s",
    }
}

/// `obs_source_video_render(source)`: the validity check, then
/// [`render_video`] on a reference, given back after; nothing when no
/// reference can be taken.
pub fn video_render<H: Host>(host: &H, source: Option<H::Source>) {
    if !host.valid(source) {
        return;
    }
    let Some(source) = source else {
        return;
    };

    if let Some(source) = host.get_ref(source) {
        render_video(host, source);
        host.release(source);
    }
}

/// `source_render_video(source)`, on a reference that the caller holds.
pub fn render_video<H: Host>(host: &H, source: H::Source) {
    let source_type = host.source_type(source);
    let flags = if render_route::video_reads_flags(source_type) {
        host.output_flags(source)
    } else {
        0
    };

    if render_route::video_none(source_type, flags) {
        if host.has_filter_parent(source) {
            host.skip_video_filter(source);
        }
        return;
    }

    // the async check reads the type and the flags again, as before
    let source_type = host.source_type(source);
    let flags = if render_route::async_reads_flags(source_type) {
        host.output_flags(source)
    } else {
        0
    };
    let rendering_filter = render_route::async_reads_rendering_filter(source_type, flags)
        && host.rendering_filter(source);
    if render_route::async_update(source_type, flags, rendering_filter) {
        if host.deinterlacing(source) {
            host.deinterlace_update_async_video(source);
        }
        host.update_async_video(source);
    }

    let has_data = host.has_data(source);
    let enabled = render_route::reads_enabled(has_data) && host.enabled(source);
    if render_route::inactive(has_data, enabled) {
        if host.has_filter_parent(source) {
            host.skip_video_filter(source);
        }
        return;
    }

    let markers = host.debug_markers();
    if markers {
        host.marker_begin(type_format(host.source_type(source)), source);
    }

    match draw_route(host, source) {
        Draw::Filters => host.render_filters(source),
        Draw::Main => host.main_render(source),
        Draw::Target => {
            // Another thread may remove the target while it is drawn.
            if let Some(target) = host.filter_target_ref(source) {
                render_video(host, target);
                host.release(target);
            }
        }
        Draw::Deinterlace => host.deinterlace_render(source),
        Draw::Async => host.render_async_video(source),
        // not a draw of source_render_video()
        Draw::Default
        | Draw::ReadRenderingFilter
        | Draw::ReadVideoRender
        | Draw::ReadFilterTarget
        | Draw::ReadDeinterlacing
        | Draw::ReadTargetVideoRender
        | Draw::ReadTargetDeinterlacing => {}
    }

    if markers {
        host.marker_end();
    }
}

/// `source_draw_route(source)`: the draw, each `Read*` step reading one
/// value in the old order, only when the route asks for it.
pub fn draw_route<H: Host>(host: &H, source: H::Source) -> Draw {
    let mut route = render_route::draw(host.has_filters(source));

    if route == Draw::ReadRenderingFilter {
        route = render_route::draw_next(route, host.rendering_filter(source));
    }
    if route == Draw::ReadVideoRender {
        route = render_route::draw_next(route, host.has_video_render(source));
    }
    if route == Draw::ReadFilterTarget {
        route = render_route::draw_next(route, host.filter_target(source).is_some());
    }
    if route == Draw::ReadDeinterlacing {
        route = render_route::draw_next(route, host.deinterlacing(source));
    }

    route
}
