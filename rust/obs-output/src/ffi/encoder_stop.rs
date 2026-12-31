//! The hidden `obs_encoder_stop()` (#6277) over the live adapter
//! `libobs/obs-encoder-stop-fields.c.h`, which keeps the validity checks,
//! the init mutex, `remove_connection()`, the group's state and its destruction
//! in C. The callback list and the group's lock go through their owners
//! ([`EncoderCallbacks`], [`EncoderGroup`]), whose guards are the mutexes.
use crate::encoder_stop::{self as core, Encoder};
use crate::ffi::output_delay::{address, encoded_callback_t};
use ::core::ffi::c_void;
use ::core::ptr::NonNull;
use obs_core::ffi::encoder_callbacks::EncoderCallbacks;
use obs_core::ffi::encoder_group::{EncoderGroup, group_of};

unsafe extern "C" {
    fn obs_encoder_stop_entry_valid(encoder: *const c_void) -> bool;
    fn obs_encoder_stop_entry_callback_valid(new_packet: encoded_callback_t) -> bool;
    fn obs_encoder_stop_entry_lock_init(encoder: *mut c_void);
    fn obs_encoder_stop_entry_unlock_init(encoder: *mut c_void);
    fn obs_encoder_stop_entry_remove_connection(encoder: *mut c_void, shutdown: bool);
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
    /// The callback list, while the core holds its mutex.
    callbacks: Option<EncoderCallbacks>,
    group: Option<NonNull<c_void>>,
    /// The group's members, while the core holds its mutex.
    members: Option<EncoderGroup>,
}

// SAFETY (every method below but valid() and callback_valid()): the core
// calls them only after both checks passed, so the encoder is the caller's
// live one, which stays alive for the call. The mutex calls pair as the
// core makes them (each unlock after its lock, on this thread). The group steps run only after load_group()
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
        // SAFETY: see the impl; the encoder outlives the value, which
        // unlock_callbacks() drops.
        self.callbacks =
            NonNull::new(self.encoder).map(|encoder| unsafe { EncoderCallbacks::lock(encoder) });
    }
    fn unlock_callbacks(&mut self) {
        self.callbacks = None;
    }
    fn callback_idx(&mut self) -> usize {
        let found = self
            .callbacks
            .as_ref()
            .and_then(|list| list.position(address(self.new_packet), self.param));
        found.unwrap_or(crate::encoder_lifecycle::NOT_FOUND)
    }
    fn erase_callback(&mut self, idx: usize) {
        if let Some(list) = &self.callbacks {
            list.remove(idx);
        }
    }
    fn callback_count(&mut self) -> usize {
        self.callbacks.as_ref().map_or(0, EncoderCallbacks::len)
    }
    fn remove_connection(&mut self) {
        // SAFETY: see the impl; the init mutex is held, as the original
        // holds it.
        unsafe { obs_encoder_stop_entry_remove_connection(self.encoder, true) }
    }
    fn load_group(&mut self) -> bool {
        // SAFETY: see the impl.
        self.group = NonNull::new(self.encoder).and_then(|encoder| unsafe { group_of(encoder) });
        self.group.is_some()
    }
    fn lock_group(&mut self) {
        // SAFETY: see the impl; the group outlives the value, which
        // unlock_group() drops or destroy_group() hands on.
        self.members = self.group.map(|group| unsafe { EncoderGroup::lock(group) });
    }
    fn unlock_group(&mut self) {
        self.members = None;
    }
    fn destroy_on_stop(&mut self) -> bool {
        // SAFETY: see the impl; the group's mutex is held.
        self.group
            .is_some_and(|group| unsafe { obs_encoder_stop_entry_destroy_on_stop(group.as_ptr()) })
    }
    fn group_started(&mut self) -> u32 {
        // SAFETY: see the impl; the group's mutex is held.
        self.group.map_or(0, |group| unsafe {
            obs_encoder_stop_entry_group_started(group.as_ptr())
        })
    }
    fn destroy_group(&mut self) {
        if let Some(members) = self.members.take() {
            // SAFETY: see the impl; the destruction takes the mutex over, and
            // the group is not used again.
            unsafe { obs_encoder_stop_entry_destroy_group(members.into_locked().as_ptr()) }
        }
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
        callbacks: None,
        group: None,
        members: None,
    });
    crate::ffi::audio_encoder_worker::reap_pending_joins();
}
