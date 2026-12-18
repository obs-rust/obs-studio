//! The hidden `obs_encoder_stop()` (#6277) over the live adapter
//! `libobs/obs-encoder-stop-fields.c.h`, which keeps the validity checks,
//! the init, callbacks and group mutexes, the callback search and erase,
//! `remove_connection()`, the group's fields and its destruction in C.
use crate::encoder_stop::{self as core, Encoder};
use crate::ffi::output_delay::encoded_callback_t;
use ::core::ffi::c_void;

unsafe extern "C" {
    fn obs_encoder_stop_entry_valid(encoder: *const c_void) -> bool;
    fn obs_encoder_stop_entry_callback_valid(new_packet: encoded_callback_t) -> bool;
    fn obs_encoder_stop_entry_lock_init(encoder: *mut c_void);
    fn obs_encoder_stop_entry_unlock_init(encoder: *mut c_void);
    fn obs_encoder_stop_entry_lock_callbacks(encoder: *mut c_void);
    fn obs_encoder_stop_entry_unlock_callbacks(encoder: *mut c_void);
    fn obs_encoder_stop_entry_callback_idx(
        encoder: *const c_void,
        new_packet: encoded_callback_t,
        param: *mut c_void,
    ) -> usize;
    fn obs_encoder_stop_entry_erase_callback(encoder: *mut c_void, idx: usize);
    fn obs_encoder_stop_entry_callback_count(encoder: *const c_void) -> usize;
    fn obs_encoder_stop_entry_remove_connection(encoder: *mut c_void, shutdown: bool);
    fn obs_encoder_stop_entry_group(encoder: *const c_void) -> *mut c_void;
    fn obs_encoder_stop_entry_lock_group(group: *mut c_void);
    fn obs_encoder_stop_entry_unlock_group(group: *mut c_void);
    fn obs_encoder_stop_entry_destroy_on_stop(group: *const c_void) -> bool;
    fn obs_encoder_stop_entry_group_started(group: *const c_void) -> u32;
    fn obs_encoder_stop_entry_destroy_group(group: *mut c_void);
}

/// The caller's encoder, callback and parameter, and the group the last
/// stop loaded.
struct Live {
    encoder: *mut c_void,
    new_packet: encoded_callback_t,
    param: *mut c_void,
    group: *mut c_void,
}

// SAFETY (every method below but valid() and callback_valid()): the core
// calls them only after both checks passed, so the encoder is the caller's
// live one, which stays alive for the call. The mutex calls pair as the
// core makes them (each unlock after its lock, on this thread). The callback
// index is the one callback_idx() just returned under the callbacks mutex,
// found, so below the count. The group steps run only after load_group()
// returned true, on the group it loaded, which the encoder still belongs to
// and which only the destruction below frees.
impl Encoder for Live {
    fn valid(&mut self) -> bool {
        // SAFETY: the adapter only compares the pointer with NULL.
        unsafe { obs_encoder_stop_entry_valid(self.encoder) }
    }
    fn callback_valid(&mut self) -> bool {
        // SAFETY: the adapter only compares the pointer with NULL.
        unsafe { obs_encoder_stop_entry_callback_valid(self.new_packet) }
    }
    fn lock_init(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_stop_entry_lock_init(self.encoder) }
    }
    fn unlock_init(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_stop_entry_unlock_init(self.encoder) }
    }
    fn lock_callbacks(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_stop_entry_lock_callbacks(self.encoder) }
    }
    fn unlock_callbacks(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_stop_entry_unlock_callbacks(self.encoder) }
    }
    fn callback_idx(&mut self) -> usize {
        // SAFETY: see the impl; the callback and parameter are only
        // compared.
        unsafe { obs_encoder_stop_entry_callback_idx(self.encoder, self.new_packet, self.param) }
    }
    fn erase_callback(&mut self, idx: usize) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_stop_entry_erase_callback(self.encoder, idx) }
    }
    fn callback_count(&mut self) -> usize {
        // SAFETY: see the impl.
        unsafe { obs_encoder_stop_entry_callback_count(self.encoder) }
    }
    fn remove_connection(&mut self) {
        // SAFETY: see the impl; the init mutex is held, as the original
        // holds it.
        unsafe { obs_encoder_stop_entry_remove_connection(self.encoder, true) }
    }
    fn load_group(&mut self) -> bool {
        // SAFETY: see the impl.
        self.group = unsafe { obs_encoder_stop_entry_group(self.encoder) };
        !self.group.is_null()
    }
    fn lock_group(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_stop_entry_lock_group(self.group) }
    }
    fn unlock_group(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_stop_entry_unlock_group(self.group) }
    }
    fn destroy_on_stop(&mut self) -> bool {
        // SAFETY: see the impl; the group's mutex is held.
        unsafe { obs_encoder_stop_entry_destroy_on_stop(self.group) }
    }
    fn group_started(&mut self) -> u32 {
        // SAFETY: see the impl; the group's mutex is held.
        unsafe { obs_encoder_stop_entry_group_started(self.group) }
    }
    fn destroy_group(&mut self) {
        // SAFETY: see the impl; the group's mutex is held, as the
        // destruction expects, and the group is not used again.
        unsafe { obs_encoder_stop_entry_destroy_group(self.group) }
    }
}

/// `void obs_encoder_stop(obs_encoder_t *encoder, encoded_callback_t
/// new_packet, void *param)`, hidden: an output's end of data capture calls
/// it.
///
/// # Safety
/// The encoder is NULL or live, as the C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_stop(
    encoder: *mut c_void,
    new_packet: encoded_callback_t,
    param: *mut c_void,
) {
    core::stop(&mut Live {
        encoder,
        new_packet,
        param,
        group: ::core::ptr::null_mut(),
    });
    crate::ffi::audio_encoder_worker::reap_pending_joins();
}
