//! `obs_encoder_destroy()` (hidden, #6271) over the live adapter
//! `libobs/obs-encoder-destroy-fields.c.h`, which keeps the outputs mutex,
//! each output's removal, the "destroyed" line, the group, the audio
//! buffers, the plugin's destroy and every free in C.
use crate::destroy::{Encoder, destroy};
use ::core::ffi::c_void;

unsafe extern "C" {
    fn obs_encoder_destroy_entry_lock_outputs(encoder: *mut c_void);
    fn obs_encoder_destroy_entry_output_count(encoder: *const c_void) -> usize;
    fn obs_encoder_destroy_entry_remove_from_output(encoder: *mut c_void, idx: usize);
    fn obs_encoder_destroy_entry_free_outputs(encoder: *mut c_void);
    fn obs_encoder_destroy_entry_unlock_outputs(encoder: *mut c_void);
    fn obs_encoder_destroy_entry_log_destroyed(encoder: *const c_void);
    fn obs_encoder_destroy_entry_leave_group(encoder: *mut c_void);
    fn obs_encoder_destroy_entry_free_audio_buffers(encoder: *mut c_void);
    fn obs_encoder_destroy_entry_has_data(encoder: *const c_void) -> bool;
    fn obs_encoder_destroy_entry_plugin_destroy(encoder: *mut c_void);
    fn obs_encoder_destroy_entry_free_callbacks(encoder: *mut c_void);
    fn obs_encoder_destroy_entry_free_roi(encoder: *mut c_void);
    fn obs_encoder_destroy_entry_free_packet_times(encoder: *mut c_void);
    fn obs_encoder_destroy_entry_destroy_mutexes(encoder: *mut c_void);
    fn obs_encoder_destroy_entry_free_context(encoder: *mut c_void);
    fn obs_encoder_destroy_entry_owns_info_id(encoder: *const c_void) -> bool;
    fn obs_encoder_destroy_entry_free_info_id(encoder: *mut c_void);
    fn obs_encoder_destroy_entry_has_last_error(encoder: *const c_void) -> bool;
    fn obs_encoder_destroy_entry_free_last_error(encoder: *mut c_void);
    fn obs_encoder_destroy_entry_has_fps_override(encoder: *const c_void) -> bool;
    fn obs_encoder_destroy_entry_free_fps_override(encoder: *mut c_void);
    fn obs_encoder_destroy_entry_free_encoder(encoder: *mut c_void);
}

/// The caller's encoder. Every entry but [`Encoder::is_null`] runs only
/// after it found the encoder not NULL, and none after
/// [`Encoder::free_encoder`], which the core calls last.
struct Live(*mut c_void);

// SAFETY (every method below but `is_null`): the core asked `is_null()`
// first and stops on NULL, so the pointer is the caller's live encoder,
// which the destroy owns until `free_encoder()`, the core's last call.
// Output indexes are below the length the core has just read under the
// outputs mutex, which it holds from `lock_outputs()` to `unlock_outputs()`.
impl Encoder for Live {
    fn is_null(&mut self) -> bool {
        self.0.is_null()
    }
    fn lock_outputs(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_destroy_entry_lock_outputs(self.0) }
    }
    fn output_count(&mut self) -> usize {
        // SAFETY: see the impl.
        unsafe { obs_encoder_destroy_entry_output_count(self.0) }
    }
    fn remove_from_output(&mut self, idx: usize) {
        // SAFETY: see the impl; idx is below output_count().
        unsafe { obs_encoder_destroy_entry_remove_from_output(self.0, idx) }
    }
    fn free_outputs(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_destroy_entry_free_outputs(self.0) }
    }
    fn unlock_outputs(&mut self) {
        // SAFETY: see the impl; lock_outputs() took the mutex.
        unsafe { obs_encoder_destroy_entry_unlock_outputs(self.0) }
    }
    fn log_destroyed(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_destroy_entry_log_destroyed(self.0) }
    }
    fn leave_group(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_destroy_entry_leave_group(self.0) }
    }
    fn free_audio_buffers(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_destroy_entry_free_audio_buffers(self.0) }
    }
    fn has_data(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_encoder_destroy_entry_has_data(self.0) }
    }
    fn plugin_destroy(&mut self) {
        // SAFETY: see the impl; has_data() found the plugin's data, so the
        // type is registered and has a destroy.
        unsafe { obs_encoder_destroy_entry_plugin_destroy(self.0) }
    }
    fn free_callbacks(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_destroy_entry_free_callbacks(self.0) }
    }
    fn free_roi(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_destroy_entry_free_roi(self.0) }
    }
    fn free_packet_times(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_destroy_entry_free_packet_times(self.0) }
    }
    fn destroy_mutexes(&mut self) {
        // SAFETY: see the impl; the outputs mutex was unlocked and nothing
        // else holds the dying encoder's mutexes.
        unsafe { obs_encoder_destroy_entry_destroy_mutexes(self.0) }
    }
    fn free_context(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_destroy_entry_free_context(self.0) }
    }
    fn owns_info_id(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_encoder_destroy_entry_owns_info_id(self.0) }
    }
    fn free_info_id(&mut self) {
        // SAFETY: see the impl; the encoder owns the id.
        unsafe { obs_encoder_destroy_entry_free_info_id(self.0) }
    }
    fn has_last_error(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_encoder_destroy_entry_has_last_error(self.0) }
    }
    fn free_last_error(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_destroy_entry_free_last_error(self.0) }
    }
    fn has_fps_override(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_encoder_destroy_entry_has_fps_override(self.0) }
    }
    fn free_fps_override(&mut self) {
        // SAFETY: see the impl; has_fps_override() found the override.
        unsafe { obs_encoder_destroy_entry_free_fps_override(self.0) }
    }
    fn free_encoder(&mut self) {
        // SAFETY: see the impl; the core's last call, after which the
        // pointer is never used.
        unsafe { obs_encoder_destroy_entry_free_encoder(self.0) }
    }
}

/// `void obs_encoder_destroy(obs_encoder_t *encoder)`.
///
/// # Safety
/// A non-NULL encoder is live, holds no strong reference any more, and is
/// not used after the call, as the C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_destroy(encoder: *mut c_void) {
    destroy(&mut Live(encoder));
}
