//! C ABI for `libobs/obs-source-signal-audio-data.c.h`:
//! `source_signal_audio_data()`, declared in `obs-internal.h` without
//! `EXPORT` (the last step of `source_output_audio_data()` and of the
//! audio-output seam), so the shim stays hidden (`rust-hidden.d`).
//!
//! Runs the safe core ([`crate::signal_audio_data`]) over the source's
//! private audio capture list, which stays C-owned: the list's
//! `struct darray` and `audio_cb_mutex` are reached through the adapters in
//! `obs-source-audio-capture-callback-fields.c.h`, the same list
//! `obs_source_add_audio_capture_callback()` fills. Each entry is copied
//! from the array as it is when it is called, as the C copies
//! `array[i - 1]`, and is called with its param, the caller's source, the
//! packet and the muted flag.
//!
//! No intentional differences from C. Like the C, nothing checks the source
//! or the packet: both callers pass live ones. A NULL callback in the list
//! ends the process in both (the C jumps to address 0, here it aborts).

use core::ffi::c_void;
use obs_util::ffi::darray::darray;

use super::source_audio_capture_callbacks::Pair;
use crate::signal_audio_data::{self, Locked, Source};

unsafe extern "C" {
    fn obs_source_audio_capture_callback_fields(source: *mut c_void) -> *mut darray;
    fn obs_source_audio_capture_callback_lock(source: *mut c_void);
    fn obs_source_audio_capture_callback_unlock(source: *mut c_void);
}

/// A live, non-null source and the packet it hands its callbacks.
struct Live {
    source: *mut c_void,
    audio: *const c_void,
    muted: bool,
}

/// The source's capture list, with its mutex held.
struct Held<'a> {
    live: &'a Live,
    list: *mut darray,
}

impl Locked for Held<'_> {
    fn count(&self) -> usize {
        // SAFETY: the source owns this list and its mutex is held.
        unsafe { (*self.list).num }
    }
    fn call(&mut self, index: usize) {
        // SAFETY: as the C, `index` is below the count read under this lock;
        // the entry is copied from the array as it is now, and `Pair`
        // mirrors `struct audio_cb_info` (checked against the real headers).
        let pair = unsafe { *(*self.list).array.cast::<Pair>().add(index) };
        let Some(callback) = pair.callback else {
            std::process::abort();
        };
        // SAFETY: a registered callback called as `obs_source_audio_capture_t`
        // with its own param, the caller's source, packet and muted flag.
        unsafe {
            callback(
                pair.param,
                self.live.source,
                self.live.audio,
                self.live.muted,
            );
        };
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        // SAFETY: `Live::lock` took this live source's list mutex.
        unsafe { obs_source_audio_capture_callback_unlock(self.live.source) };
    }
}

impl Source for Live {
    type Locked<'a> = Held<'a>;
    fn lock(&self) -> Held<'_> {
        // SAFETY: the caller's source is live; its list is read only after
        // its mutex is taken.
        unsafe {
            obs_source_audio_capture_callback_lock(self.source);
            Held {
                live: self,
                list: obs_source_audio_capture_callback_fields(self.source),
            }
        }
    }
}

/// `source_signal_audio_data(source, in, muted)`.
///
/// # Safety
/// `source` must be a live, non-null source (the C locks its mutex before
/// anything else). `audio` is what the caller hands its callbacks; every
/// registered callback must be a valid `obs_source_audio_capture_t`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn source_signal_audio_data(
    source: *mut c_void,
    audio: *const c_void,
    muted: bool,
) {
    let live = Live {
        source,
        audio,
        muted,
    };
    signal_audio_data::signal(&live);
}
