//! `reset_packet_data()`, `preserve_active()` and `begin_delayed_capture()`
//! over the live adapter `libobs/obs-output-packet-reset-fields.c.h`, which
//! keeps the output's packet bookkeeping (the audio state, each video track's
//! packet-time ring, received flag, video offset and highest timestamp, each
//! audio track's offset), its interleaved queue, its delay flags and capturing
//! flag, `interleaved_mutex` and the two delayed-capture signals in C. libobs
//! reaches them as `obs_output_packet_reset_packet_data()`,
//! `obs_output_packet_reset_preserve_active()` and
//! `obs_output_packet_reset_begin_delayed_capture()`.
use crate::packet_reset::{Output, begin_delayed_capture, preserve_active, reset_packet_data};
use ::core::ffi::c_void;

unsafe extern "C" {
    fn obs_output_packet_reset_clear_received_audio(output: *mut c_void);
    fn obs_output_packet_reset_clear_highest_audio_ts(output: *mut c_void);
    fn obs_output_packet_reset_clear_packet_times(output: *mut c_void, slot: usize);
    fn obs_output_packet_reset_clear_received_video(output: *mut c_void, slot: usize);
    fn obs_output_packet_reset_clear_video_offset(output: *mut c_void, slot: usize);
    fn obs_output_packet_reset_set_highest_video_ts_min(output: *mut c_void, slot: usize);
    fn obs_output_packet_reset_clear_audio_offset(output: *mut c_void, slot: usize);
    fn obs_output_packet_reset_free_packets(output: *mut c_void);
    fn obs_output_packet_reset_delay_flags(output: *const c_void) -> u32;
    fn obs_output_packet_reset_delay_capturing(output: *const c_void) -> bool;
    fn obs_output_packet_reset_lock_interleaved(output: *mut c_void);
    fn obs_output_packet_reset_unlock_interleaved(output: *mut c_void);
    fn obs_output_packet_reset_set_delay_capturing(output: *mut c_void);
    fn obs_output_packet_reset_reconnecting(output: *const c_void) -> bool;
    fn obs_output_packet_reset_signal_reconnect_success(output: *mut c_void);
    fn obs_output_packet_reset_clear_reconnecting(output: *mut c_void);
    fn obs_output_packet_reset_signal_start(output: *mut c_void);
}

/// The caller's output.
struct Live(*mut c_void);

// SAFETY (every method below): the export's contract: `output` is a live
// output for the whole call, called by hook_data_capture() or by
// obs_output_begin_data_capture() with an active delay. The adapters only
// read or write the field they name, or call the libobs function they name;
// the reset never allocates, `free_packets()` releases the queue, and the
// interleaved mutex lock is paired with its unlock on this thread.
impl Output for Live {
    fn clear_received_audio(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_packet_reset_clear_received_audio(self.0) }
    }
    fn clear_highest_audio_ts(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_packet_reset_clear_highest_audio_ts(self.0) }
    }
    fn clear_packet_times(&mut self, slot: usize) {
        // SAFETY: see the impl; slot < MAX_OUTPUT_VIDEO_ENCODERS.
        unsafe { obs_output_packet_reset_clear_packet_times(self.0, slot) }
    }
    fn clear_received_video(&mut self, slot: usize) {
        // SAFETY: see the impl; slot < MAX_OUTPUT_VIDEO_ENCODERS.
        unsafe { obs_output_packet_reset_clear_received_video(self.0, slot) }
    }
    fn clear_video_offset(&mut self, slot: usize) {
        // SAFETY: see the impl; slot < MAX_OUTPUT_VIDEO_ENCODERS.
        unsafe { obs_output_packet_reset_clear_video_offset(self.0, slot) }
    }
    fn set_lowest_video_ts(&mut self, slot: usize) {
        // SAFETY: see the impl; slot < MAX_OUTPUT_VIDEO_ENCODERS.
        unsafe { obs_output_packet_reset_set_highest_video_ts_min(self.0, slot) }
    }
    fn clear_audio_offset(&mut self, slot: usize) {
        // SAFETY: see the impl; slot < MAX_OUTPUT_AUDIO_ENCODERS.
        unsafe { obs_output_packet_reset_clear_audio_offset(self.0, slot) }
    }
    fn free_packets(&mut self) {
        // SAFETY: see the impl; the output's queue is the one it owns.
        unsafe { obs_output_packet_reset_free_packets(self.0) }
    }
    fn delay_flags(&mut self) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_output_packet_reset_delay_flags(self.0) }
    }
    fn delay_capturing(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_packet_reset_delay_capturing(self.0) }
    }
    fn lock_interleaved(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_packet_reset_lock_interleaved(self.0) }
    }
    fn unlock_interleaved(&mut self) {
        // SAFETY: the mutex lock_interleaved() locked on this thread.
        unsafe { obs_output_packet_reset_unlock_interleaved(self.0) }
    }
    fn set_delay_capturing(&mut self) {
        // SAFETY: see the impl; inside the interleaved mutex.
        unsafe { obs_output_packet_reset_set_delay_capturing(self.0) }
    }
    fn reconnecting(&mut self) -> bool {
        // SAFETY: see the impl; outside the interleaved mutex.
        unsafe { obs_output_packet_reset_reconnecting(self.0) }
    }
    fn signal_reconnect_success(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_packet_reset_signal_reconnect_success(self.0) }
    }
    fn clear_reconnecting(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_packet_reset_clear_reconnecting(self.0) }
    }
    fn signal_start(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_packet_reset_signal_start(self.0) }
    }
}

/// `static void reset_packet_data(obs_output_t *output)`.
///
/// # Safety
///
/// As for the C function: `output` is a live output, called from
/// `hook_data_capture()` or from `begin_delayed_capture()` with
/// `interleaved_mutex` held.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_packet_reset_packet_data(output: *mut c_void) {
    reset_packet_data(&mut Live(output));
}

/// `static inline bool preserve_active(struct obs_output *output)`.
///
/// # Safety
///
/// As for the C function: `output` is a live output, called from
/// `hook_data_capture()`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_packet_reset_preserve_active(output: *mut c_void) -> bool {
    preserve_active(&mut Live(output))
}

/// `static bool begin_delayed_capture(obs_output_t *output)`.
///
/// # Safety
///
/// As for the C function: `output` is a live output, called from
/// `obs_output_begin_data_capture()` with an active delay.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_packet_reset_begin_delayed_capture(
    output: *mut c_void,
) -> bool {
    begin_delayed_capture(&mut Live(output))
}
