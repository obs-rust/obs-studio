//! Safe core of `libobs/obs-source-video-tick-entry.c.h`:
//! `obs_source_video_tick()` (declared in `obs-internal.h` without
//! `EXPORT`), which the video thread runs once a frame for every source.
//!
//! [`video_tick`] keeps the C's reads and calls in their order:
//!
//! - `obs_source_valid()` with the name `obs_source_video_tick`; NULL
//!   returns.
//! - `info.type` for [`video_tick::transition_tick`], then
//!   `obs_transition_tick()`.
//! - `info.output_flags` for [`video_tick::async_tick`], then
//!   `async_tick()`; `info.output_flags` read **again**, after it, for
//!   [`video_tick::media_actions`], then `process_media_actions()`.
//! - `defer_update_count` loaded, [`video_tick::deferred_update`], then
//!   `obs_source_deferred_update()`.
//! - `filter_texrender` read, and when set read again for
//!   `gs_texrender_reset()`.
//! - `show_refs` loaded and [`video_tick::edge`] against `showing`; on an
//!   edge, `show_source()` or `hide_source()` on the source, then the
//!   filters: under `filter_mutex`, `filters.num` read once and a reference
//!   taken on each filter from the last to the first (one with no reference
//!   left skipped); unlocked, each step and its release; then `showing`
//!   stored (#6497: the walk used to read the live list with no lock).
//! - `activate_refs` loaded only then, after the show edge ran (a show
//!   callback can change it), and the same walk with `activate_source()` or
//!   `deactivate_source()` and `active`.
//! - `context.data` and `info.video_tick` read for
//!   [`video_tick::calls_tick`], then the plugin's `video_tick(data,
//!   seconds)`.
//! - `async_rendered` and then `deinterlace_rendered` cleared, last.
//!
//! Every decision is [`video_tick`]'s. The fields, the counts and every call
//! stay C, reached through the [`Host`] trait one access at a time.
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

use crate::video_tick::{self, Edge};

/// The source's fields, its counts and the calls the tick makes, in the C's
/// terms.
pub trait Host {
    /// A non-null source as the C passes it.
    type Source: Copy;

    /// `obs_source_valid(source, "obs_source_video_tick")`: false (and its
    /// `LOG_DEBUG` line) for NULL (`None`).
    fn valid(&self, source: Option<Self::Source>) -> bool;
    /// `(int)source->info.type`.
    fn source_type(&self, source: Self::Source) -> i32;
    /// `obs_transition_tick(source, seconds)`.
    fn transition_tick(&self, source: Self::Source, seconds: f32);
    /// `source->info.output_flags`.
    fn output_flags(&self, source: Self::Source) -> u32;
    /// `async_tick(source)`.
    fn async_tick(&self, source: Self::Source);
    /// `process_media_actions(source)`.
    fn process_media_actions(&self, source: Self::Source);
    /// `os_atomic_load_long(&source->defer_update_count)`.
    fn defer_update_count(&self, source: Self::Source) -> i64;
    /// `obs_source_deferred_update(source)`.
    fn deferred_update(&self, source: Self::Source);
    /// `source->filter_texrender != NULL`.
    fn has_filter_texrender(&self, source: Self::Source) -> bool;
    /// `gs_texrender_reset(source->filter_texrender)`, the field read
    /// again.
    fn reset_filter_texrender(&self, source: Self::Source);
    /// `os_atomic_load_long(&source->show_refs)`.
    fn show_refs(&self, source: Self::Source) -> i64;
    /// `source->showing`.
    fn showing(&self, source: Self::Source) -> bool;
    /// `show_source(source)`.
    fn show_source(&self, source: Self::Source);
    /// `hide_source(source)`.
    fn hide_source(&self, source: Self::Source);
    /// `source->showing = showing`.
    fn set_showing(&self, source: Self::Source, showing: bool);
    /// `os_atomic_load_long(&source->activate_refs)`.
    fn activate_refs(&self, source: Self::Source) -> i64;
    /// `source->active`.
    fn active(&self, source: Self::Source) -> bool;
    /// `activate_source(source)`.
    fn activate_source(&self, source: Self::Source);
    /// `deactivate_source(source)`.
    fn deactivate_source(&self, source: Self::Source);
    /// `source->active = active`.
    fn set_active(&self, source: Self::Source, active: bool);
    /// `pthread_mutex_lock(&source->filter_mutex)`.
    fn lock_filters(&self, source: Self::Source);
    /// `pthread_mutex_unlock(&source->filter_mutex)`.
    fn unlock_filters(&self, source: Self::Source);
    /// `source->filters.num`, with the filter lock held.
    fn filter_count(&self, source: Self::Source) -> usize;
    /// `obs_source_get_ref(source->filters.array[index])`, with the filter
    /// lock held and `index` below the count read in it: a new reference,
    /// or `None` for a filter whose last reference is gone.
    fn filter_get_ref(&self, source: Self::Source, index: usize) -> Option<Self::Source>;
    /// `obs_source_release(filter)`, for a reference `filter_get_ref` took.
    fn release_filter(&self, filter: Self::Source);
    /// `source->context.data != NULL`.
    fn has_data(&self, source: Self::Source) -> bool;
    /// `source->info.video_tick != NULL`.
    fn has_video_tick(&self, source: Self::Source) -> bool;
    /// `source->info.video_tick(source->context.data, seconds)`, both read
    /// again.
    fn call_video_tick(&self, source: Self::Source, seconds: f32);
    /// `source->async_rendered = false`.
    fn clear_async_rendered(&self, source: Self::Source);
    /// `source->deinterlace_rendered = false`.
    fn clear_deinterlace_rendered(&self, source: Self::Source);
}

/// The two edges [`video_tick`] runs, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pass {
    /// `show_refs` against `showing`: `show_source()` or `hide_source()`.
    Show,
    /// `activate_refs` against `active`: `activate_source()` or
    /// `deactivate_source()`.
    Activate,
}

/// `obs_source_video_tick(source, seconds)`.
pub fn video_tick<H: Host>(host: &H, source: Option<H::Source>, seconds: f32) {
    if !host.valid(source) {
        return;
    }
    let Some(source) = source else {
        return;
    };

    if video_tick::transition_tick(host.source_type(source)) {
        host.transition_tick(source, seconds);
    }

    if video_tick::async_tick(host.output_flags(source)) {
        host.async_tick(source);
    }

    // Read again: async_tick() runs between the two.
    if video_tick::media_actions(host.output_flags(source)) {
        host.process_media_actions(source);
    }

    if video_tick::deferred_update(host.defer_update_count(source)) {
        host.deferred_update(source);
    }

    // reset the filter render texture information once every frame
    if host.has_filter_texrender(source) {
        host.reset_filter_texrender(source);
    }

    // The activate refs are loaded only after the show edge has run.
    edge_pass(host, source, Pass::Show);
    edge_pass(host, source, Pass::Activate);

    let has_data = host.has_data(source);
    let has_callback = host.has_video_tick(source);
    if video_tick::calls_tick(has_data, has_callback) {
        host.call_video_tick(source, seconds);
    }

    host.clear_async_rendered(source);
    host.clear_deinterlace_rendered(source);
}

/// One edge of `pass`: the count loaded, the edge against the stored flag,
/// and on an edge the step on the source, then on its filters from the last
/// to the first, then the flag stored.
pub fn edge_pass<H: Host>(host: &H, source: H::Source, pass: Pass) {
    let (refs, was) = match pass {
        Pass::Show => (host.show_refs(source), host.showing(source)),
        Pass::Activate => (host.activate_refs(source), host.active(source)),
    };
    let now = match video_tick::edge(refs, was) {
        Edge::None => return,
        Edge::On => true,
        Edge::Off => false,
    };

    step(host, source, pass, now);

    // #6497: the list is copied under the filter lock with a reference on
    // each filter, then walked unlocked (a step runs the filter's callback),
    // so another thread adding or removing a filter meanwhile can neither
    // move the list under the walk nor drop a walked filter's last
    // reference.
    host.lock_filters(source);
    let mut filters = Vec::new();
    let mut i = host.filter_count(source);
    while let Some(index) = i.checked_sub(1) {
        if let Some(filter) = host.filter_get_ref(source, index) {
            filters.push(filter);
        }
        i = index;
    }
    host.unlock_filters(source);

    for filter in filters {
        step(host, filter, pass, now);
        host.release_filter(filter);
    }

    match pass {
        Pass::Show => host.set_showing(source, now),
        Pass::Activate => host.set_active(source, now),
    }
}

/// The step of `pass` on one source: on (`now`) or off.
fn step<H: Host>(host: &H, source: H::Source, pass: Pass, now: bool) {
    match (pass, now) {
        (Pass::Show, true) => host.show_source(source),
        (Pass::Show, false) => host.hide_source(source),
        (Pass::Activate, true) => host.activate_source(source),
        (Pass::Activate, false) => host.deactivate_source(source),
    }
}
