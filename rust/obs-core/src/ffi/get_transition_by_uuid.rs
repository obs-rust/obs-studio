//! C ABI for `obs_get_transition_by_uuid()` over C-owned source lookup,
//! transition-type check and source release (`libobs/obs-get-transition-by-uuid-fields.c.h`).
use crate::get_transition_by_uuid::{self, Host};
use core::ffi::{c_char, c_void};
use core::ptr::{self, NonNull};

unsafe extern "C" {
    fn obs_get_transition_by_uuid_source(uuid: *const c_char) -> *mut c_void;
    fn obs_get_transition_by_uuid_is_transition(source: *const c_void) -> bool;
    fn obs_get_transition_by_uuid_release_source(source: *mut c_void);
}

struct Live;

impl Host for Live {
    type Uuid = *const c_char;
    type Source = NonNull<c_void>;

    fn get_source_by_uuid(&mut self, uuid: Self::Uuid) -> Option<Self::Source> {
        // SAFETY: the entry point borrows `uuid` under the same contract as
        // `obs_get_source_by_uuid()`, which returns NULL or a newly retained
        // strong source reference.
        NonNull::new(unsafe { obs_get_transition_by_uuid_source(uuid) })
    }

    fn is_transition(&mut self, source: Self::Source) -> bool {
        // SAFETY: `source` is a non-NULL retained reference just returned by
        // `get_source_by_uuid()`; C reads `source->info.type == OBS_SOURCE_TYPE_TRANSITION`.
        unsafe { obs_get_transition_by_uuid_is_transition(source.as_ptr().cast_const()) }
    }

    fn release_source(&mut self, source: Self::Source) {
        // SAFETY: `source` is the non-NULL retained reference from
        // `get_source_by_uuid()`, released once on non-transition rejection.
        unsafe { obs_get_transition_by_uuid_release_source(source.as_ptr()) };
    }
}

/// Look up a transition by UUID, returning a retained reference or NULL.
/// `EXPORT` in `obs.h` (`rust-exports.d`).
///
/// # Safety
/// `uuid` must satisfy the same lifetime and synchronization contracts as
/// `obs_get_source_by_uuid()`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_get_transition_by_uuid(uuid: *const c_char) -> *mut c_void {
    get_transition_by_uuid::get_transition_by_uuid(&mut Live, uuid)
        .map_or(ptr::null_mut(), NonNull::as_ptr)
}
