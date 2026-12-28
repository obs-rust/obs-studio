//! `audio_ts` is read through the owner of the input buffers
//! (`obs_core::ffi::source_audio_buffers`, #7708), under `audio_buf_mutex`. The
//! output buffers' address comes from
//! `obs-source-audio-buffers-fields.c.h`.
use crate::audio_buffer_getters::{
    MAX_AUDIO_CHANNELS, MAX_AUDIO_MIXES, Mix, OutputBuffers, Timestamp, mix, timestamp,
};
use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr::NonNull;
use obs_core::ffi::source_audio_buffers::AudioBuffers;

unsafe extern "C" {
    fn obs_source_audio_output_buf_field(source: *const c_void) -> *const *mut f32;
    fn blog(level: c_int, format: *const c_char, ...);
}

/// Constructed only for a live source.
struct BorrowedSource {
    source: NonNull<c_void>,
    /// The input buffers, between the core's `lock` and `unlock`.
    buffers: Option<AudioBuffers>,
}

impl BorrowedSource {
    /// `None` for NULL.
    fn new(source: *const c_void) -> Option<Self> {
        NonNull::new(source.cast_mut()).map(|source| Self {
            source,
            buffers: None,
        })
    }
}

impl Timestamp for BorrowedSource {
    fn lock(&mut self) {
        // SAFETY: a live source for the whole call, and the core locks once.
        self.buffers = Some(unsafe { AudioBuffers::lock(self.source) });
    }
    fn audio_ts(&self) -> u64 {
        // the core reads between `lock` and `unlock`
        self.buffers.as_ref().map_or(0, AudioBuffers::audio_ts)
    }
    fn unlock(&mut self) {
        self.buffers = None;
    }
}

impl OutputBuffers for BorrowedSource {
    type Buffer = *mut f32;
    fn output_buf(&self, mix: usize, channel: usize) -> *mut f32 {
        debug_assert!(mix < MAX_AUDIO_MIXES && channel < MAX_AUDIO_CHANNELS);
        // SAFETY: the adapter returns audio_output_buf[0][0] of a live
        // source, a contiguous float *[MAX_AUDIO_MIXES][MAX_AUDIO_CHANNELS];
        // the core asks only for slots inside it. Only the pointer is read.
        unsafe {
            obs_source_audio_output_buf_field(self.source.as_ptr())
                .add(mix * MAX_AUDIO_CHANNELS + channel)
                .read()
        }
    }
}

fn null_log(function: &'static CStr, parameter: &'static CStr) {
    // SAFETY: static strings match the two %s arguments of the format.
    unsafe {
        blog(
            400,
            c"%s: Null '%s' parameter".as_ptr(),
            function.as_ptr(),
            parameter.as_ptr(),
        );
    }
}

/// # Safety
/// A non-NULL source must be live with an initialized `audio_buf_mutex`,
/// under the original libobs ownership contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_get_audio_timestamp(source: *const c_void) -> u64 {
    // No adapter runs until NULL has been rejected.
    let mut source = BorrowedSource::new(source);
    timestamp(source.as_mut(), null_log)
}

/// # Safety
/// A non-NULL source must be live under the original libobs ownership
/// contract; a non-NULL `audio` must point to a writable
/// `struct obs_source_audio_mix`, which is `float *[MAX_AUDIO_MIXES]
/// [MAX_AUDIO_CHANNELS]` in layout.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_get_audio_mix(source: *const c_void, audio: *mut c_void) {
    let source = BorrowedSource::new(source);
    // SAFETY: the caller's audio mix, NULL or writable; it is formed into a
    // reference only after the NULL check, and nothing else borrows it.
    let audio = unsafe { audio.cast::<Mix<*mut f32>>().as_mut() };
    mix(source.as_ref(), audio, null_log);
}
