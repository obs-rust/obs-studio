//! Private-layout and native-operation bridge for encoder-group lifecycle. The
//! members and the lock go through their owner ([`EncoderGroup`]).
use crate::encoder_group_lifecycle::{self as lifecycle, Backend};
use core::ffi::c_void;
use core::ptr::NonNull;
use obs_core::ffi::encoder_group::EncoderGroup;

#[repr(C)]
pub struct GroupFields {
    pub started: *mut u32,
    pub destroy_on_stop: *mut bool,
}

unsafe extern "C" {
    fn obs_encoder_group_lifecycle_fields(group: *mut c_void) -> GroupFields;
    fn obs_encoder_group_lifecycle_alloc() -> *mut c_void;
    fn obs_encoder_group_lifecycle_free(group: *mut c_void);
    fn obs_encoder_group_lifecycle_init(group: *mut c_void) -> bool;
    fn obs_encoder_group_lifecycle_mutex_destroy(group: *mut c_void);
    fn obs_encoder_release(encoder: *mut c_void);
}
/// The group's members, while the core holds its mutex.
struct Native(Option<EncoderGroup>);
impl Backend for Native {
    type Group = *mut c_void;
    fn allocate_zeroed(&mut self) -> Self::Group {
        // SAFETY: libobs allocation has the original abort-on-OOM contract.
        unsafe { obs_encoder_group_lifecycle_alloc() }
    }
    fn init_mutex(&mut self, group: Self::Group) -> bool {
        // SAFETY: the core passes its fresh zeroed group exactly once.
        unsafe { obs_encoder_group_lifecycle_init(group) }
    }
    fn free_group(&mut self, group: Self::Group) {
        // SAFETY: the core has released the list and mutex, or init failed.
        unsafe { obs_encoder_group_lifecycle_free(group) }
    }
    fn lock(&mut self, group: Self::Group) {
        // SAFETY: the caller keeps this initialized native group alive, and the
        // value is dropped before the group goes.
        self.0 = NonNull::new(group).map(|group| unsafe { EncoderGroup::lock(group) });
    }
    fn unlock(&mut self, _group: Self::Group) {
        self.0 = None;
    }
    fn destroy_mutex(&mut self, group: Self::Group) {
        // SAFETY: the core just unlocked the mutex and no owner remains.
        unsafe { obs_encoder_group_lifecycle_mutex_destroy(group) }
    }
    fn started(&mut self, group: Self::Group) -> u32 {
        // SAFETY: the core holds the mutex; the private adapter borrows live fields.
        unsafe { *obs_encoder_group_lifecycle_fields(group).started }
    }
    fn defer(&mut self, group: Self::Group) {
        // SAFETY: the core holds the mutex and the group stays alive.
        unsafe {
            *obs_encoder_group_lifecycle_fields(group).destroy_on_stop = true;
        }
    }
    fn count(&mut self, _group: Self::Group) -> usize {
        self.0.as_ref().map_or(0, EncoderGroup::len)
    }
    fn clear_back_pointer(&mut self, _group: Self::Group, index: usize) {
        if let Some(members) = &self.0 {
            members.unlink(index);
        }
    }
    fn release(&mut self, _group: Self::Group, index: usize) {
        if let Some(encoder) = self.0.as_ref().and_then(|members| members.member(index)) {
            // SAFETY: the group owns this strong reference and its back-pointer is cleared.
            unsafe { obs_encoder_release(encoder.as_ptr()) }
        }
    }
    fn free_list(&mut self, _group: Self::Group) {
        if let Some(members) = &self.0 {
            members.free();
        }
    }
}

/// # Safety
/// The returned native allocation must be destroyed with the group API.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_group_create() -> *mut c_void {
    lifecycle::create(&mut Native(None)).unwrap_or(core::ptr::null_mut())
}

/// # Safety
/// `group` must be live with its mutex locked, and the caller must own teardown.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_group_actually_destroy(group: *mut c_void) {
    // SAFETY: the caller hands over the mutex it holds.
    let members = NonNull::new(group).map(|group| unsafe { EncoderGroup::from_locked(group) });
    lifecycle::actually_destroy(&mut Native(members), group);
}

/// # Safety
/// A non-null group must be live and obey the original C synchronization contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_group_destroy(group: *mut c_void) {
    lifecycle::destroy(&mut Native(None), (!group.is_null()).then_some(group));
}
