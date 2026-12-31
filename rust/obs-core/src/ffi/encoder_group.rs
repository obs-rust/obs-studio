//! The owner of an encoder group (#7706): which encoders start together, each
//! member's pointer back to its group, and the group's state (how many run, when
//! they start, and the settings change they apply together).
//!
//! The list and the state stay in `struct obs_encoder_group` and the pointer stays
//! in `struct obs_encoder`, with no copy here: the unchanged C tests read and
//! write them ("C-stored" in the ownership rules of
//! `docs/rust-port/testing-policy.md`).
//!
//! [`EncoderGroup`] is the way to them. [`EncoderGroup::lock`] takes the group's
//! own mutex and dropping the value unlocks it. The mutex is not recursive.
//!
//! The list has one strong reference to each member. The owner stores and
//! forgets them; whoever adds a member takes the reference and whoever removes
//! it releases it. The pointer back is not a reference: it is cleared when the
//! encoder leaves or the group goes.
//!
//! No intentional differences from C.

use core::ffi::c_void;
use core::marker::PhantomData;
use core::mem::ManuallyDrop;
use core::ptr::NonNull;

use obs_util::ffi::darray::{darray, darray_erase, darray_free, darray_push_back};

/// The size of a member, a `struct obs_encoder *`.
const MEMBER: usize = size_of::<*mut c_void>();

unsafe extern "C" {
    fn obs_encoder_group_members(group: *mut c_void) -> *mut darray;
    fn obs_encoder_group_link(encoder: *mut c_void) -> *mut *mut c_void;
    // C locks its own mutex: on Windows, Rust can link another pthread library.
    fn obs_encoder_group_lock(group: *mut c_void);
    fn obs_encoder_group_unlock(group: *mut c_void);
}

/// The reconfigure fields of `struct obs_encoder_group`, by which the members
/// apply new settings on the same frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Reconfig {
    /// The request counter; 0 is "no request yet".
    pub request: u64,
    /// The pts on which the encoders apply the current request.
    pub next_pts: i64,
    /// The encoders that took the current request.
    pub updated_next_pts: u32,
    /// The encoders that applied the current request.
    pub reconfigured: u32,
    /// Start a new request once all applied this one.
    pub again: bool,
}

/// An encoder group's members and state, for as long as this thread holds the group's
/// mutex.
#[derive(Debug)]
pub struct EncoderGroup {
    group: NonNull<c_void>,
    /// The thread that locks the mutex unlocks it: neither `Send` nor `Sync`.
    thread: PhantomData<*mut ()>,
}

/// The group an encoder is in, `None` for none.
///
/// # Safety
/// `encoder` is live, and no other thread moves it between groups meanwhile.
#[must_use]
pub unsafe fn group_of(encoder: NonNull<c_void>) -> Option<NonNull<c_void>> {
    // SAFETY: a live encoder, whose pointer nobody writes meanwhile.
    NonNull::new(unsafe { *obs_encoder_group_link(encoder.as_ptr()) })
}

impl Drop for EncoderGroup {
    #[inline]
    fn drop(&mut self) {
        // SAFETY: a live group whose mutex this thread holds.
        unsafe { obs_encoder_group_unlock(self.group.as_ptr()) };
    }
}

// SAFETY (every method): the list of the live group, which this thread has to
// itself until the value is dropped. Its array has `num` valid pointers,
// allocated by bmem. No method keeps a reference or calls out.
impl EncoderGroup {
    #[inline]
    fn list(&self) -> *mut darray {
        // SAFETY: a live group.
        unsafe { obs_encoder_group_members(self.group.as_ptr()) }
    }

    /// Takes the group's mutex until the value is dropped.
    ///
    /// # Safety
    /// `group` is a live group that outlives the value, and this thread does not
    /// hold its mutex.
    pub unsafe fn lock(group: NonNull<c_void>) -> Self {
        // SAFETY: a live group whose mutex this thread does not hold.
        unsafe { obs_encoder_group_lock(group.as_ptr()) };
        // SAFETY: just locked, and unlocked by the value alone.
        unsafe { Self::from_locked(group) }
    }

    /// The value for a mutex that this thread already holds.
    ///
    /// # Safety
    /// As [`EncoderGroup::lock`], but this thread holds the mutex, and nothing
    /// else unlocks it.
    #[must_use]
    pub unsafe fn from_locked(group: NonNull<c_void>) -> Self {
        Self {
            group,
            thread: PhantomData,
        }
    }

    /// Ends the value with the mutex still held, for
    /// [`EncoderGroup::from_locked`].
    #[must_use]
    pub fn into_locked(self) -> NonNull<c_void> {
        ManuallyDrop::new(self).group
    }

    /// `encoders.num`.
    #[must_use]
    pub fn len(&self) -> usize {
        // SAFETY: the list of the live group, under its mutex.
        unsafe { (*self.list()).num }
    }

    /// Whether the group has no members.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The member at `index`, `None` when there is none.
    #[must_use]
    pub fn member(&self, index: usize) -> Option<NonNull<c_void>> {
        if index >= self.len() {
            return None;
        }
        // SAFETY: see the impl; there is such a member.
        NonNull::new(unsafe { *(*self.list()).array.cast::<*mut c_void>().add(index) })
    }

    /// Adds an encoder at the end and points it at this group. The group now has
    /// the caller's reference.
    ///
    /// # Safety
    /// `encoder` is live and in no group.
    pub unsafe fn join(&self, encoder: NonNull<c_void>) {
        let member = encoder.as_ptr();
        // SAFETY: see the impl; the pointer to the live encoder is copied.
        unsafe { darray_push_back(MEMBER, self.list(), (&raw const member).cast()) };
        // SAFETY: a live encoder.
        unsafe { *obs_encoder_group_link(member) = self.group.as_ptr() };
    }

    /// Takes the encoder out of the list and clears its pointer. The caller now
    /// has the group's reference.
    ///
    /// # Safety
    /// `encoder` is live and in this group.
    pub unsafe fn leave(&self, encoder: NonNull<c_void>) {
        if let Some(index) = (0..self.len()).find(|&i| self.member(i) == Some(encoder)) {
            // SAFETY: see the impl; there is such a member.
            unsafe { darray_erase(MEMBER, self.list(), index) };
        }
        // SAFETY: a live encoder.
        unsafe { *obs_encoder_group_link(encoder.as_ptr()) = core::ptr::null_mut() };
    }

    /// Clears the pointer of the member at `index` and returns the member, which
    /// stays in the list. The caller now has the group's reference.
    pub fn unlink(&self, index: usize) -> Option<NonNull<c_void>> {
        let encoder = self.member(index)?;
        // SAFETY: the group's reference keeps its member alive.
        unsafe { *obs_encoder_group_link(encoder.as_ptr()) = core::ptr::null_mut() };
        Some(encoder)
    }

    /// Frees the list, whose references are gone.
    pub fn free(&self) {
        // SAFETY: see the impl.
        unsafe { darray_free(self.list()) };
    }

    /// `num_encoders_started`: how many members run.
    #[must_use]
    pub fn started(&self) -> u32 {
        todo!()
    }

    /// Sets [`EncoderGroup::started`].
    pub fn set_started(&self, _value: u32) {
        todo!()
    }

    /// The frame on which the members start, 0 before that is known.
    #[must_use]
    pub fn start_timestamp(&self) -> u64 {
        todo!()
    }

    /// Sets [`EncoderGroup::start_timestamp`].
    pub fn set_start_timestamp(&self, _value: u64) {
        todo!()
    }

    /// The least common multiple of the members' frame rate divisors.
    #[must_use]
    pub fn divisors_lcm(&self) -> u32 {
        todo!()
    }

    /// Sets [`EncoderGroup::divisors_lcm`].
    pub fn set_divisors_lcm(&self, _value: u32) {
        todo!()
    }

    /// Whether the last stop destroys the group.
    #[must_use]
    pub fn destroy_on_stop(&self) -> bool {
        todo!()
    }

    /// Sets [`EncoderGroup::destroy_on_stop`].
    pub fn set_destroy_on_stop(&self, _value: bool) {
        todo!()
    }

    /// A copy of the reconfigure fields.
    #[must_use]
    pub fn reconfig(&self) -> Reconfig {
        todo!()
    }

    /// Stores the reconfigure fields.
    pub fn set_reconfig(&self, _value: &Reconfig) {
        todo!()
    }
}
