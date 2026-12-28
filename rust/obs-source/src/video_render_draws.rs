//! Safe core of `libobs/obs-source-video-render-draws.c.h`:
//! `obs_source_render_filters()` and `obs_source_main_render()`, the two
//! draws `obs_source_video_render()` makes ([`crate::video_render`]),
//! reached through their hidden wrappers
//! `obs_source_video_render_render_filters()` and
//! `obs_source_video_render_main_render()` (no `EXPORT`).
//! `obs_source_main_render()` is also the main draw of
//! `obs_source_skip_video_filter()`.
//!
//! [`render_filters`] keeps the C's lock, reference and calls in their
//! order:
//!
//! - `filter_mutex` locked; `filters.num` read again under it: when it
//!   is 0 (the only filter was removed after the draw route read it,
//!   #7746) `filter_mutex` unlocked and [`main_render`] drawn instead;
//!   else `filters.array[0]` read and `obs_source_get_ref()` taken on it;
//!   `filter_mutex` unlocked.
//! - `rendering_filter` set, `obs_source_video_render()` of that reference
//!   (NULL when none could be taken), `rendering_filter` cleared.
//! - `obs_source_release()` of the reference.
//!
//! [`main_render`] keeps the C's reads and calls in their order:
//!
//! - `info.output_flags` read once, for
//!   [`render_route::main_custom_draw`] and
//!   [`render_route::main_srgb_aware`];
//! - `filter_parent`, then `filters.num` only when
//!   [`render_route::main_reads_filters`] says so, for
//!   [`render_route::main_default_effect`];
//! - when not sRGB aware, `gs_get_linear_srgb()` saved and
//!   `gs_set_linear_srgb(false)`;
//! - the default effect: `obs_source_default_render()`; otherwise, only
//!   when `context.data` is set, `source_render()` with NULL for a custom
//!   draw or `gs_get_effect()`;
//! - when not sRGB aware, the saved flag set back.
//!
//! Every decision is [`render_route`]'s. The lock, the fields, the
//! references and every call stay C, reached through the [`Host`] trait one
//! access at a time.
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

use crate::render_route;

/// The source's lock, fields and references and the calls the two draws
/// make, in the C's terms.
pub trait Host {
    /// A non-null source as the C passes it.
    type Source: Copy;
    /// A non-null effect as the C passes it.
    type Effect: Copy;

    /// `pthread_mutex_lock(&source->filter_mutex)`.
    fn lock_filters(&self, source: Self::Source);
    /// `source->filters.array[0]` when `filters.num` is not 0, else NULL
    /// (`None`): the draw route read the count before the lock, and the
    /// only filter may have been removed since (#7746).
    fn first_filter(&self, source: Self::Source) -> Option<Self::Source>;
    /// `obs_source_get_ref(source)`: NULL (`None`) for NULL or a source
    /// being destroyed.
    fn get_ref(&self, source: Option<Self::Source>) -> Option<Self::Source>;
    /// `pthread_mutex_unlock(&source->filter_mutex)`.
    fn unlock_filters(&self, source: Self::Source);
    /// `source->rendering_filter = rendering`.
    fn set_rendering_filter(&self, source: Self::Source, rendering: bool);
    /// `obs_source_video_render(source)`; `None` is NULL.
    fn video_render(&self, source: Option<Self::Source>);
    /// `obs_source_release(source)`; `None` is NULL.
    fn release(&self, source: Option<Self::Source>);
    /// `source->info.output_flags`.
    fn output_flags(&self, source: Self::Source) -> u32;
    /// `source->filter_parent != NULL`.
    fn has_filter_parent(&self, source: Self::Source) -> bool;
    /// `source->filters.num != 0`.
    fn has_filters(&self, source: Self::Source) -> bool;
    /// `gs_get_linear_srgb()`.
    fn linear_srgb(&self) -> bool;
    /// `gs_set_linear_srgb(linear_srgb)`.
    fn set_linear_srgb(&self, linear_srgb: bool);
    /// `obs_source_default_render(source)`.
    fn default_render(&self, source: Self::Source);
    /// `source->context.data != NULL`.
    fn has_data(&self, source: Self::Source) -> bool;
    /// `gs_get_effect()`; `None` is NULL.
    fn current_effect(&self) -> Option<Self::Effect>;
    /// `source_render(source, effect)`; `None` is NULL.
    fn source_render(&self, source: Self::Source, effect: Option<Self::Effect>);
}

/// `obs_source_render_filters(source)`: the first filter, referenced under
/// `filter_mutex`, drawn with `rendering_filter` set, then released; the
/// main draw when no filter is left under the lock.
pub fn render_filters<H: Host>(host: &H, source: H::Source) {
    host.lock_filters(source);
    if !host.has_filters(source) {
        // The draw route saw a filter before the lock; the only one was
        // removed since, so the source draws itself (#7746).
        host.unlock_filters(source);
        main_render(host, source);
        return;
    }
    let first_filter = host.get_ref(host.first_filter(source));
    host.unlock_filters(source);

    host.set_rendering_filter(source, true);
    host.video_render(first_filter);
    host.set_rendering_filter(source, false);

    host.release(first_filter);
}

/// `obs_source_main_render(source)`: the default render, or the plugin's
/// draw with the current effect (none for a custom draw) when the source
/// has data, with the linear sRGB flag cleared around it unless the source
/// is sRGB aware.
pub fn main_render<H: Host>(host: &H, source: H::Source) {
    let flags = host.output_flags(source);
    let custom_draw = render_route::main_custom_draw(flags);
    let srgb_aware = render_route::main_srgb_aware(flags);
    let has_filter_parent = host.has_filter_parent(source);
    let has_filters =
        render_route::main_reads_filters(has_filter_parent) && host.has_filters(source);
    let default_effect = render_route::main_default_effect(flags, has_filter_parent, has_filters);
    let mut previous_srgb = false;

    if !srgb_aware {
        previous_srgb = host.linear_srgb();
        host.set_linear_srgb(false);
    }

    if default_effect {
        host.default_render(source);
    } else if host.has_data(source) {
        let effect = if custom_draw {
            None
        } else {
            host.current_effect()
        };
        host.source_render(source, effect);
    }

    if !srgb_aware {
        host.set_linear_srgb(previous_srgb);
    }
}
