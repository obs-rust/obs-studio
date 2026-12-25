//! `reorder_filter_targets()` of `libobs/obs-source-reorder-filter-targets.c.h`
//! (#6021): after a filter move, every filter of a source is pointed at the
//! next one in its list, the last one at the source itself.
//! `obs_source_filter_set_index()` (C) calls it through the shim in
//! `crate::ffi::source_reorder_filter_targets`, and
//! `obs_source_filter_set_order()` ([`crate::filter_set_order`]) runs it after
//! its own moves.
//!
//! The per-slot rule is [`crate::source_filter_chain::target_of`]; this is the
//! loop around it. The caller holds `filter_mutex`: nothing here locks or
//! signals.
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

use crate::source_filter_chain::{Target, target_of};

/// What the retarget reads and writes of a live source's filter list, in
/// the order it asks.
pub trait FilterTargets {
    /// A filter handle.
    type Filter: Copy + PartialEq;
    /// `filters.num`, read now.
    fn count(&self) -> usize;
    /// `filters.array[index]`, read now; `index` is below a count just read.
    fn filter(&self, index: usize) -> Self::Filter;
    /// `filter->filter_target = target`, the source itself for `None`.
    fn set_target(&self, filter: Self::Filter, target: Option<Self::Filter>);
}

/// `reorder_filter_targets()`: each filter targets the filter after it, the
/// last one the source. The count is read once. A size query follows the
/// targets without the lock (#7921), so they are written from the last filter
/// to the first: then no step makes a circle, and a query always gets to the
/// source. A filter listed twice, as after a restore of two filters with one
/// name, keeps the target of its last place.
pub fn reorder_filter_targets<C: FilterTargets + ?Sized>(source: &C) {
    let count = source.count();
    let mut next = None;
    for i in (0..count).rev() {
        let filter = source.filter(i);
        let target = match target_of(i, count) {
            Target::Source => None,
            Target::Filter => next,
        };
        let listed_later =
            (i.saturating_add(1)..count).any(|later| source.filter(later) == filter);
        if !listed_later {
            source.set_target(filter, target);
        }
        next = Some(filter);
    }
}
