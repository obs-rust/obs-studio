//! `obs_source_filter_set_order()`: the filter move behind the filters
//! dialog's up and down buttons and obs-websocket's filter index helper,
//! with `move_filter_dir()`, its walks `find_next_filter()` and
//! `find_prev_filter()`, and the retarget of every filter after a move.
//!
//! The movement, walk and target rules are [`crate::source_filter_chain`]'s;
//! this is the C around them: the lock, the lookup, the list move, the
//! `filter_target` writes and the `reorder_filters` signal, each through
//! [`FilterChain`].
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

use crate::filter_targets::{FilterTargets, reorder_filter_targets};
use crate::source_filter_chain::{Route, edge_move, move_route, same_kind, walk_step};
use core::ffi::CStr;

/// The public function named in the NULL diagnostics.
pub const SET_ORDER_FUNCTION: &CStr = c"obs_source_filter_set_order";
/// The public function named in the NULL diagnostics of the absolute-index
/// move.
pub const SET_INDEX_FUNCTION: &CStr = c"obs_source_filter_set_index";
/// The parameter a NULL source is logged as.
pub const SOURCE_PARAMETER: &CStr = c"source";
/// The parameter a NULL filter is logged as.
pub const FILTER_PARAMETER: &CStr = c"filter";

/// What the filter list moves do with a live source's filter list, in the
/// order they ask. The absolute-index move ([`set_index()`]) asks for no
/// more than this.
pub trait FilterChain {
    /// A filter handle, compared by identity.
    type Filter: Copy + PartialEq;
    /// Takes `filter_mutex`.
    fn lock(&self);
    /// `filters.num`, read now.
    fn count(&self) -> usize;
    /// `filters.array[index]`, read now; `index` is below [`Self::count`].
    fn filter(&self, index: usize) -> Self::Filter;
    /// `da_move_item(filters, from, to)`; both are below [`Self::count`].
    fn move_filter(&self, from: usize, to: usize);
    /// `filter->filter_target = target`, the source for `None`.
    fn set_target(&self, filter: Self::Filter, target: Option<Self::Filter>);
    /// Releases `filter_mutex`.
    fn unlock(&self);
    /// Signals `reorder_filters` on the source's own handler.
    fn signal(&self);
}

/// What the directed move reads on top of [`FilterChain`]: the walk to the
/// next filter of the same kind needs the filters' output flags.
pub trait FilterFlags: FilterChain {
    /// `filter->info.output_flags`, read now.
    fn flags(&self, filter: Self::Filter) -> u32;
}

/// `None` is a NULL source, logged as ([`SET_ORDER_FUNCTION`],
/// [`SOURCE_PARAMETER`]); then a `None` filter is logged as
/// ([`SET_ORDER_FUNCTION`], [`FILTER_PARAMETER`]). Otherwise, under the
/// lock, the filter is looked up and moved as `movement` says, every filter
/// retargeted after a move, and `reorder_filters` signalled after the
/// unlock, only when it moved.
pub fn set_order<C: FilterFlags>(
    source: Option<&C>,
    filter: Option<C::Filter>,
    movement: i32,
    log: impl FnOnce(&'static CStr, &'static CStr),
) {
    let Some(source) = source else {
        log(SET_ORDER_FUNCTION, SOURCE_PARAMETER);
        return;
    };
    let Some(filter) = filter else {
        log(SET_ORDER_FUNCTION, FILTER_PARAMETER);
        return;
    };
    source.lock();
    let moved = move_filter_dir(source, filter, movement);
    source.unlock();
    if moved {
        source.signal();
    }
}

/// `None` is a NULL source, logged as ([`SET_INDEX_FUNCTION`],
/// [`SOURCE_PARAMETER`]); then a `None` filter is logged as
/// ([`SET_INDEX_FUNCTION`], [`FILTER_PARAMETER`]). Otherwise, under the
/// lock, the filter is looked up and moved to `index` — an absolute
/// position, unlike [`set_order()`]'s movement — every filter retargeted,
/// and `reorder_filters` signalled after the unlock whenever the filter was
/// moved, even when `index` is the one it already had.
///
/// An `index` at or past the count moves nothing: the filter is found, and
/// nothing is retargeted or signalled (#6511). `da_move_item()` would read
/// and write past the list, and the filters dialog passes `(size_t)-1` when
/// the neighbour it reads was removed meanwhile.
pub fn set_index<C: FilterChain>(
    source: Option<&C>,
    filter: Option<C::Filter>,
    index: usize,
    log: impl FnOnce(&'static CStr, &'static CStr),
) {
    let Some(source) = source else {
        log(SET_INDEX_FUNCTION, SOURCE_PARAMETER);
        return;
    };
    let Some(filter) = filter else {
        log(SET_INDEX_FUNCTION, FILTER_PARAMETER);
        return;
    };
    source.lock();
    let moved = set_filter_index(source, filter, index);
    source.unlock();
    if moved {
        source.signal();
    }
}

/// `set_filter_index()`: whether the filter was found inside a list that
/// reaches `index` (and moved and every filter retargeted).
fn set_filter_index<C: FilterChain>(source: &C, filter: C::Filter, index: usize) -> bool {
    let Some((idx, count)) = find_counted(source, filter) else {
        return false;
    };
    if index >= count {
        return false;
    }
    source.move_filter(idx, index);
    retarget(source);
    true
}

/// `move_filter_dir()`: whether the filter moved (and every filter was
/// retargeted).
fn move_filter_dir<C: FilterFlags>(source: &C, filter: C::Filter, movement: i32) -> bool {
    let Some(idx) = find(source, filter) else {
        return false;
    };
    let to = match move_route(movement) {
        Route::Up => walk(source, filter, idx, true),
        Route::Down => walk(source, filter, idx, false),
        route @ (Route::Top | Route::Bottom) => edge_move(route == Route::Top, idx, source.count()),
        // The C's answer for a movement outside the enum, which move_route()
        // never gives: no move, but a retarget.
        Route::Retarget => {
            retarget(source);
            return true;
        }
        Route::Stay => None,
    };
    let Some(to) = to else {
        return false;
    };
    source.move_filter(idx, to);
    retarget(source);
    true
}

/// `da_find()`: the first index holding `filter`, the count read before
/// each entry.
fn find<C: FilterChain>(source: &C, filter: C::Filter) -> Option<usize> {
    find_counted(source, filter).map(|(index, _)| index)
}

/// [`find()`], with the count read just before the entry that matched: the
/// list's length under the held lock, read no more often than `da_find()`
/// read it.
fn find_counted<C: FilterChain>(source: &C, filter: C::Filter) -> Option<(usize, usize)> {
    let mut index = 0;
    loop {
        let count = source.count();
        if index >= count {
            return None;
        }
        if source.filter(index) == filter {
            return Some((index, count));
        }
        index = index.wrapping_add(1);
    }
}

/// `find_next_filter()` (`up`) and `find_prev_filter()`: from `idx`, the
/// nearest filter of the same kind as `filter`, which is read again at every
/// step, as the C's recursion did.
fn walk<C: FilterFlags>(source: &C, filter: C::Filter, idx: usize, up: bool) -> Option<usize> {
    let mut cur = idx;
    loop {
        let cur_flags = source.flags(filter);
        let next = walk_step(up, cur, source.count())?;
        if same_kind(cur_flags, source.flags(source.filter(next))) {
            return Some(next);
        }
        cur = next;
    }
}

/// The retarget of `reorder_filter_targets()` ([`crate::filter_targets`]):
/// each filter, from the first, targets the next one, the last one the
/// source.
fn retarget<C: FilterChain>(source: &C) {
    reorder_filter_targets(&Targets(source));
}

/// A [`FilterChain`]'s list as [`FilterTargets`].
struct Targets<'a, C>(&'a C);

impl<C: FilterChain> FilterTargets for Targets<'_, C> {
    type Filter = C::Filter;
    fn count(&self) -> usize {
        self.0.count()
    }
    fn filter(&self, index: usize) -> C::Filter {
        self.0.filter(index)
    }
    fn set_target(&self, filter: C::Filter, target: Option<C::Filter>) {
        self.0.set_target(filter, target);
    }
}
