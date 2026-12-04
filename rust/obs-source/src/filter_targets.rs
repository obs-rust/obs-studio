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
    type Filter: Copy;
    /// `filters.num`, read now.
    fn count(&self) -> usize;
    /// `filters.array[index]`, read now; `index` is below a count just read.
    fn filter(&self, index: usize) -> Self::Filter;
    /// `filter->filter_target = target`, the source itself for `None`.
    fn set_target(&self, filter: Self::Filter, target: Option<Self::Filter>);
}

/// `reorder_filter_targets()`: for each index from the first, while it is
/// below the count (read again each step), the filter there targets the
/// filter after it, or the source when it is the last. As the C does, the
/// count is read twice a step and the next filter is read before the
/// filter it is written to. No filters: nothing is read past the count or
/// written.
pub fn reorder_filter_targets<C: FilterTargets + ?Sized>(source: &C) {
    let mut i: usize = 0;
    while i < source.count() {
        let target = match target_of(i, source.count()) {
            Target::Source => None,
            Target::Filter => Some(source.filter(i.wrapping_add(1))),
        };
        source.set_target(source.filter(i), target);
        i = i.wrapping_add(1);
    }
}
