//! Safe core of `obs_source_get_color_space()`
//! (`libobs/obs-source-get-color-space.c.h`, the reference copy).
//!
//! The routing itself is [`crate::color_space`]; this is the shell around
//! it that `obs-source.c.h` kept in C until #5724:
//! - `data_valid()`: a NULL source logs `obs_ptr_valid`'s one LOG_DEBUG
//!   line, and it or a source with no data answers `GS_CS_SRGB`;
//! - the source's fields are read into a [`Node`] and routed;
//! - [`Route::AskParent`] and [`Route::AskTarget`] ask the filter parent or
//!   target the same question, with the same list (the C recursed; this
//!   loops, which is the same calls in the same order);
//! - [`Route::AsyncPick`] picks from the list against
//!   `convert_video_space()` of the source's async format and transfer;
//! - [`Route::Callback`] asks `info.video_get_color_space`, or answers
//!   `GS_CS_SRGB` without one.
//!
//! A filter that another thread removes during the query stays alive until
//! its end (#8352): [`get_alive`] keeps the chain of a filter's parent
//! ([`Chain`]) around the whole question, plugin callbacks included.
//!
//! The preferred list is handed on untouched (an opaque `P`): only
//! [`Libobs::pick`] and [`Libobs::callback`] read it, as in the C.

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

use crate::color_space::{Node, Route, route};

/// `GS_CS_SRGB` (`enum gs_color_space`).
pub const SRGB: i32 = 0;

/// What `obs_source_get_color_space()` reaches in libobs.
pub trait Libobs {
    /// A source pointer, possibly NULL.
    type Source: Copy;
    /// The caller's `count` and `preferred_spaces`, handed on untouched.
    type Preferred: Copy;

    /// `data_valid(source, "obs_source_get_color_space")`: a NULL source
    /// logs one LOG_DEBUG line; false for NULL or no data.
    fn data_valid(&mut self, source: Self::Source) -> bool;
    /// The source's routing fields.
    fn node(&mut self, source: Self::Source) -> Node;
    /// `source->filter_parent`.
    fn filter_parent(&mut self, source: Self::Source) -> Self::Source;
    /// `source->filter_target`.
    fn filter_target(&mut self, source: Self::Source) -> Self::Source;
    /// `convert_video_space(source->async_format, source->async_trc)`.
    fn async_space(&mut self, source: Self::Source) -> i32;
    /// `obs_source_color_space_pick(video_space, count, preferred)`.
    fn pick(&mut self, video_space: i32, preferred: Self::Preferred) -> i32;
    /// `info.video_get_color_space(data, count, preferred)`, or `None`
    /// without a callback.
    fn callback(&mut self, source: Self::Source, preferred: Self::Preferred) -> Option<i32>;
}

/// Keeps the filters of a chain alive while a query uses them.
pub trait Chain: Libobs {
    /// What the end of the query needs.
    type Walk;
    /// Keeps every filter of the chain that `source` is part of alive;
    /// `None` when it is not a filter on a source (or NULL).
    fn begin_walk(&mut self, source: Self::Source) -> Option<Self::Walk>;
    /// The query no longer needs them.
    fn end_walk(&mut self, walk: Self::Walk);
}

/// `obs_source_get_color_space(source, count, preferred_spaces)`: [`get`]
/// with the chain kept alive.
pub fn get_alive<L: Chain>(lib: &mut L, source: L::Source, preferred: L::Preferred) -> i32 {
    let walk = lib.begin_walk(source);
    let space = get(lib, source, preferred);
    if let Some(walk) = walk {
        lib.end_walk(walk);
    }
    space
}

/// The question itself, along a chain that stays alive.
pub fn get<L: Libobs>(lib: &mut L, mut source: L::Source, preferred: L::Preferred) -> i32 {
    loop {
        if !lib.data_valid(source) {
            return SRGB;
        }
        match route(lib.node(source)) {
            Route::AskParent => source = lib.filter_parent(source),
            Route::AskTarget => source = lib.filter_target(source),
            Route::AsyncPick => {
                let video_space = lib.async_space(source);
                return lib.pick(video_space, preferred);
            }
            Route::Callback => return lib.callback(source, preferred).unwrap_or(SRGB),
        }
    }
}
