//! `add_ready_encoder_group()` over C-owned state: the core's
//! `encoder_group_mutex` and `ready_encoder_groups`, behind the private
//! adapters of `libobs/obs-add-ready-encoder-group-fields.c.h`, and the
//! encoder's weak reference through the `obs_encoder_get_weak_encoder()`
//! export.
//!
//! Declared in `obs-internal.h` without `EXPORT`, so the shim stays hidden
//! (`rust-hidden.d/obs-core-add_ready_encoder_group.txt`). The order of the
//! weak reference, lock, append and unlock is the safe core's
//! ([`crate::add_ready_encoder_group::add_ready_encoder_group`]); nothing
//! else in the encoder or the core is touched.
use core::ffi::c_void;
use core::ptr::{NonNull, null_mut};

use obs_util::ffi::darray::{darray, darray_push_back};

unsafe extern "C" {
    fn obs_encoder_get_weak_encoder(encoder: *mut c_void) -> *mut c_void;
    fn obs_add_ready_encoder_group_lock();
    fn obs_add_ready_encoder_group_unlock();
    fn obs_add_ready_encoder_group_list() -> *mut darray;
}

struct LibobsHost {
    encoder: *mut c_void,
}

impl crate::add_ready_encoder_group::Host for LibobsHost {
    type Weak = NonNull<c_void>;
    fn get_weak(&mut self) -> Option<NonNull<c_void>> {
        // SAFETY: the caller's live encoder; the export takes one weak
        // reference to its control, or returns NULL when it has none.
        NonNull::new(unsafe { obs_encoder_get_weak_encoder(self.encoder) })
    }
    fn lock(&mut self) {
        // SAFETY: the live core's encoder_group_mutex, not held by this
        // thread (locked once and unlocked once).
        unsafe { obs_add_ready_encoder_group_lock() }
    }
    fn push(&mut self, weak: Option<NonNull<c_void>>) {
        let weak = weak.map_or(null_mut(), NonNull::as_ptr);
        // SAFETY: the core's ready list, a `DARRAY(obs_weak_encoder_t *)`
        // whose storage came from bmalloc, under encoder_group_mutex, which
        // `lock` holds; one pointer-sized element is copied from `weak`.
        unsafe {
            darray_push_back(
                size_of::<*mut c_void>(),
                obs_add_ready_encoder_group_list(),
                (&raw const weak).cast(),
            )
        };
    }
    fn unlock(&mut self) {
        // SAFETY: called once, after `lock`.
        unsafe { obs_add_ready_encoder_group_unlock() }
    }
}

/// Queue a started encoder group for the graphics thread.
///
/// # Safety
/// As for the C function: `encoder` is a live encoder, the core global is
/// initialized, and this thread does not hold its `encoder_group_mutex`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn add_ready_encoder_group(encoder: *mut c_void) {
    crate::add_ready_encoder_group::add_ready_encoder_group(&mut LibobsHost { encoder });
}
