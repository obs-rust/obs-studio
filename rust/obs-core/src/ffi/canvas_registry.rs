//! The list of one canvas's sources, a [`crate::context_registry::Registry`]
//! in `canvas->sources_registry` (#7702), for the C adapters of the canvas's
//! list and lifecycle. The canvas's `sources_mutex` guards it. Private symbols
//! of libobs (`rust-hidden.d/obs-core-canvas_registry.txt`).
//!
//! The lookups by name ([`super::context_lookup`]), the rename
//! ([`super::context_setname`]) and the walk ([`super::enum_sources`]) use the
//! registry directly.
use core::ffi::c_void;
use core::ptr::{self, NonNull};

use crate::context_registry::Place;
use crate::ffi::context_names::obs_context_name_hints_forget;
use crate::ffi::context_registry::Held;
use crate::ffi::context_table_names::{self, obs_context_data, pthread_mutex_t};

type Slot = *mut *mut c_void;

/// The registry at `slot`, or `None` for a NULL one.
///
/// # Safety
/// As [`Held::of_canvas`] for a slot that is not NULL.
unsafe fn held(slot: Slot) -> Option<Held> {
    // SAFETY: by contract.
    NonNull::new(slot).map(|slot| unsafe { Held::of_canvas(slot) })
}

fn remove(sources: &Held, context: NonNull<c_void>) {
    sources.remove(context);
    // A name is free again (#6515, #7778).
    obs_context_name_hints_forget(sources.as_table());
}

/// Adds `context` as the newest source, renamed when its name is taken. Takes
/// `mutex` and keeps it in the context, as `obs_context_data_insert_name()`.
///
/// # Safety
/// `slot` is the `sources_registry` of a live canvas and `mutex` its
/// `sources_mutex`; `context` is a live source's, in no canvas.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_canvas_registry_insert(
    slot: Slot,
    mutex: *mut pthread_mutex_t,
    context: *mut obs_context_data,
) {
    let (Some(slot), Some(mutex), Some(context)) = (
        NonNull::new(slot),
        NonNull::new(mutex),
        NonNull::new(context),
    ) else {
        panic!("obs_canvas_registry_insert: NULL registry, mutex or context");
    };
    // SAFETY: by contract; the insert uses the registry under `mutex`.
    unsafe { context_table_names::insert_in(Held::of_canvas(slot), context, mutex) }
}

/// Takes `context` out; nothing when it is not in the list.
///
/// # Safety
/// `slot` is the `sources_registry` of a live canvas whose `sources_mutex` this
/// thread holds.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_canvas_registry_remove(slot: Slot, context: *mut obs_context_data) {
    // SAFETY: by contract.
    if let (Some(sources), Some(context)) = (unsafe { held(slot) }, NonNull::new(context)) {
        remove(&sources, context.cast());
    }
}

/// Whether `context` is in the list.
///
/// # Safety
/// As [`obs_canvas_registry_remove`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_canvas_registry_contains(
    slot: Slot,
    context: *mut obs_context_data,
) -> bool {
    // SAFETY: by contract.
    match (unsafe { held(slot) }, NonNull::new(context)) {
        (Some(sources), Some(context)) => sources.contains(context.cast()),
        _ => false,
    }
}

/// Takes the oldest source out and returns it; NULL when the list is empty.
///
/// # Safety
/// As [`obs_canvas_registry_remove`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_canvas_registry_take(slot: Slot) -> *mut obs_context_data {
    // SAFETY: by contract.
    let Some(sources) = (unsafe { held(slot) }) else {
        return ptr::null_mut();
    };
    let Some((_, oldest)) = sources.at(Place::default()) else {
        return ptr::null_mut();
    };
    remove(&sources, oldest);
    oldest.as_ptr().cast()
}
