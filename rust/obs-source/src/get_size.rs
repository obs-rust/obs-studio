//! `obs_source_get_width()` and `obs_source_get_height()`, the public size
//! of a source. A NULL source logs and answers 0, as does a source with no
//! `context.data`. A filter answers its own base size without a lock; any
//! other source starts at its first filter when it has one
//! ([`crate::size_route::entry`]).
//!
//! The base size runs a plugin's callback, which may wait for a lock of its
//! own, so it is read without `filter_mutex` (#7921). A counted walk
//! ([`Libobs::begin_walk`]) keeps the filters alive meanwhile. A filter that
//! lost its target during the call answers 0, so a list that changed is asked
//! again, [`QUERIES`] times at most, and then without the filter asked last.
//!
//! The base size itself (`obs_source_base_width()` / `_height()`), the
//! private fields and the mutex stay C; the core reaches them through
//! [`Libobs`].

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

use crate::size_route::{Entry, TYPE_FILTER, entry};
use core::ffi::CStr;

/// `obs_source_get_width`, named in its NULL diagnostic.
pub const WIDTH_FUNCTION: &CStr = c"obs_source_get_width";
/// `obs_source_get_height`, named in its NULL diagnostic.
pub const HEIGHT_FUNCTION: &CStr = c"obs_source_get_height";
/// The parameter a NULL source's diagnostic names.
pub const SOURCE: &CStr = c"source";

/// How often a list that changed during the call is asked again.
pub const QUERIES: usize = 4;

/// Which of the two calls: the axis it reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Axis {
    /// `obs_source_get_width()`.
    Width,
    /// `obs_source_get_height()`.
    Height,
}

impl Axis {
    /// The call's name, as its NULL diagnostic gives it.
    pub const fn function(self) -> &'static CStr {
        match self {
            Self::Width => WIDTH_FUNCTION,
            Self::Height => HEIGHT_FUNCTION,
        }
    }
}

/// What the two calls reach in libobs. `Source` is a non-NULL source.
pub trait Libobs {
    /// A source handle.
    type Source: Copy + PartialEq;
    /// A walk in progress.
    type Walk;
    /// `LOG_DEBUG` `"<function>: Null 'source' parameter"`.
    fn log_null(&mut self, function: &'static CStr);
    /// `source->context.data != NULL`.
    fn has_data(&mut self, source: Self::Source) -> bool;
    /// `(int)source->info.type`.
    fn source_type(&mut self, source: Self::Source) -> i32;
    /// `pthread_mutex_lock(&source->filter_mutex)`.
    fn lock_filters(&mut self, source: Self::Source);
    /// `pthread_mutex_unlock(&source->filter_mutex)`.
    fn unlock_filters(&mut self, source: Self::Source);
    /// `source->filters.num`, read under the lock.
    fn filter_count(&mut self, source: Self::Source) -> usize;
    /// `source->filters.array[index]`, read under the lock; `index` is below
    /// the count (`None` for a NULL entry, which `obs_source_filter_add()`
    /// never stores).
    fn filter(&mut self, source: Self::Source, index: usize) -> Option<Self::Source>;
    /// Begins a walk, under the lock: every filter that is in the list before
    /// [`Self::end_walk`] stays alive until then.
    fn begin_walk(&mut self, source: Self::Source) -> Self::Walk;
    /// Ends a walk, without the lock; whether a filter left the list since it
    /// began or the list now starts with another one.
    fn end_walk(&mut self, source: Self::Source, walk: Self::Walk) -> bool;
    /// `obs_source_base_width(source)` or `obs_source_base_height(source)`.
    fn base_size(&mut self, source: Self::Source, axis: Axis) -> u32;
}

/// `obs_source_get_width()` (`Axis::Width`) or `obs_source_get_height()`
/// (`Axis::Height`) of `source` (`None` for NULL).
pub fn get<L: Libobs>(libobs: &mut L, source: Option<L::Source>, axis: Axis) -> u32 {
    let Some(source) = source else {
        libobs.log_null(axis.function());
        return 0;
    };
    if !libobs.has_data(source) {
        return 0;
    }

    let source_type = libobs.source_type(source);
    if source_type == TYPE_FILTER {
        // A filter starts at itself and takes no lock: its filter_mutex
        // guards filters it never reads.
        return libobs.base_size(source, axis);
    }

    let mut asked = None;
    for query in 0..=QUERIES {
        let last = query == QUERIES;
        libobs.lock_filters(source);
        let start = match entry(source_type, libobs.filter_count(source) != 0) {
            Entry::FirstFilter => first_except(libobs, source, asked.filter(|_| last)),
            Entry::Itself => None,
        };
        let Some(start) = start else {
            libobs.unlock_filters(source);
            break;
        };
        let walk = libobs.begin_walk(source);
        libobs.unlock_filters(source);

        let size = libobs.base_size(start, axis);
        if !libobs.end_walk(source, walk) || last {
            return size;
        }
        asked = Some(start);
    }
    libobs.base_size(source, axis)
}

/// The first filter of the list that is not `skip`, under the lock.
fn first_except<L: Libobs>(
    libobs: &mut L,
    source: L::Source,
    skip: Option<L::Source>,
) -> Option<L::Source> {
    (0..libobs.filter_count(source))
        .filter_map(|index| libobs.filter(source, index))
        .find(|&filter| Some(filter) != skip)
}
