//! `obs_video_start_ready_encoder_groups()` over C-owned state: the core's
//! ready list and `encoder_group_mutex`, an encoder's group and the group's
//! mutex, counts, start timestamp and members, behind the private adapters
//! of `libobs/obs-video-start-ready-encoder-groups-fields.c.h`; the weak and
//! strong references through the encoder exports; and the alignment through
//! `obs_encoder_align_frame_rate_divisor()`.
//!
//! Declared in `obs-internal.h` without `EXPORT`, so the shim stays hidden
//! (`rust-hidden.d/obs-core-start_ready_encoder_groups.txt`). The order of
//! every lock, reference, alignment and release is the safe core's
//! ([`crate::start_ready_encoder_groups::start_ready_encoder_groups`]).
use core::ffi::c_void;
use core::ptr::NonNull;

/// `struct obs_core_video`, opaque here.
pub type Video = c_void;

unsafe extern "C" {
    fn obs_video_start_ready_encoder_groups_lock(video: *mut Video);
    fn obs_video_start_ready_encoder_groups_unlock(video: *mut Video);
    fn obs_video_start_ready_encoder_groups_count(video: *const Video) -> usize;
    fn obs_video_start_ready_encoder_groups_at(video: *const Video, index: usize) -> *mut c_void;
    fn obs_video_start_ready_encoder_groups_clear(video: *mut Video);
    fn obs_video_start_ready_encoder_groups_group(encoder: *const c_void) -> *mut c_void;
    fn obs_video_start_ready_encoder_groups_group_lock(group: *mut c_void);
    fn obs_video_start_ready_encoder_groups_group_unlock(group: *mut c_void);
    fn obs_video_start_ready_encoder_groups_group_started(group: *const c_void) -> u32;
    fn obs_video_start_ready_encoder_groups_group_count(group: *const c_void) -> usize;
    fn obs_video_start_ready_encoder_groups_group_member(
        group: *const c_void,
        index: usize,
    ) -> *mut c_void;
    fn obs_video_start_ready_encoder_groups_group_start(group: *const c_void) -> u64;
    fn obs_video_start_ready_encoder_groups_set_group_start(group: *mut c_void, start: u64);
    fn obs_weak_encoder_get_encoder(weak: *mut c_void) -> *mut c_void;
    fn obs_weak_encoder_release(weak: *mut c_void);
    fn obs_encoder_get_ref(encoder: *mut c_void) -> *mut c_void;
    fn obs_encoder_release(encoder: *mut c_void);
    fn obs_encoder_align_frame_rate_divisor(encoder: *mut c_void, timestamp: u64);
}

struct LibobsHost {
    video: *mut Video,
}

impl crate::start_ready_encoder_groups::Host for LibobsHost {
    type Weak = *mut c_void;
    type Encoder = *mut c_void;
    type Group = NonNull<c_void>;

    fn lock(&mut self) {
        // SAFETY: the caller's live core video; its encoder_group_mutex is
        // not held by this thread (locked once, unlocked once).
        unsafe { obs_video_start_ready_encoder_groups_lock(self.video) }
    }
    fn unlock(&mut self) {
        // SAFETY: called once, after `lock`.
        unsafe { obs_video_start_ready_encoder_groups_unlock(self.video) }
    }
    fn count(&mut self) -> usize {
        // SAFETY: read under encoder_group_mutex, which `lock` holds.
        unsafe { obs_video_start_ready_encoder_groups_count(self.video) }
    }
    fn at(&mut self, index: usize) -> *mut c_void {
        // SAFETY: `index < count()` under the same hold of the mutex.
        unsafe { obs_video_start_ready_encoder_groups_at(self.video, index) }
    }
    fn upgrade(&mut self, weak: *mut c_void) -> Option<*mut c_void> {
        // SAFETY: a listed weak reference (NULL tolerated by the export).
        let encoder = unsafe { obs_weak_encoder_get_encoder(weak) };
        (!encoder.is_null()).then_some(encoder)
    }
    fn release_weak(&mut self, weak: *mut c_void) {
        // SAFETY: the list owns one weak reference per entry; released once.
        unsafe { obs_weak_encoder_release(weak) }
    }
    fn group(&mut self, encoder: *mut c_void) -> Option<NonNull<c_void>> {
        // SAFETY: a live encoder: the upgrade took a strong reference.
        NonNull::new(unsafe { obs_video_start_ready_encoder_groups_group(encoder) })
    }
    fn lock_group(&mut self, group: NonNull<c_void>) {
        // SAFETY: the live encoder's group; its mutex is not held here.
        unsafe { obs_video_start_ready_encoder_groups_group_lock(group.as_ptr()) }
    }
    fn unlock_group(&mut self, group: NonNull<c_void>) {
        // SAFETY: called once, after `lock_group`.
        unsafe { obs_video_start_ready_encoder_groups_group_unlock(group.as_ptr()) }
    }
    fn started(&mut self, group: NonNull<c_void>) -> u32 {
        // SAFETY: read under the group mutex.
        unsafe { obs_video_start_ready_encoder_groups_group_started(group.as_ptr()) }
    }
    fn members(&mut self, group: NonNull<c_void>) -> usize {
        // SAFETY: read under the group mutex.
        unsafe { obs_video_start_ready_encoder_groups_group_count(group.as_ptr()) }
    }
    fn member(&mut self, group: NonNull<c_void>, index: usize) -> *mut c_void {
        // SAFETY: `index < members()` under the same hold of the group mutex.
        unsafe { obs_video_start_ready_encoder_groups_group_member(group.as_ptr(), index) }
    }
    fn start(&mut self, group: NonNull<c_void>) -> u64 {
        // SAFETY: read under the group mutex.
        unsafe { obs_video_start_ready_encoder_groups_group_start(group.as_ptr()) }
    }
    fn set_start(&mut self, group: NonNull<c_void>, start: u64) {
        // SAFETY: written under the group mutex.
        unsafe { obs_video_start_ready_encoder_groups_set_group_start(group.as_ptr(), start) }
    }
    fn get_ref(&mut self, encoder: *mut c_void) {
        // SAFETY: a member the group holds a strong reference to.
        unsafe { obs_encoder_get_ref(encoder) };
    }
    fn align(&mut self, encoder: *mut c_void, start: u64) {
        // SAFETY: a member referenced above; no group mutex is held.
        unsafe { obs_encoder_align_frame_rate_divisor(encoder, start) }
    }
    fn release(&mut self, encoder: *mut c_void) {
        // SAFETY: releases a strong reference this call took.
        unsafe { obs_encoder_release(encoder) }
    }
    fn clear(&mut self) {
        // SAFETY: under encoder_group_mutex, which `lock` holds.
        unsafe { obs_video_start_ready_encoder_groups_clear(self.video) }
    }
}

/// Start every queued encoder group whose last member just started, on the
/// frame video-io renders next, then empty the ready list.
///
/// # Safety
/// As for the C function: `video` is the live core video, its
/// `encoder_group_mutex` and every listed group's mutex are not held by this
/// thread, and every listed entry is a weak reference the list owns (or
/// NULL).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_video_start_ready_encoder_groups(video: *mut Video, frame_time: u64) {
    crate::start_ready_encoder_groups::start_ready_encoder_groups(
        &mut LibobsHost { video },
        frame_time,
    );
}
