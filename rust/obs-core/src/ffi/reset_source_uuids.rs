//! `obs_reset_source_uuids()` (#5520) over the registry of sources
//! ([`crate::ffi::context_registry`], #7702). The mutex and the UUID's retirement
//! and generation are C, behind the private adapters of
//! `libobs/obs-reset-source-uuids-fields.c.h`. The walk is the safe core's
//! ([`crate::reset_source_uuids`]).
use core::ffi::{CStr, c_char, c_void};
use core::ptr::NonNull;

use crate::context_registry::Place;
use crate::ffi::context_registry::{Held, Kind};
use crate::reset_source_uuids::{Uuids, reset_source_uuids};
use crate::source_walk::Listed;

unsafe extern "C" {
    fn obs_reset_source_uuids_lock();
    fn obs_reset_source_uuids_unlock();
    fn obs_reset_source_uuids_retire_uuid(ctx: *mut c_void);
    fn obs_reset_source_uuids_new_uuid(ctx: *mut c_void) -> *const c_char;
}

/// The core's sources, and the last UUID generated.
struct CoreSources(*const c_char);

impl Listed for CoreSources {
    type Source = NonNull<c_void>;
    fn lock(&mut self) {
        // SAFETY: the initialized core's sources mutex.
        unsafe { obs_reset_source_uuids_lock() }
    }
    fn unlock(&mut self) {
        // SAFETY: paired with this walk's own `lock`.
        unsafe { obs_reset_source_uuids_unlock() }
    }
    fn at(&mut self, place: Place) -> Option<(Place, NonNull<c_void>)> {
        // SAFETY: the walk calls this under the sources mutex.
        unsafe { Held::new(Kind::Source) }.at(place)
    }
}

impl Uuids for CoreSources {
    fn retire_uuid(&mut self, source: NonNull<c_void>) {
        // SAFETY: a listed source, under the mutex; `new_uuid` replaces the
        // UUID before anything reads it.
        unsafe { obs_reset_source_uuids_retire_uuid(source.as_ptr()) }
    }
    fn new_uuid(&mut self, source: NonNull<c_void>) {
        // SAFETY: a listed source whose old UUID is retired.
        self.0 = unsafe { obs_reset_source_uuids_new_uuid(source.as_ptr()) };
    }
    fn list_uuid(&mut self, source: NonNull<c_void>) {
        // SAFETY: the UUID that `new_uuid` just generated for this source,
        // under the mutex.
        unsafe {
            let uuid = CStr::from_ptr(self.0).to_bytes();
            Held::new(Kind::Source).rename(source, Some(uuid));
        }
    }
}

/// Gives every source a new UUID, keeping the order of the sources.
///
/// # Safety
/// As for the C function: the core is initialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_reset_source_uuids() {
    reset_source_uuids(&mut CoreSources(core::ptr::null()));
}
