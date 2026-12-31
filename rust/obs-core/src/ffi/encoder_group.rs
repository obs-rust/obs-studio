//! The owner of an encoder group's members (#7706): which encoders start
//! together, and each member's pointer back to its group.
//!
//! The list stays a `DARRAY` in `struct obs_encoder_group` and the pointer stays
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
use core::ptr::NonNull;

/// An encoder group's members, for as long as this thread holds the group's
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
pub unsafe fn group_of(_encoder: NonNull<c_void>) -> Option<NonNull<c_void>> {
    todo!()
}

impl EncoderGroup {
    /// Takes the group's mutex until the value is dropped.
    ///
    /// # Safety
    /// `group` is a live group that outlives the value, and this thread does not
    /// hold its mutex.
    pub unsafe fn lock(_group: NonNull<c_void>) -> Self {
        todo!()
    }

    /// The value for a mutex that this thread already holds.
    ///
    /// # Safety
    /// As [`EncoderGroup::lock`], but this thread holds the mutex, and nothing
    /// else unlocks it.
    #[must_use]
    pub unsafe fn from_locked(_group: NonNull<c_void>) -> Self {
        todo!()
    }

    /// Ends the value with the mutex still held, for
    /// [`EncoderGroup::from_locked`].
    #[must_use]
    pub fn into_locked(self) -> NonNull<c_void> {
        todo!()
    }

    /// `encoders.num`.
    #[must_use]
    pub fn len(&self) -> usize {
        todo!()
    }

    /// Whether the group has no members.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        todo!()
    }

    /// The member at `index`, `None` when there is none.
    #[must_use]
    pub fn member(&self, _index: usize) -> Option<NonNull<c_void>> {
        todo!()
    }

    /// Adds an encoder at the end and points it at this group. The group now has
    /// the caller's reference.
    ///
    /// # Safety
    /// `encoder` is live and in no group.
    pub unsafe fn join(&self, _encoder: NonNull<c_void>) {
        todo!()
    }

    /// Takes the encoder out of the list and clears its pointer. The caller now
    /// has the group's reference.
    ///
    /// # Safety
    /// `encoder` is live and in this group.
    pub unsafe fn leave(&self, _encoder: NonNull<c_void>) {
        todo!()
    }

    /// Clears the pointer of the member at `index` and returns the member, which
    /// stays in the list. The caller now has the group's reference.
    pub fn unlink(&self, _index: usize) -> Option<NonNull<c_void>> {
        todo!()
    }

    /// Frees the list, whose references are gone.
    pub fn free(&self) {
        todo!()
    }
}
