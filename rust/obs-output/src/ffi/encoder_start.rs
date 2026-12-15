//! The hidden `obs_encoder_start()` (#6282) over the live adapter
//! `libobs/obs-encoder-start-fields.c.h`, which keeps the validity checks,
//! the init and callbacks mutexes, the callback search and push, the pause
//! reset, `add_connection()` and the plugin's `request_keyframe()` in C.
use crate::encoder_start::{self as core, Encoder};
use crate::ffi::output_delay::encoded_callback_t;
use ::core::ffi::c_void;

unsafe extern "C" {
    fn obs_encoder_start_entry_valid(encoder: *const c_void) -> bool;
    fn obs_encoder_start_entry_callback_valid(new_packet: encoded_callback_t) -> bool;
    fn obs_encoder_start_entry_lock_init(encoder: *mut c_void);
    fn obs_encoder_start_entry_unlock_init(encoder: *mut c_void);
    fn obs_encoder_start_entry_has_data(encoder: *const c_void) -> bool;
    fn obs_encoder_start_entry_has_media(encoder: *const c_void) -> bool;
    fn obs_encoder_start_entry_lock_callbacks(encoder: *mut c_void);
    fn obs_encoder_start_entry_unlock_callbacks(encoder: *mut c_void);
    fn obs_encoder_start_entry_callback_count(encoder: *const c_void) -> usize;
    fn obs_encoder_start_entry_callback_idx(
        encoder: *const c_void,
        new_packet: encoded_callback_t,
        param: *mut c_void,
    ) -> usize;
    fn obs_encoder_start_entry_push_callback(
        encoder: *mut c_void,
        new_packet: encoded_callback_t,
        param: *mut c_void,
    );
    fn obs_encoder_start_entry_unpause(encoder: *mut c_void);
    fn obs_encoder_start_entry_pause_reset(encoder: *mut c_void);
    fn obs_encoder_start_entry_clear_packet_times(encoder: *mut c_void);
    fn obs_encoder_start_entry_zero_pts(encoder: *mut c_void);
    fn obs_encoder_start_entry_add_connection(encoder: *mut c_void);
    fn obs_encoder_start_entry_type(encoder: *const c_void) -> i32;
    fn obs_encoder_start_entry_has_request_keyframe(encoder: *const c_void) -> bool;
    fn obs_encoder_start_entry_request_keyframe(encoder: *mut c_void);
}

/// The caller's encoder, callback and parameter.
struct Live {
    encoder: *mut c_void,
    new_packet: encoded_callback_t,
    param: *mut c_void,
}

// SAFETY (every method below but valid() and callback_valid()): the core
// calls them only after both checks passed, so the encoder is the caller's
// live one, which stays alive for the call. The mutex calls pair as the
// core makes them (each unlock after its lock, on this thread), and the
// callback list is read and pushed only under the callbacks mutex. The
// keyframe request runs only after has_request_keyframe() returned true, on
// an encoder with plugin data (has_data() returned true).
impl Encoder for Live {
    fn valid(&mut self) -> bool {
        // SAFETY: the adapter only compares the pointer with NULL.
        unsafe { obs_encoder_start_entry_valid(self.encoder) }
    }
    fn callback_valid(&mut self) -> bool {
        // SAFETY: the adapter only compares the pointer with NULL.
        unsafe { obs_encoder_start_entry_callback_valid(self.new_packet) }
    }
    fn lock_init(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_start_entry_lock_init(self.encoder) }
    }
    fn unlock_init(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_start_entry_unlock_init(self.encoder) }
    }
    fn has_data(&mut self) -> bool {
        // SAFETY: see the impl; the init mutex is held.
        unsafe { obs_encoder_start_entry_has_data(self.encoder) }
    }
    fn has_media(&mut self) -> bool {
        // SAFETY: see the impl; the init mutex is held.
        unsafe { obs_encoder_start_entry_has_media(self.encoder) }
    }
    fn lock_callbacks(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_start_entry_lock_callbacks(self.encoder) }
    }
    fn unlock_callbacks(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_start_entry_unlock_callbacks(self.encoder) }
    }
    fn callback_count(&mut self) -> usize {
        // SAFETY: see the impl.
        unsafe { obs_encoder_start_entry_callback_count(self.encoder) }
    }
    fn callback_idx(&mut self) -> usize {
        // SAFETY: see the impl; the callback and parameter are only
        // compared.
        unsafe { obs_encoder_start_entry_callback_idx(self.encoder, self.new_packet, self.param) }
    }
    fn push_callback(&mut self) {
        // SAFETY: see the impl; the callback and parameter are only stored.
        unsafe { obs_encoder_start_entry_push_callback(self.encoder, self.new_packet, self.param) }
    }
    fn unpause(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_start_entry_unpause(self.encoder) }
    }
    fn pause_reset(&mut self) {
        // SAFETY: see the impl; pause_reset() takes the pause mutex itself.
        unsafe { obs_encoder_start_entry_pause_reset(self.encoder) }
    }
    fn clear_packet_times(&mut self) {
        // SAFETY: see the impl; the encoder is not connected yet, so no
        // thread appends to the array.
        unsafe { obs_encoder_start_entry_clear_packet_times(self.encoder) }
    }
    fn zero_pts(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_start_entry_zero_pts(self.encoder) }
    }
    fn add_connection(&mut self) {
        // SAFETY: see the impl; the init mutex is held, as the original
        // holds it.
        unsafe { obs_encoder_start_entry_add_connection(self.encoder) }
    }
    fn encoder_type(&mut self) -> i32 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_start_entry_type(self.encoder) }
    }
    fn has_request_keyframe(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_encoder_start_entry_has_request_keyframe(self.encoder) }
    }
    fn request_keyframe(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_start_entry_request_keyframe(self.encoder) }
    }
}

/// `void obs_encoder_start(obs_encoder_t *encoder, encoded_callback_t
/// new_packet, void *param)`, hidden: an output's begin data capture calls
/// it.
///
/// # Safety
/// The encoder is NULL or live, as the C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_start(
    encoder: *mut c_void,
    new_packet: encoded_callback_t,
    param: *mut c_void,
) {
    crate::ffi::audio_encoder_worker::reap_pending_joins();
    core::start(&mut Live {
        encoder,
        new_packet,
        param,
    });
}
