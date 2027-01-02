//! `pair_encoders()` and `calculate_batch_size()` (hidden, #6713) over the
//! live adapter `libobs/obs-output-begin-helpers-fields.c.h`, which keeps
//! the output, its encoder slots, the first video encoder index, the weak
//! references, the video info, the encoder getters, the batch size field and
//! the log line in C. libobs reaches them as `obs_output_begin_helpers_pair()`
//! and `obs_output_begin_helpers_batch_size()`. The init mutexes go through their
//! guard ([`EncoderInitLock`], #7706).
use crate::output_begin_helpers::{BeginHelpers, calculate_batch_size, pair_encoders};
use ::core::ffi::c_void;
use ::core::ptr::NonNull;
use obs_core::ffi::encoder_init_lock::EncoderInitLock;
use obs_core::ffi::encoder_state::EncoderState;
use obs_core::ffi::encoder_timing::EncoderTiming;

unsafe extern "C" {
    fn obs_output_begin_helpers_video_encoder(output: *const c_void, slot: usize) -> *mut c_void;
    fn obs_output_begin_helpers_audio_encoder(output: *const c_void, slot: usize) -> *mut c_void;
    fn obs_output_begin_helpers_first_video_encoder_index(
        output: *const c_void,
        index: *mut usize,
    ) -> bool;
    fn obs_output_begin_helpers_weak(encoder: *mut c_void) -> *mut c_void;
    fn obs_output_begin_helpers_set_batch_size(output: *mut c_void, size: usize);
    fn obs_output_begin_helpers_video_info(fps_num: *mut u32, fps_den: *mut u32);
    fn obs_output_begin_helpers_frame_rate_divisor(encoder: *const c_void) -> u32;
    fn obs_output_begin_helpers_sample_rate(encoder: *const c_void) -> u32;
    fn obs_output_begin_helpers_frame_size(encoder: *const c_void) -> usize;
    fn obs_output_begin_helpers_log_batch_size(output: *const c_void);
}

/// The caller's output.
struct Live {
    output: *mut c_void,
    /// The init mutex of the video encoder, while the core holds it.
    video: Option<EncoderInitLock>,
    /// The init mutex of an audio encoder, taken under the video encoder's.
    audio: Option<EncoderInitLock>,
}

impl Live {
    fn new(output: *mut c_void) -> Self {
        Self {
            output,
            video: None,
            audio: None,
        }
    }
}

// SAFETY (every method below): the export's contract: `output` is a live
// output for the whole call, called by obs_output_begin_data_capture(). The
// encoders are the ones its slots hold, which the output keeps a reference
// to while it starts. The adapters only read or write the field they name,
// or call the libobs function they name; every lock is paired with its
// unlock on this thread.
impl BeginHelpers for Live {
    type Encoder = NonNull<c_void>;
    type Weak = *mut c_void;

    fn video_encoder(&mut self, slot: usize) -> Option<NonNull<c_void>> {
        // SAFETY: see the impl; slot < MAX_OUTPUT_VIDEO_ENCODERS.
        NonNull::new(unsafe { obs_output_begin_helpers_video_encoder(self.output, slot) })
    }
    fn audio_encoder(&mut self, slot: usize) -> Option<NonNull<c_void>> {
        // SAFETY: see the impl; slot < MAX_OUTPUT_AUDIO_ENCODERS.
        NonNull::new(unsafe { obs_output_begin_helpers_audio_encoder(self.output, slot) })
    }
    fn first_video_encoder_index(&mut self) -> Option<usize> {
        let mut index = 0usize;
        // SAFETY: see the impl; `index` is a valid out pointer.
        unsafe { obs_output_begin_helpers_first_video_encoder_index(self.output, &raw mut index) }
            .then_some(index)
    }
    fn lock(&mut self, encoder: NonNull<c_void>) {
        // SAFETY: see the impl; the encoder outlives the value, which unlock() drops.
        let lock = unsafe { EncoderInitLock::lock(encoder) };
        if self.video.is_none() {
            self.video = Some(lock);
        } else {
            self.audio = Some(lock);
        }
    }
    fn unlock(&mut self, encoder: NonNull<c_void>) {
        // The last one taken goes first: one encoder can be in both.
        let held = [&mut self.audio, &mut self.video];
        if let Some(lock) = held
            .into_iter()
            .find(|lock| lock.as_ref().is_some_and(|lock| lock.is_of(encoder)))
        {
            *lock = None;
        }
    }
    fn active(&mut self, encoder: NonNull<c_void>) -> bool {
        // SAFETY: see the impl.
        unsafe { EncoderState::of(encoder) }.active()
    }
    fn paired_count(&mut self, encoder: NonNull<c_void>) -> usize {
        // SAFETY: a live encoder whose init mutex the core holds.
        unsafe { EncoderTiming::of(encoder) }.paired_count()
    }
    fn weak(&mut self, encoder: NonNull<c_void>) -> *mut c_void {
        // SAFETY: see the impl; the weak reference is handed to
        // push_paired(), which keeps it, as the C does.
        unsafe { obs_output_begin_helpers_weak(encoder.as_ptr()) }
    }
    fn push_paired(&mut self, encoder: NonNull<c_void>, weak: *mut c_void) {
        if let Some(weak) = NonNull::new(weak) {
            // SAFETY: a live encoder whose init mutex the core holds and that is
            // not active; the list takes the weak reference.
            unsafe { EncoderTiming::of(encoder).push_paired(weak) }
        }
    }
    fn set_batch_size(&mut self, size: usize) {
        // SAFETY: see the impl.
        unsafe { obs_output_begin_helpers_set_batch_size(self.output, size) }
    }
    fn video_info(&mut self) -> (u32, u32) {
        let (mut fps_num, mut fps_den) = (0u32, 0u32);
        // SAFETY: two valid out pointers.
        unsafe { obs_output_begin_helpers_video_info(&raw mut fps_num, &raw mut fps_den) };
        (fps_num, fps_den)
    }
    fn frame_rate_divisor(&mut self, encoder: NonNull<c_void>) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_output_begin_helpers_frame_rate_divisor(encoder.as_ptr()) }
    }
    fn sample_rate(&mut self, encoder: NonNull<c_void>) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_output_begin_helpers_sample_rate(encoder.as_ptr()) }
    }
    fn frame_size(&mut self, encoder: NonNull<c_void>) -> usize {
        // SAFETY: see the impl.
        unsafe { obs_output_begin_helpers_frame_size(encoder.as_ptr()) }
    }
    fn log_batch_size(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_begin_helpers_log_batch_size(self.output) }
    }
}

/// `static inline void pair_encoders(obs_output_t *output)`.
///
/// # Safety
/// As for the C function: `output` is a live output, called from
/// `obs_output_begin_data_capture()`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_begin_helpers_pair(output: *mut c_void) {
    pair_encoders(&mut Live::new(output));
}

/// `static void calculate_batch_size(struct obs_output *output)`.
///
/// # Safety
/// As for the C function: `output` is a live output, called from
/// `obs_output_begin_data_capture()`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_begin_helpers_batch_size(output: *mut c_void) {
    calculate_batch_size(&mut Live::new(output));
}
