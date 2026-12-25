//! C ABI for `libobs/obs-source-async-filter.c.h`: `filter_async_video()`,
//! which `filter_frame()` calls on the video thread for an async source's
//! frame, and `filter_async_audio()`, which `obs_source_output_audio()`
//! (and its seam) calls with `filter_mutex` held. Both are declared in
//! `obs-internal.h` without `EXPORT`, so the shims stay hidden
//! (`rust-hidden.d`).
//!
//! Runs the safe core ([`crate::async_filter`]) over the C-owned source:
//! `filter_mutex`, the filter list, each filter's fields and the callback
//! calls are one access each through the adapters of
//! `obs-source-async-filter-fields.c.h`. Like the C, nothing checks the
//! source: the callers pass a live one. The frame and the packet cross as
//! they are; neither is read here.
//!
//! One addition to the C: the lock and the running filter are noted for the
//! lock-order check of `gs_enter_context` ([`obs_util::lock_order`], #7690).

use core::ffi::{CStr, c_char, c_void};
use core::ptr::{NonNull, null_mut};

use crate::async_filter::{self, Host};

use obs_util::lock_order::{self, Lock};

unsafe extern "C" {
    fn obs_source_async_filter_lock(source: *mut c_void);
    fn obs_source_async_filter_unlock(source: *mut c_void);
    fn obs_source_async_filter_count(source: *const c_void) -> usize;
    fn obs_source_async_filter_get(source: *const c_void, index: usize) -> *mut c_void;
    fn obs_source_async_filter_enabled(filter: *const c_void) -> bool;
    fn obs_source_async_filter_has_data(filter: *const c_void) -> bool;
    fn obs_source_async_filter_has_video(filter: *const c_void) -> bool;
    fn obs_source_async_filter_has_audio(filter: *const c_void) -> bool;
    fn obs_source_async_filter_video(filter: *mut c_void, frame: *mut c_void) -> *mut c_void;
    fn obs_source_get_id(source: *const c_void) -> *const c_char;
    fn obs_source_async_filter_audio(filter: *mut c_void, audio: *mut c_void) -> *mut c_void;
}

/// The caller's live source.
#[derive(Clone, Copy)]
struct Source(*mut c_void);

/// One of its filters, as the list holds it.
#[derive(Clone, Copy)]
struct Filter(*mut c_void);

/// A non-null frame or audio packet, passed on as it is.
#[derive(Clone, Copy)]
struct Data(NonNull<c_void>);

fn data(ptr: *mut c_void) -> Option<Data> {
    NonNull::new(ptr).map(Data)
}

fn ptr(data: Option<Data>) -> *mut c_void {
    data.map_or(null_mut(), |d| d.0.as_ptr())
}

/// Runs a filter's callback, noting the filter for the lock-order check.
fn run<R>(filter: Filter, callback: impl FnOnce() -> R) -> R {
    match NonNull::new(filter.0) {
        Some(filter) => lock_order::run_filter(filter, id, callback),
        None => callback(),
    }
}

/// The id of a filter whose callback runs.
fn id(filter: NonNull<c_void>) -> String {
    // SAFETY: `run` hands over a live filter, which its source's list keeps
    // while its callback runs.
    let id = unsafe { obs_source_get_id(filter.as_ptr()) };
    if id.is_null() {
        return String::from("?");
    }
    // SAFETY: a source's id is NUL-terminated and lives as long as the source.
    unsafe { CStr::from_ptr(id) }.to_string_lossy().into_owned()
}

/// The live libobs source the caller hands over.
struct Libobs;

// SAFETY (every method): `source` is the caller's live, non-null source, a
// filter one the list held when the core read it, and an index below the
// count read before, as the core calls them.
impl Host for Libobs {
    type Source = Source;
    type Filter = Filter;
    type Frame = Data;
    type Audio = Data;
    fn lock_filters(&self, source: Source) {
        // SAFETY: a live source.
        unsafe { obs_source_async_filter_lock(source.0) };
        lock_order::locked(Lock::Filter);
    }
    fn unlock_filters(&self, source: Source) {
        // SAFETY: a live source whose mutex this thread holds.
        unsafe { obs_source_async_filter_unlock(source.0) };
        lock_order::unlocked(Lock::Filter);
    }
    fn filter_count(&self, source: Source) -> usize {
        // SAFETY: a live source.
        unsafe { obs_source_async_filter_count(source.0) }
    }
    fn filter(&self, source: Source, index: usize) -> Filter {
        // SAFETY: a live source, `index` below the count read before.
        Filter(unsafe { obs_source_async_filter_get(source.0, index) })
    }
    fn enabled(&self, filter: Filter) -> bool {
        // SAFETY: a filter of the list.
        unsafe { obs_source_async_filter_enabled(filter.0) }
    }
    fn has_data(&self, filter: Filter) -> bool {
        // SAFETY: a filter of the list.
        unsafe { obs_source_async_filter_has_data(filter.0) }
    }
    fn has_filter_video(&self, filter: Filter) -> bool {
        // SAFETY: a filter of the list.
        unsafe { obs_source_async_filter_has_video(filter.0) }
    }
    fn has_filter_audio(&self, filter: Filter) -> bool {
        // SAFETY: a filter of the list.
        unsafe { obs_source_async_filter_has_audio(filter.0) }
    }
    fn filter_video(&self, filter: Filter, frame: Option<Data>) -> Option<Data> {
        run(filter, || {
            // SAFETY: a filter of the list with data and the callback.
            data(unsafe { obs_source_async_filter_video(filter.0, ptr(frame)) })
        })
    }
    fn filter_audio(&self, filter: Filter, audio: Option<Data>) -> Option<Data> {
        run(filter, || {
            // SAFETY: a filter of the list with data and the callback.
            data(unsafe { obs_source_async_filter_audio(filter.0, ptr(audio)) })
        })
    }
}

/// `filter_async_video(source, in)`.
///
/// # Safety
/// `source` is a live source; `frame` is what its filters take.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn filter_async_video(
    source: *mut c_void,
    frame: *mut c_void,
) -> *mut c_void {
    ptr(async_filter::filter_async_video(
        &Libobs,
        Source(source),
        data(frame),
    ))
}

/// `filter_async_audio(source, in)`.
///
/// # Safety
/// `source` is a live source whose `filter_mutex` the caller holds; `audio`
/// is what its filters take.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn filter_async_audio(
    source: *mut c_void,
    audio: *mut c_void,
) -> *mut c_void {
    ptr(async_filter::filter_async_audio(
        &Libobs,
        Source(source),
        data(audio),
    ))
}
