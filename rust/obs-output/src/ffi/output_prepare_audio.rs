//! `prepare_audio()` (hidden, #6729) over the real private C fields: the
//! output's flags, video start, pause mutex and `pause.last_video_ts`,
//! sample rate, planes and sample size, each behind a private adapter of
//! the live `libobs/obs-output-prepare-audio-fields.c.h`. libobs reaches it
//! as `obs_output_prepare_audio()`, through that file's inline forwarder,
//! from `default_raw_audio_callback()`. The packets are the caller's
//! `struct audio_data`s ([`AudioData`]); the decisions are the safe core's
//! ([`crate::output_prepare_audio::prepare_audio`]).
use crate::output_prepare_audio::{AudioData, PrepareAudioFields, prepare_audio};
use core::ffi::c_void;
use core::ptr::NonNull;
use obs_core::ffi::pause_record::{PausePtr, PauseRecord};

/// `struct obs_output`, opaque here.
type Output = c_void;

unsafe extern "C" {
    fn obs_output_prepare_audio_flags(output: *const Output) -> u32;
    fn obs_output_prepare_audio_video_start_ts(output: *const Output) -> u64;
    fn obs_output_prepare_audio_set_video_start_ts(output: *mut Output, ts: u64);
    fn obs_output_prepare_audio_sample_rate(output: *const Output) -> usize;
    fn obs_output_prepare_audio_planes(output: *const Output) -> usize;
    fn obs_output_prepare_audio_audio_size(output: *const Output) -> usize;
}

/// The caller's output, live and non-NULL.
struct Live {
    output: *mut Output,
    /// The pause record, while the core holds its mutex.
    pause: Option<PauseRecord>,
}

// SAFETY (every method): the output is live for the call, as the caller
// of `obs_output_prepare_audio` guarantees; each adapter reads or writes
// one field of it.
impl PrepareAudioFields for Live {
    fn flags(&mut self) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_output_prepare_audio_flags(self.output) }
    }
    fn video_start_ts(&mut self) -> u64 {
        // SAFETY: see the impl.
        unsafe { obs_output_prepare_audio_video_start_ts(self.output) }
    }
    fn set_video_start_ts(&mut self, ts: u64) {
        // SAFETY: see the impl; the core writes it under the pause lock.
        unsafe { obs_output_prepare_audio_set_video_start_ts(self.output, ts) }
    }
    fn lock_pause(&mut self) {
        // SAFETY: see the impl; the core locks once, and `unlock_pause` ends it.
        self.pause = Some(unsafe {
            PauseRecord::lock(PausePtr::of_output(NonNull::new_unchecked(self.output)))
        });
    }
    fn last_video_ts(&mut self) -> u64 {
        self.pause.as_ref().map_or(0, PauseRecord::last_video_ts)
    }
    fn unlock_pause(&mut self) {
        self.pause = None;
    }
    fn sample_rate(&mut self) -> usize {
        // SAFETY: see the impl.
        unsafe { obs_output_prepare_audio_sample_rate(self.output) }
    }
    fn planes(&mut self) -> usize {
        // SAFETY: see the impl.
        unsafe { obs_output_prepare_audio_planes(self.output) }
    }
    fn audio_size(&mut self) -> usize {
        // SAFETY: see the impl.
        unsafe { obs_output_prepare_audio_audio_size(self.output) }
    }
}

/// `static bool prepare_audio(struct obs_output *output, const struct
/// audio_data *old, struct audio_data *new)`.
///
/// # Safety
/// As for the C function: `output` is a live output, `old` a readable
/// packet and `new` a writable one. `old` is copied first, so the two may
/// even be the same packet; `new` is written only where the C writes it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_prepare_audio(
    output: *mut Output,
    old: *const AudioData,
    new: *mut AudioData,
) -> bool {
    // SAFETY: `old` is readable (the caller's contract).
    let old = unsafe { *old };
    // SAFETY: `new` is writable and, `old` copied, borrowed by nothing else.
    let new = unsafe { &mut *new };
    prepare_audio(
        &mut Live {
            output,
            pause: None,
        },
        &old,
        new,
    )
}
