//! `obs_output_destroy()` (hidden, #6265) over the live adapter
//! `libobs/obs-output-destroy-fields.c.h`, which keeps the list removal, the
//! "destroyed" line, the stop, the wait and join, the service's back
//! pointer, the plugin's destroy, every encoder and caption track call and
//! every free in C.
use super::output_threads::{self, obs_output_destroy_entry_wait_stop_done};
use crate::output_destroy::{Output, destroy};
use crate::output_slots::SlotKind;
use ::core::ffi::c_void;

unsafe extern "C" {
    fn obs_output_destroy_entry_remove_from_list(output: *mut c_void);
    fn obs_output_destroy_entry_log_destroyed(output: *const c_void);
    fn obs_output_destroy_entry_valid(output: *const c_void) -> bool;
    fn obs_output_destroy_entry_active(output: *const c_void) -> bool;
    fn obs_output_destroy_entry_reconnecting(output: *const c_void) -> bool;
    fn obs_output_destroy_entry_actual_stop(output: *mut c_void, force: bool, ts: u64);
    fn obs_output_destroy_entry_wait_stopping(output: *mut c_void);
    fn obs_output_destroy_entry_join_end_data_capture(output: *mut c_void);
    fn obs_output_destroy_entry_has_service(output: *const c_void) -> bool;
    fn obs_output_destroy_entry_unlink_service(output: *mut c_void);
    fn obs_output_destroy_entry_has_data(output: *const c_void) -> bool;
    fn obs_output_destroy_entry_plugin_destroy(output: *mut c_void);
    fn obs_output_destroy_entry_free_packets(output: *mut c_void);
    fn obs_output_destroy_entry_has_encoder(output: *const c_void, audio: bool, idx: usize)
    -> bool;
    fn obs_output_destroy_entry_encoder_remove_output(output: *mut c_void, audio: bool, idx: usize);
    fn obs_output_destroy_entry_encoder_release(output: *mut c_void, audio: bool, idx: usize);
    fn obs_output_destroy_entry_has_caption_track(output: *const c_void, idx: usize) -> bool;
    fn obs_output_destroy_entry_destroy_caption_track(output: *mut c_void, idx: usize);
    fn obs_output_destroy_entry_free_keyframe_tracking(output: *mut c_void);
    fn obs_output_destroy_entry_free_packet_times(output: *mut c_void, idx: usize);
    fn obs_output_destroy_entry_free_pkt_callbacks(output: *mut c_void);
    fn obs_output_destroy_entry_clear_raw_audio_buffers(output: *mut c_void);
    fn obs_output_destroy_entry_destroy_sync(output: *mut c_void);
    fn obs_output_destroy_entry_free_context(output: *mut c_void);
    fn obs_output_destroy_entry_free_delay_data(output: *mut c_void);
    fn obs_output_destroy_entry_owns_info_id(output: *const c_void) -> bool;
    fn obs_output_destroy_entry_free_info_id(output: *mut c_void);
    fn obs_output_destroy_entry_has_last_error(output: *const c_void) -> bool;
    fn obs_output_destroy_entry_free_last_error(output: *mut c_void);
    fn obs_output_destroy_entry_free_output(output: *mut c_void);
}

/// The caller's output. Every entry but [`Output::is_null`] runs only after
/// it found the output not NULL, and none after [`Output::free_output`],
/// which the core calls last.
struct Live(*mut c_void);

// SAFETY (every method below but `is_null`): the core asked `is_null()`
// first and stops on NULL, so the pointer is the caller's live output, which
// the destroy owns until `free_output()`, the core's last call. Slot indexes
// are below the kind's count and caption track and packet-time indexes below
// the video count, as the core loops them.
impl Output for Live {
    fn is_null(&mut self) -> bool {
        self.0.is_null()
    }
    fn remove_from_list(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_destroy_entry_remove_from_list(self.0) }
    }
    fn log_destroyed(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_destroy_entry_log_destroyed(self.0) }
    }
    fn valid(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_destroy_entry_valid(self.0) }
    }
    fn active(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_destroy_entry_active(self.0) }
    }
    fn reconnecting(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_destroy_entry_reconnecting(self.0) }
    }
    fn actual_stop(&mut self, force: bool, ts: u64) {
        // SAFETY: see the impl.
        unsafe { obs_output_destroy_entry_actual_stop(self.0, force, ts) }
    }
    fn wait_stop_done(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_destroy_entry_wait_stop_done(self.0) }
    }
    fn wait_stopping(&mut self) {
        // SAFETY: see the impl.
        unsafe { super::output_actual_stop::end_idle_stop(self.0) }
        // SAFETY: see the impl.
        unsafe { obs_output_destroy_entry_wait_stopping(self.0) }
    }
    fn join_end_data_capture(&mut self) {
        // SAFETY: see the impl.
        unsafe { output_threads::close_and_wait_end_threads(self.0) }
        // SAFETY: see the impl.
        unsafe { obs_output_destroy_entry_join_end_data_capture(self.0) }
    }
    fn has_service(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_destroy_entry_has_service(self.0) }
    }
    fn unlink_service(&mut self) {
        // SAFETY: see the impl; has_service() found the service.
        unsafe { obs_output_destroy_entry_unlink_service(self.0) }
    }
    fn has_data(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_destroy_entry_has_data(self.0) }
    }
    fn plugin_destroy(&mut self) {
        // SAFETY: see the impl; has_data() found the plugin's data, so the
        // type is registered and has a destroy.
        unsafe { obs_output_destroy_entry_plugin_destroy(self.0) }
    }
    fn free_packets(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_destroy_entry_free_packets(self.0) }
    }
    fn has_encoder(&mut self, kind: SlotKind, idx: usize) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_destroy_entry_has_encoder(self.0, kind == SlotKind::Audio, idx) }
    }
    fn encoder_remove_output(&mut self, kind: SlotKind, idx: usize) {
        // SAFETY: see the impl; has_encoder() found the slot's encoder.
        unsafe {
            obs_output_destroy_entry_encoder_remove_output(self.0, kind == SlotKind::Audio, idx);
        }
    }
    fn encoder_release(&mut self, kind: SlotKind, idx: usize) {
        // SAFETY: see the impl; the slot still holds its own reference,
        // released once.
        unsafe { obs_output_destroy_entry_encoder_release(self.0, kind == SlotKind::Audio, idx) }
    }
    fn has_caption_track(&mut self, idx: usize) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_destroy_entry_has_caption_track(self.0, idx) }
    }
    fn destroy_caption_track(&mut self, idx: usize) {
        // SAFETY: see the impl.
        unsafe { obs_output_destroy_entry_destroy_caption_track(self.0, idx) }
    }
    fn free_keyframe_tracking(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_destroy_entry_free_keyframe_tracking(self.0) }
    }
    fn free_packet_times(&mut self, idx: usize) {
        // SAFETY: see the impl.
        unsafe { obs_output_destroy_entry_free_packet_times(self.0, idx) }
    }
    fn free_pkt_callbacks(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_destroy_entry_free_pkt_callbacks(self.0) }
    }
    fn clear_raw_audio_buffers(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_destroy_entry_clear_raw_audio_buffers(self.0) }
    }
    fn destroy_sync(&mut self) {
        // SAFETY: see the impl; the stop has finished (wait, join), so no
        // thread of the output holds them.
        unsafe { obs_output_destroy_entry_destroy_sync(self.0) }
    }
    fn free_context(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_destroy_entry_free_context(self.0) }
    }
    fn free_delay_data(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_destroy_entry_free_delay_data(self.0) }
    }
    fn owns_info_id(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_destroy_entry_owns_info_id(self.0) }
    }
    fn free_info_id(&mut self) {
        // SAFETY: see the impl; the output owns the id.
        unsafe { obs_output_destroy_entry_free_info_id(self.0) }
    }
    fn has_last_error(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_destroy_entry_has_last_error(self.0) }
    }
    fn free_last_error(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_destroy_entry_free_last_error(self.0) }
    }
    fn free_output(&mut self) {
        // SAFETY: see the impl; the core's last call, after which the
        // pointer is never used.
        unsafe { output_threads::free(self.0) };
        // SAFETY: as above.
        unsafe { obs_output_destroy_entry_free_output(self.0) }
    }
}

/// `void obs_output_destroy(obs_output_t *output)`.
///
/// Intentional difference (#7705, #7919): while a call that sends signals is
/// inside the output, on any thread, or on one of the output's own threads,
/// the output only leaves the core list here. Its last user hands it to the
/// destruction queue. The C freed the output under that user, or waited
/// forever for the stop it ran in.
///
/// # Safety
/// A non-NULL output is live, holds no strong reference any more, and is
/// not used after the call, as the C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_destroy(output: *mut c_void) {
    let mut live = Live(output);
    // SAFETY: the output is live or NULL, and the caller's to give.
    if unsafe { output_threads::leave_to_last(output, || live.remove_from_list()) } {
        return;
    }
    destroy(&mut live);
}
