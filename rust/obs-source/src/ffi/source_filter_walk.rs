//! The walks of [`crate::filter_walk`] over a real source. Each source owns
//! its state through `obs_source.filter_walk_state`, NULL until the first
//! walk and freed with the source; `filter_mutex` guards it. The slot and
//! the destruction queue stay behind `obs-source-filter-walk-fields.c.h`.
use super::source_get_size::Libobs;
use super::source_refs::{obs_source_get_ref, obs_source_release};
use crate::filter_walk::{Begun, Walks};
use crate::get_size::Libobs as _;
use core::ffi::c_void;
use core::ptr::{NonNull, null_mut};

unsafe extern "C" {
    fn obs_source_filter_walk_state(source: *mut c_void) -> *mut *mut c_void;
    fn obs_source_filter_walk_release_later(filter: *mut c_void);
}

type Source = NonNull<c_void>;
type State = Walks<Source>;

/// A walk in progress. It keeps its source alive.
#[derive(Debug)]
pub struct Walk {
    /// The reference the walk took, NULL for a source that is going away.
    reference: *mut c_void,
    first: Option<Source>,
    begun: Begun,
}

/// The state of a source, if a walk ever began on it.
///
/// # Safety
/// The source is live, and this thread holds its `filter_mutex` (or is the
/// only one left with the source) while the state is used.
unsafe fn state<'a>(source: Source) -> Option<&'a mut State> {
    // SAFETY: the slot holds NULL or what `begin` stored; the caller's
    // lock makes this the only reference.
    unsafe {
        (*obs_source_filter_walk_state(source.as_ptr()))
            .cast::<State>()
            .as_mut()
    }
}

fn first(source: Source) -> Option<Source> {
    if Libobs.filter_count(source) == 0 {
        return None;
    }
    Libobs.filter(source, 0)
}

/// Begins a walk: every filter that is in the list at any time before
/// [`end`] stays alive until then.
///
/// # Safety
/// The source is live and this thread holds its `filter_mutex`.
pub unsafe fn begin(source: Source) -> Walk {
    // SAFETY: the caller's lock guards the slot and the state.
    let begun = unsafe {
        let slot = obs_source_filter_walk_state(source.as_ptr());
        if (*slot).is_null() {
            *slot = Box::into_raw(Box::new(State::default())).cast();
        }
        (*(*slot).cast::<State>()).begin()
    };
    Walk {
        // SAFETY: a live source.
        reference: unsafe { obs_source_get_ref(source.as_ptr()) },
        first: first(source),
        begun,
    }
}

/// [`begin`], taking the lock for it.
///
/// # Safety
/// The source is live.
pub unsafe fn begin_locked(source: Source) -> Walk {
    Libobs.lock_filters(source);
    // SAFETY: a live source, and the lock is held.
    let walk = unsafe { begin(source) };
    Libobs.unlock_filters(source);
    walk
}

/// Ends a walk; whether a filter left the list since it began or the list
/// now starts with another one.
///
/// # Safety
/// `walk` began on `source`, and this thread does not hold `filter_mutex`.
pub unsafe fn end(source: Source, walk: Walk) -> bool {
    Libobs.lock_filters(source);
    let moved = first(source) != walk.first;
    // SAFETY: the lock is held.
    let ended = unsafe { state(source) }.map(|state| state.end(walk.begun));
    Libobs.unlock_filters(source);

    let mut changed = moved;
    if let Some(ended) = ended {
        changed |= ended.changed;
        // The last release of a filter takes locks and sends signals, and
        // this thread may hold locks of its caller.
        for filter in ended.parked {
            // SAFETY: the reference the list held, given up once.
            unsafe { obs_source_filter_walk_release_later(filter.as_ptr()) };
        }
    }

    // The caller owns a reference for the whole call, as for every call with
    // a source, so this is not the last one. If a caller breaks that rule,
    // the source is destroyed here, under the caller's locks, as by the
    // caller's own release. A task per query would cost an allocation.
    // SAFETY: the reference `begin` took, or NULL.
    unsafe { obs_source_release(walk.reference) };
    changed
}

/// A filter left the list, or the list was replaced.
///
/// # Safety
/// The source is live and this thread holds its `filter_mutex`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_filter_left(source: *mut c_void) {
    let Some(source) = NonNull::new(source) else {
        return;
    };
    // SAFETY: the caller's contract. Without a state no walk is in progress,
    // and the next one starts to count from here.
    if let Some(state) = unsafe { state(source) } {
        state.left();
    }
}

/// Gives up the list's reference to a filter that has left the list, once no
/// walk can still use it.
///
/// # Safety
/// The source is live, the filter's reference is the caller's to give up, and
/// this thread does not hold `filter_mutex`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_filter_release(source: *mut c_void, filter: *mut c_void) {
    let (Some(source), Some(filter)) = (NonNull::new(source), NonNull::new(filter)) else {
        return;
    };
    Libobs.lock_filters(source);
    // SAFETY: the lock is held.
    let unused = match unsafe { state(source) } {
        Some(state) => state.release(filter),
        None => Some(filter),
    };
    Libobs.unlock_filters(source);
    if let Some(filter) = unused {
        // SAFETY: the caller's reference, given up once.
        unsafe { obs_source_release(filter.as_ptr()) };
    }
}

/// Frees the walks of a source that is being freed.
///
/// # Safety
/// No other thread uses the source any more, and no walk is in progress.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_filter_walks_free(source: *mut c_void) {
    if source.is_null() {
        return;
    }
    // SAFETY: the slot holds NULL or what `begin` stored, taken once.
    unsafe {
        let state = obs_source_filter_walk_state(source).replace(null_mut());
        if !state.is_null() {
            drop(Box::from_raw(state.cast::<State>()));
        }
    }
}
