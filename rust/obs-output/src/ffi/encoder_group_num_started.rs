//! `obs_encoder_group_num_started()` over the owner of an encoder group
//! ([`EncoderGroup`]), whose guard is the group's mutex.
//!
//! Declared in `obs-internal.h` without `EXPORT`, so the shim stays hidden
//! (`rust-hidden.d/obs-output-encoder_group_num_started.txt`). The lock, the
//! one read and the unlock are the safe core's
//! ([`crate::encoder_group_num_started`]).
//!
//! Intentional difference, unreachable: a NULL group, which the C dereferences,
//! answers 0.
use core::ffi::c_void;
use core::ptr::NonNull;
use obs_core::ffi::encoder_group::EncoderGroup;

/// A live group, and its state while the core holds the mutex.
struct Group {
    group: NonNull<c_void>,
    locked: Option<EncoderGroup>,
}

impl crate::encoder_group_num_started::StartedCount for Group {
    fn lock(&mut self) {
        // SAFETY: the caller's live group, its mutex initialized and not held
        // by this thread; `unlock` drops the value.
        self.locked = Some(unsafe { EncoderGroup::lock(self.group) });
    }
    fn read(&mut self) -> u32 {
        self.locked.as_ref().map_or(0, EncoderGroup::started)
    }
    fn unlock(&mut self) {
        self.locked = None;
    }
}

/// The number of the group's encoders that have started, read under the
/// group's mutex.
///
/// # Safety
/// As for the C function: `group` is a live encoder group, not NULL, with
/// its mutex initialized and not held by this thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_group_num_started(group: *mut c_void) -> u32 {
    let Some(group) = NonNull::new(group) else {
        return 0;
    };
    crate::encoder_group_num_started::num_started(&mut Group {
        group,
        locked: None,
    })
}
