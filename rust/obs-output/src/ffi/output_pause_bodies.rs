//! `obs_encoded_output_pause()` and `obs_raw_output_pause()` (hidden, #6710)
//! over the live adapter `libobs/obs-output-pause-bodies-fields.c.h`, which
//! keeps the output, its encoder slots, every pause record, its mutex and
//! fields, the encoders' `paused`, the first video encoder index, the core
//! frame interval and the clock in C. libobs reaches them as
//! `obs_output_pause_bodies_encoded()` and `obs_output_pause_bodies_raw()`.
use crate::output_pause_bodies::{PauseBodies, Record, encoded_pause, raw_pause};
use ::core::ffi::c_void;
use ::core::ptr::NonNull;

unsafe extern "C" {
    fn obs_output_pause_bodies_video_encoder(output: *const c_void, slot: usize) -> *mut c_void;
    fn obs_output_pause_bodies_audio_encoder(output: *const c_void, slot: usize) -> *mut c_void;
    fn obs_output_pause_bodies_encoder_record(encoder: *mut c_void) -> *mut c_void;
    fn obs_output_pause_bodies_output_record(output: *mut c_void) -> *mut c_void;
    fn obs_output_pause_bodies_lock(pause: *mut c_void);
    fn obs_output_pause_bodies_unlock(pause: *mut c_void);
    fn obs_output_pause_bodies_first_video_encoder_index(
        output: *const c_void,
        index: *mut usize,
    ) -> bool;
    fn obs_output_pause_bodies_frame_interval() -> u64;
    fn obs_output_pause_bodies_now() -> u64;
    fn obs_output_pause_bodies_last_video_ts(pause: *const c_void) -> u64;
    fn obs_output_pause_bodies_ts_start(pause: *const c_void) -> u64;
    fn obs_output_pause_bodies_ts_end(pause: *const c_void) -> u64;
    fn obs_output_pause_bodies_ts_offset(pause: *const c_void) -> u64;
    fn obs_output_pause_bodies_set_ts_start(pause: *mut c_void, ts: u64);
    fn obs_output_pause_bodies_set_ts_end(pause: *mut c_void, ts: u64);
    fn obs_output_pause_bodies_set_ts_offset(pause: *mut c_void, ts: u64);
    fn obs_output_pause_bodies_set_encoder_paused(encoder: *mut c_void, paused: bool);
}

/// The caller's output.
struct Live(*mut c_void);

impl Live {
    /// The `struct pause_data` of `record`.
    fn record(&self, record: Record<NonNull<c_void>>) -> *mut c_void {
        match record {
            // SAFETY: see the impl below.
            Record::Encoder(encoder) => unsafe {
                obs_output_pause_bodies_encoder_record(encoder.as_ptr())
            },
            // SAFETY: see the impl below.
            Record::Output => unsafe { obs_output_pause_bodies_output_record(self.0) },
        }
    }
}

// SAFETY (every method below): the export's contract: `output` is a live
// output for the whole call, called by obs_output_pause(). The encoders are
// the ones its slots held when the body copied them, which the output keeps
// a reference to while it is active (an encoded output's encoders stay set
// while it runs). The adapters only read or write the field they name;
// every record field access happens between the lock and the unlock the
// core pairs on this thread.
impl PauseBodies for Live {
    type Encoder = NonNull<c_void>;

    fn video_encoder(&mut self, slot: usize) -> Option<NonNull<c_void>> {
        // SAFETY: see the impl; slot < MAX_OUTPUT_VIDEO_ENCODERS.
        NonNull::new(unsafe { obs_output_pause_bodies_video_encoder(self.0, slot) })
    }
    fn audio_encoder(&mut self, slot: usize) -> Option<NonNull<c_void>> {
        // SAFETY: see the impl; slot < MAX_OUTPUT_AUDIO_ENCODERS.
        NonNull::new(unsafe { obs_output_pause_bodies_audio_encoder(self.0, slot) })
    }
    fn encoder_id(&self, encoder: NonNull<c_void>) -> usize {
        encoder.as_ptr().addr()
    }
    fn lock(&mut self, record: Record<NonNull<c_void>>) {
        let pause = self.record(record);
        // SAFETY: see the impl.
        unsafe { obs_output_pause_bodies_lock(pause) }
    }
    fn unlock(&mut self, record: Record<NonNull<c_void>>) {
        let pause = self.record(record);
        // SAFETY: the mutex lock() locked on this thread.
        unsafe { obs_output_pause_bodies_unlock(pause) }
    }
    fn first_video_encoder_index(&mut self) -> Option<usize> {
        let mut index = 0usize;
        // SAFETY: see the impl; `index` is a valid out pointer.
        unsafe { obs_output_pause_bodies_first_video_encoder_index(self.0, &raw mut index) }
            .then_some(index)
    }
    fn frame_interval(&mut self) -> u64 {
        // SAFETY: a read of the live core's frame interval.
        unsafe { obs_output_pause_bodies_frame_interval() }
    }
    fn now(&mut self) -> u64 {
        // SAFETY: a clock read.
        unsafe { obs_output_pause_bodies_now() }
    }
    fn last_video_ts(&mut self, record: Record<NonNull<c_void>>) -> u64 {
        let pause = self.record(record);
        // SAFETY: see the impl.
        unsafe { obs_output_pause_bodies_last_video_ts(pause) }
    }
    fn ts_start(&mut self, record: Record<NonNull<c_void>>) -> u64 {
        let pause = self.record(record);
        // SAFETY: see the impl.
        unsafe { obs_output_pause_bodies_ts_start(pause) }
    }
    fn ts_end(&mut self, record: Record<NonNull<c_void>>) -> u64 {
        let pause = self.record(record);
        // SAFETY: see the impl.
        unsafe { obs_output_pause_bodies_ts_end(pause) }
    }
    fn ts_offset(&mut self, record: Record<NonNull<c_void>>) -> u64 {
        let pause = self.record(record);
        // SAFETY: see the impl.
        unsafe { obs_output_pause_bodies_ts_offset(pause) }
    }
    fn set_ts_start(&mut self, record: Record<NonNull<c_void>>, ts: u64) {
        let pause = self.record(record);
        // SAFETY: see the impl.
        unsafe { obs_output_pause_bodies_set_ts_start(pause, ts) }
    }
    fn set_ts_end(&mut self, record: Record<NonNull<c_void>>, ts: u64) {
        let pause = self.record(record);
        // SAFETY: see the impl.
        unsafe { obs_output_pause_bodies_set_ts_end(pause, ts) }
    }
    fn set_ts_offset(&mut self, record: Record<NonNull<c_void>>, ts: u64) {
        let pause = self.record(record);
        // SAFETY: see the impl.
        unsafe { obs_output_pause_bodies_set_ts_offset(pause, ts) }
    }
    fn set_encoder_paused(&mut self, encoder: NonNull<c_void>, paused: bool) {
        // SAFETY: see the impl; an atomic store.
        unsafe { obs_output_pause_bodies_set_encoder_paused(encoder.as_ptr(), paused) }
    }
}

/// `static bool obs_encoded_output_pause(obs_output_t *output, bool pause)`.
///
/// # Safety
/// As for the C function: `output` is a live encoded output, called from
/// `obs_output_pause()`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_pause_bodies_encoded(output: *mut c_void, pause: bool) -> bool {
    encoded_pause(&mut Live(output), pause)
}

/// `static bool obs_raw_output_pause(obs_output_t *output, bool pause)`.
///
/// # Safety
/// As for the C function: `output` is a live output, called from
/// `obs_output_pause()`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_pause_bodies_raw(output: *mut c_void, pause: bool) -> bool {
    raw_pause(&mut Live(output), pause)
}
