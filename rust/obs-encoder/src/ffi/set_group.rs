//! The C ABI of `obs_encoder_set_group()`.
//!
//! The private encoder and encoder-group layout, the darrays and the group
//! mutexes stay in one-line C adapters
//! (`libobs/obs-encoder-set-group-fields.c.h`). The validity, active, name,
//! destination-count and reference calls are the existing libobs exports. The
//! safe core ([`crate::set_group`]) owns the order and every lock point, so
//! the two group mutexes are never held together.
use crate::set_group::{self as group, Host};
use core::ffi::{c_char, c_int, c_void};
use core::ptr::NonNull;

unsafe extern "C" {
    fn obs_encoder_set_group_valid(encoder: *const c_void) -> bool;
    fn obs_encoder_active(encoder: *const c_void) -> bool;
    fn obs_encoder_get_name(encoder: *const c_void) -> *const c_char;
    fn obs_encoder_group_num_started(group: *mut c_void) -> u32;
    fn obs_encoder_set_group_group_of(encoder: *const c_void) -> *mut c_void;
    fn obs_encoder_set_group_lock(group: *mut c_void);
    fn obs_encoder_set_group_started(group: *const c_void) -> u32;
    fn obs_encoder_set_group_erase(group: *mut c_void, encoder: *mut c_void);
    fn obs_encoder_set_group_clear(encoder: *mut c_void);
    fn obs_encoder_set_group_release(encoder: *mut c_void);
    fn obs_encoder_set_group_unlock(group: *mut c_void);
    fn obs_encoder_set_group_get_ref(encoder: *mut c_void) -> *mut c_void;
    fn obs_encoder_set_group_push_back(group: *mut c_void, reference: *mut c_void);
    fn obs_encoder_set_group_set(encoder: *mut c_void, group: *mut c_void);
    fn blog(level: c_int, format: *const c_char, ...);
}

struct Native;

impl Host for Native {
    type Encoder = NonNull<c_void>;
    type Group = NonNull<c_void>;

    fn valid(&mut self, encoder: Option<Self::Encoder>) -> bool {
        // SAFETY: NULL is the documented invalid form; otherwise the caller
        // keeps a live encoder. The adapter reads nothing for NULL.
        unsafe {
            obs_encoder_set_group_valid(
                encoder
                    .map_or(core::ptr::null_mut(), NonNull::as_ptr)
                    .cast(),
            )
        }
    }

    fn active(&mut self, encoder: Self::Encoder) -> bool {
        // SAFETY: valid() rejected NULL; the caller keeps the encoder alive.
        unsafe { obs_encoder_active(encoder.as_ptr()) }
    }

    fn log_already_active(&mut self, encoder: Self::Encoder) {
        // SAFETY: the encoder is live and its name borrows from it for the
        // duration of this call.
        let name = unsafe { obs_encoder_get_name(encoder.as_ptr()) };
        // SAFETY: a static terminated format taking one C string. `%s` keeps
        // the original NULL-name behavior.
        unsafe {
            blog(
                100,
                c"obs_encoder_set_group: encoder '%s' is already active".as_ptr(),
                name,
            )
        };
    }

    fn group_of(&mut self, encoder: Self::Encoder) -> Option<Self::Group> {
        // SAFETY: the caller keeps the live encoder; the adapter returns the
        // current private group pointer, which may be NULL.
        NonNull::new(unsafe { obs_encoder_set_group_group_of(encoder.as_ptr()) })
    }

    fn num_started(&mut self, group: Self::Group) -> u32 {
        // SAFETY: a live group; the export takes and releases its own mutex.
        unsafe { obs_encoder_group_num_started(group.as_ptr()) }
    }

    fn log_specified_started(&mut self) {
        // SAFETY: a static terminated format without conversion arguments.
        unsafe {
            blog(
                100,
                c"obs_encoder_set_group: specified group has started encoders".as_ptr(),
            )
        };
    }

    fn lock(&mut self, group: Self::Group) {
        // SAFETY: the caller keeps the group alive and its mutex initialized
        // and not held by this thread; the core unlocks the same group.
        unsafe { obs_encoder_set_group_lock(group.as_ptr()) }
    }

    fn started(&mut self, group: Self::Group) -> u32 {
        // SAFETY: the core holds this group's mutex and the group is alive.
        unsafe { obs_encoder_set_group_started(group.as_ptr()) }
    }

    fn log_old_started(&mut self, encoder: Self::Encoder) {
        // SAFETY: the old group's mutex was released before this line; the
        // encoder is still alive and its name borrows for this call.
        let name = unsafe { obs_encoder_get_name(encoder.as_ptr()) };
        // SAFETY: a static terminated format taking one C string.
        unsafe {
            blog(
                100,
                c"obs_encoder_set_group: encoder '%s' existing group has started encoders".as_ptr(),
                name,
            )
        };
    }

    fn erase(&mut self, group: Self::Group, encoder: Self::Encoder) {
        // SAFETY: the core holds the group's mutex and the encoder is a member.
        unsafe { obs_encoder_set_group_erase(group.as_ptr(), encoder.as_ptr()) }
    }

    fn clear_group(&mut self, encoder: Self::Encoder) {
        // SAFETY: the old group is locked; the encoder is live and still
        // owned by the caller until the release below.
        unsafe { obs_encoder_set_group_clear(encoder.as_ptr()) }
    }

    fn release(&mut self, encoder: Self::Encoder) {
        // SAFETY: the group owned this strong reference and its back-pointer
        // was just cleared, exactly as the original does before releasing.
        unsafe { obs_encoder_set_group_release(encoder.as_ptr()) }
    }

    fn unlock(&mut self, group: Self::Group) {
        // SAFETY: the core locked this group and owns the matching unlock.
        unsafe { obs_encoder_set_group_unlock(group.as_ptr()) }
    }

    fn get_ref(&mut self, encoder: Self::Encoder) -> Option<Self::Encoder> {
        // SAFETY: the destination group's mutex is held; a live non-NULL
        // encoder gets one reference. NULL is the original's failure form.
        NonNull::new(unsafe { obs_encoder_set_group_get_ref(encoder.as_ptr()) })
    }

    fn push_back(&mut self, group: Self::Group, reference: Self::Encoder) {
        // SAFETY: the destination group's mutex is held; the reference is the
        // one get_ref returned and the darray copies the pointer.
        unsafe { obs_encoder_set_group_push_back(group.as_ptr(), reference.as_ptr()) }
    }

    fn set_group(&mut self, encoder: Self::Encoder, group: Self::Group) {
        // SAFETY: the destination group's mutex is held and the encoder now
        // owns the group's reference.
        unsafe { obs_encoder_set_group_set(encoder.as_ptr(), group.as_ptr()) }
    }
}

/// Put an encoder into a group, move it, or take it out with a NULL group.
///
/// # Safety
/// A non-NULL encoder and group must be live, and the caller provides the
/// original C synchronization: the encoder is not concurrently destroyed and
/// the groups' mutexes are not held by this thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_set_group(encoder: *mut c_void, group: *mut c_void) -> bool {
    group::set_group(&mut Native, NonNull::new(encoder), NonNull::new(group))
}
