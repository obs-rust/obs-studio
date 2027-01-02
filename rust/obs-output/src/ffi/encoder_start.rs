//! The hidden `obs_encoder_start()` (#6282) over the live adapter
//! `libobs/obs-encoder-start-fields.c.h`, which keeps the validity checks,
//! the pause reset, `add_connection()` and the plugin's
//! `request_keyframe()` in C. The callback list goes through its owner
//! ([`EncoderCallbacks`]), whose guard is the callbacks mutex, and the init mutex
//! through its guard ([`EncoderInitLock`]).
use crate::encoder_start::{self as core, Encoder};
use crate::ffi::output_delay::{address, encoded_callback_t};
use ::core::ffi::c_void;
use ::core::ptr::NonNull;
use obs_core::ffi::encoder_callbacks::EncoderCallbacks;
use obs_core::ffi::encoder_frames::EncoderFrames;
use obs_core::ffi::encoder_init_lock::EncoderInitLock;
use obs_core::ffi::encoder_media::EncoderMedia;
use obs_core::ffi::encoder_state::EncoderState;

unsafe extern "C" {
    fn obs_encoder_start_entry_valid(encoder: *const c_void) -> bool;
    fn obs_encoder_start_entry_callback_valid(new_packet: encoded_callback_t) -> bool;
    fn obs_encoder_start_entry_has_data(encoder: *const c_void) -> bool;
    fn obs_encoder_start_entry_initialize(encoder: *mut c_void) -> bool;
    fn obs_encoder_start_entry_pause_reset(encoder: *mut c_void);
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
    /// The init mutex, while the core holds it.
    init: Option<EncoderInitLock>,
    /// The callback list, while the core holds its mutex.
    callbacks: Option<EncoderCallbacks>,
}

// SAFETY (every method below but valid() and callback_valid()): the core
// calls them only after both checks passed, so the encoder is the caller's
// live one, which stays alive for the call. The mutex calls pair as the
// core makes them (each unlock after its lock, on this thread). The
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
        // SAFETY: see the impl; the encoder outlives the value, which unlock_init() drops.
        self.init =
            NonNull::new(self.encoder).map(|encoder| unsafe { EncoderInitLock::lock(encoder) });
    }
    fn unlock_init(&mut self) {
        self.init = None;
    }
    fn has_data(&mut self) -> bool {
        // SAFETY: see the impl; the init mutex is held.
        unsafe { obs_encoder_start_entry_has_data(self.encoder) }
    }
    fn has_media(&mut self) -> bool {
        // SAFETY: see the impl. The core checked that the encoder is not NULL.
        let own = unsafe { EncoderMedia::of(NonNull::new_unchecked(self.encoder)) };
        !own.media().is_null()
    }
    fn initialize(&mut self) -> bool {
        // SAFETY: see the impl; the init mutex is held, and it is recursive.
        unsafe { obs_encoder_start_entry_initialize(self.encoder) }
    }
    fn lock_callbacks(&mut self) {
        // SAFETY: see the impl; the encoder outlives the value, which
        // unlock_callbacks() drops.
        self.callbacks =
            NonNull::new(self.encoder).map(|encoder| unsafe { EncoderCallbacks::lock(encoder) });
    }
    fn unlock_callbacks(&mut self) {
        self.callbacks = None;
    }
    fn callback_count(&mut self) -> usize {
        self.callbacks.as_ref().map_or(0, EncoderCallbacks::len)
    }
    fn callback_idx(&mut self) -> usize {
        let found = self
            .callbacks
            .as_ref()
            .and_then(|list| list.position(address(self.new_packet), self.param));
        found.unwrap_or(crate::encoder_lifecycle::NOT_FOUND)
    }
    fn push_callback(&mut self) {
        if let Some(list) = &self.callbacks {
            list.push(address(self.new_packet), self.param);
        }
    }
    fn unpause(&mut self) {
        // SAFETY: see the impl. The core checked that the encoder is not NULL.
        unsafe { EncoderState::of(NonNull::new_unchecked(self.encoder)) }.set_paused(false);
    }
    fn pause_reset(&mut self) {
        // SAFETY: see the impl; pause_reset() takes the pause mutex itself.
        unsafe { obs_encoder_start_entry_pause_reset(self.encoder) }
    }
    fn clear_packet_times(&mut self) {
        // SAFETY: as in zero_pts().
        unsafe { EncoderFrames::of(NonNull::new_unchecked(self.encoder)) }.clear_packet_times();
    }
    fn zero_pts(&mut self) {
        // SAFETY: see the impl; under the init mutex, without a connection. The
        // core checked that the encoder is not NULL.
        unsafe { EncoderFrames::of(NonNull::new_unchecked(self.encoder)) }.set_pts(0);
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
        init: None,
        callbacks: None,
    });
}
