//! `get_mix_for_video()` (#6416) over C-owned state: the core's mix list,
//! its mutex and each mix's video output, behind the private adapters of
//! `libobs/obs-get-mix-for-video-fields.c.h`. The order of the lock, the
//! reads and the unlock, and which mix is returned, are the safe core's
//! ([`crate::get_mix_for_video::mix_for_video`]); nothing is written and no
//! reference is taken.
use core::ffi::c_void;
use core::ptr;

/// `struct obs_core_video_mix`, opaque here.
pub type Mix = c_void;
/// `video_t`, opaque here.
pub type Video = c_void;

unsafe extern "C" {
    fn obs_get_mix_for_video_lock();
    fn obs_get_mix_for_video_unlock();
    fn obs_get_mix_for_video_count() -> usize;
    fn obs_get_mix_for_video_at(index: usize) -> *mut Mix;
    fn obs_get_mix_for_video_video(mix: *const Mix) -> *mut Video;
}

struct Core;

impl crate::get_mix_for_video::MixList for Core {
    type Mix = *mut Mix;
    type Video = *mut Video;
    fn lock(&mut self) {
        // SAFETY: the live core's mixes_mutex, not held by this thread (the
        // core locks once and unlocks once).
        unsafe { obs_get_mix_for_video_lock() }
    }
    fn unlock(&mut self) {
        // SAFETY: called once, after `lock`.
        unsafe { obs_get_mix_for_video_unlock() }
    }
    fn count(&mut self) -> usize {
        // SAFETY: read under mixes_mutex, which `lock` holds.
        unsafe { obs_get_mix_for_video_count() }
    }
    fn at(&mut self, index: usize) -> *mut Mix {
        // SAFETY: `index < count()` under the same hold of mixes_mutex.
        unsafe { obs_get_mix_for_video_at(index) }
    }
    fn video(&mut self, mix: &*mut Mix) -> *mut Video {
        // SAFETY: a listed mix is live while mixes_mutex is held.
        unsafe { obs_get_mix_for_video_video(*mix) }
    }
}

/// The core's video mix whose video output is `video`, or NULL.
///
/// # Safety
/// As for the C function: the core is initialized, its `mixes_mutex` is not
/// held by this thread, and every listed mix is live. `video` is only
/// compared, never read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn get_mix_for_video(video: *mut Video) -> *mut Mix {
    crate::get_mix_for_video::mix_for_video(&mut Core, &video).unwrap_or(ptr::null_mut())
}
