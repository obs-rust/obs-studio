//! Thin ABI adapter for the safe async decoupling sequence.
use core::ffi::{c_char, c_int, c_void};
use core::ptr::NonNull;
use obs_core::ffi::source_audio_buffers::AudioBuffers;
use obs_source::async_decoupled::{self, Buffers, Source};

unsafe extern "C" {
    fn obs_source_async_decoupled_store(source: *mut c_void, value: bool);
    fn blog(level: c_int, format: *const c_char, ...);
}

struct Seam(*mut c_void);
impl Source for Seam {
    type Buffers<'a> = Held;
    fn set_decoupled(&mut self, value: bool) {
        // SAFETY: the entry point checked this live source before constructing Seam.
        unsafe { obs_source_async_decoupled_store(self.0, value) };
    }
    fn lock_audio(&mut self) -> Held {
        Held {
            source: self.0,
            // SAFETY: a live, non-null source that outlives the value; no
            // caller holds its audio_buf_mutex.
            buffers: unsafe { AudioBuffers::lock(NonNull::new_unchecked(self.0)) },
        }
    }
}

/// `audio_buf_mutex` of a source, held.
struct Held {
    source: *mut c_void,
    buffers: AudioBuffers,
}
impl Buffers for Held {
    fn invalidate_timing(&mut self) {
        self.buffers.set_timing_set(false);
    }
    fn reset_audio(&mut self, timestamp: u64) {
        // SAFETY: the live source, whose audio mutex this value holds.
        unsafe { super::source_audio_output::reset_audio_data(self.source, timestamp) };
    }
}

/// # Safety
/// A non-NULL source must be live with an initialized audio mutex and buffers,
/// under the same caller synchronization contract as the original C setter.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_set_async_decoupled(source: *mut c_void, decouple: bool) {
    let mut seam = (!source.is_null()).then_some(Seam(source));
    async_decoupled::set(seam.as_mut(), decouple, || {
        // SAFETY: the format and its static string argument are NUL terminated.
        unsafe {
            blog(
                400,
                c"%s: Null 'source' parameter".as_ptr(),
                c"obs_source_set_async_decoupled".as_ptr(),
            );
        }
    });
}
