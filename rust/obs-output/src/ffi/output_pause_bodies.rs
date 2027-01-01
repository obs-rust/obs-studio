//! `obs_encoded_output_pause()` and `obs_raw_output_pause()` (hidden, #6710)
//! over the live adapter `libobs/obs-output-pause-bodies-fields.c.h`, which
//! keeps the output, its encoder slots, the encoders' `paused`, the first video
//! encoder index, the core frame interval and the clock in C. The pause records go
//! through their owner ([`obs_core::ffi::pause_record`], #7706). libobs reaches them as
//! `obs_output_pause_bodies_encoded()` and `obs_output_pause_bodies_raw()`.
use crate::output_pause_bodies::{PauseBodies, Record, encoded_pause, raw_pause};
use ::core::ffi::c_void;
use ::core::ptr::NonNull;
use obs_core::ffi::pause_record::{PausePtr, PauseRecord};

unsafe extern "C" {
    fn obs_output_pause_bodies_video_encoder(output: *const c_void, slot: usize) -> *mut c_void;
    fn obs_output_pause_bodies_audio_encoder(output: *const c_void, slot: usize) -> *mut c_void;
    fn obs_output_pause_bodies_first_video_encoder_index(
        output: *const c_void,
        index: *mut usize,
    ) -> bool;
    fn obs_output_pause_bodies_frame_interval() -> u64;
    fn obs_output_pause_bodies_now() -> u64;
    fn obs_output_pause_bodies_set_encoder_paused(encoder: *mut c_void, paused: bool);
}

/// The caller's output.
struct Live {
    output: NonNull<c_void>,
    /// The records that are locked, in the order the core locked them.
    held: Vec<PauseRecord>,
}

impl Live {
    /// # Safety
    /// `output` is a live output, not NULL.
    unsafe fn new(output: *mut c_void) -> Self {
        Self {
            // SAFETY: the caller's.
            output: unsafe { NonNull::new_unchecked(output) },
            held: Vec::new(),
        }
    }

    fn record(&self, record: Record<NonNull<c_void>>) -> PausePtr {
        match record {
            // SAFETY: see the impl below.
            Record::Encoder(encoder) => unsafe { PausePtr::of_encoder(encoder) },
            // SAFETY: see the impl below.
            Record::Output => unsafe { PausePtr::of_output(self.output) },
        }
    }

    /// Where the locked `record` is in `held`.
    fn position(&self, record: Record<NonNull<c_void>>) -> Option<usize> {
        let record = self.record(record);
        self.held.iter().position(|held| held.record() == record)
    }

    fn held(&self, record: Record<NonNull<c_void>>) -> Option<&PauseRecord> {
        self.held.get(self.position(record)?)
    }

    fn held_mut(&mut self, record: Record<NonNull<c_void>>) -> Option<&mut PauseRecord> {
        let position = self.position(record)?;
        self.held.get_mut(position)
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
        NonNull::new(unsafe { obs_output_pause_bodies_video_encoder(self.output.as_ptr(), slot) })
    }
    fn audio_encoder(&mut self, slot: usize) -> Option<NonNull<c_void>> {
        // SAFETY: see the impl; slot < MAX_OUTPUT_AUDIO_ENCODERS.
        NonNull::new(unsafe { obs_output_pause_bodies_audio_encoder(self.output.as_ptr(), slot) })
    }
    fn encoder_id(&self, encoder: NonNull<c_void>) -> usize {
        encoder.as_ptr().addr()
    }
    fn lock(&mut self, record: Record<NonNull<c_void>>) {
        let record = self.record(record);
        // SAFETY: see the impl; the core locks each record once.
        self.held.push(unsafe { PauseRecord::lock(record) });
    }
    fn unlock(&mut self, record: Record<NonNull<c_void>>) {
        if let Some(position) = self.position(record) {
            drop(self.held.remove(position));
        }
    }
    fn first_video_encoder_index(&mut self) -> Option<usize> {
        let mut index = 0usize;
        // SAFETY: see the impl; `index` is a valid out pointer.
        unsafe {
            obs_output_pause_bodies_first_video_encoder_index(self.output.as_ptr(), &raw mut index)
        }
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
        self.held(record).map_or(0, PauseRecord::last_video_ts)
    }
    fn ts_start(&mut self, record: Record<NonNull<c_void>>) -> u64 {
        self.held(record).map_or(0, PauseRecord::start)
    }
    fn ts_end(&mut self, record: Record<NonNull<c_void>>) -> u64 {
        self.held(record).map_or(0, PauseRecord::end)
    }
    fn ts_offset(&mut self, record: Record<NonNull<c_void>>) -> u64 {
        self.held(record).map_or(0, PauseRecord::offset)
    }
    fn set_ts_start(&mut self, record: Record<NonNull<c_void>>, ts: u64) {
        if let Some(held) = self.held_mut(record) {
            held.set_start(ts);
        }
    }
    fn set_ts_end(&mut self, record: Record<NonNull<c_void>>, ts: u64) {
        if let Some(held) = self.held_mut(record) {
            held.set_end(ts);
        }
    }
    fn set_ts_offset(&mut self, record: Record<NonNull<c_void>>, ts: u64) {
        if let Some(held) = self.held_mut(record) {
            held.set_offset(ts);
        }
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
    // SAFETY: the caller's live output.
    encoded_pause(&mut unsafe { Live::new(output) }, pause)
}

/// `static bool obs_raw_output_pause(obs_output_t *output, bool pause)`.
///
/// # Safety
/// As for the C function: `output` is a live output, called from
/// `obs_output_pause()`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_pause_bodies_raw(output: *mut c_void, pause: bool) -> bool {
    // SAFETY: the caller's live output.
    raw_pause(&mut unsafe { Live::new(output) }, pause)
}
