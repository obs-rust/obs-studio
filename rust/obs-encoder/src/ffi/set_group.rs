//! The C ABI of `obs_encoder_set_group()`.
//!
//! A group's members, each member's group and the group mutexes go through their
//! owner ([`EncoderGroup`]). The started count, the validity check and the
//! reference pair are one-line C adapters
//! (`libobs/obs-encoder-set-group-fields.c.h`). The active, name and
//! destination-count calls are the existing libobs exports. The safe core
//! ([`crate::set_group`]) owns the order and every lock point, so the two group
//! mutexes are never held together.
use crate::set_group::{self as group, Host};
use core::ffi::{c_char, c_int, c_void};
use core::ptr::NonNull;
use obs_core::ffi::encoder_group::{EncoderGroup, group_of};

unsafe extern "C" {
    fn obs_encoder_set_group_valid(encoder: *const c_void) -> bool;
    fn obs_encoder_active(encoder: *const c_void) -> bool;
    fn obs_encoder_get_name(encoder: *const c_void) -> *const c_char;
    fn obs_encoder_group_num_started(group: *mut c_void) -> u32;
    fn obs_encoder_set_group_started(group: *const c_void) -> u32;
    fn obs_encoder_set_group_release(encoder: *mut c_void);
    fn obs_encoder_set_group_get_ref(encoder: *mut c_void) -> *mut c_void;
    fn blog(level: c_int, format: *const c_char, ...);
}

/// The members of the group whose mutex the core holds.
struct Native(Option<EncoderGroup>);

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
        // SAFETY: the caller keeps the live encoder, and moves it on no other
        // thread.
        unsafe { group_of(encoder) }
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
        // and not held by this thread; the core unlocks it before it returns.
        self.0 = Some(unsafe { EncoderGroup::lock(group) });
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

    fn leave(&mut self, _group: Self::Group, encoder: Self::Encoder) {
        if let Some(members) = &self.0 {
            // SAFETY: the encoder is live and a member of the locked group.
            unsafe { members.leave(encoder) }
        }
    }

    fn release(&mut self, encoder: Self::Encoder) {
        // SAFETY: the group owned this strong reference and its back-pointer
        // was just cleared, exactly as the original does before releasing.
        unsafe { obs_encoder_set_group_release(encoder.as_ptr()) }
    }

    fn unlock(&mut self, _group: Self::Group) {
        self.0 = None;
    }

    fn get_ref(&mut self, encoder: Self::Encoder) -> Option<Self::Encoder> {
        // SAFETY: the destination group's mutex is held; a live non-NULL
        // encoder gets one reference. NULL is the original's failure form.
        NonNull::new(unsafe { obs_encoder_set_group_get_ref(encoder.as_ptr()) })
    }

    fn join(&mut self, _group: Self::Group, reference: Self::Encoder) {
        if let Some(members) = &self.0 {
            // SAFETY: the reference get_ref() returned, to a live encoder that
            // is in no group.
            unsafe { members.join(reference) }
        }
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
    group::set_group(
        &mut Native(None),
        NonNull::new(encoder),
        NonNull::new(group),
    )
}
