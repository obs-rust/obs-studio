//! The hidden `remove_connection()` (#6296) over the live adapter
//! `libobs/obs-encoder-remove-connection-fields.c.h`, which keeps the type,
//! the media calls with `receive_audio()` and `receive_video()`,
//! `gpu_encode_available()`, the group mutex and fields, the reconfigure
//! copies, `obs_encoder_shutdown()` and the encoder's flags in C.
use crate::encoder_group_reconfig::Group;
use crate::encoder_remove_connection::{Encoder, remove_connection as core};
use crate::ffi::encoder_group_reconfig::obs_encoder_group_reconfig;
use ::core::ffi::{c_int, c_void};
use ::core::ptr;
use ::core::ptr::NonNull;
use obs_core::ffi::encoder_group::{EncoderGroup, group_of};

unsafe extern "C" {
    fn obs_encoder_remove_connection_entry_type(encoder: *const c_void) -> c_int;
    fn obs_encoder_remove_connection_entry_disconnect_audio(encoder: *mut c_void);
    fn obs_encoder_remove_connection_entry_gpu_encode(encoder: *const c_void) -> bool;
    fn obs_encoder_remove_connection_entry_stop_gpu_encode(encoder: *mut c_void);
    fn obs_encoder_remove_connection_entry_stop_raw_video(encoder: *mut c_void);
    fn obs_encoder_remove_connection_entry_group_started(group: *const c_void) -> u32;
    fn obs_encoder_remove_connection_entry_set_group_started(group: *mut c_void, started: u32);
    fn obs_encoder_remove_connection_entry_clear_start_timestamp(group: *mut c_void);
    fn obs_encoder_remove_connection_entry_reset_divisors_lcm(group: *mut c_void);
    fn obs_encoder_remove_connection_entry_group_reconfig(
        group: *const c_void,
        reconfig: *mut obs_encoder_group_reconfig,
    );
    fn obs_encoder_remove_connection_entry_set_group_reconfig(
        group: *mut c_void,
        reconfig: *const obs_encoder_group_reconfig,
    );
    fn obs_encoder_remove_connection_entry_shutdown(encoder: *mut c_void);
    fn obs_encoder_remove_connection_entry_clear_initialized(encoder: *mut c_void);
    fn obs_encoder_remove_connection_entry_set_inactive(encoder: *mut c_void);
}

/// The caller's encoder, and the group `load_group()` read.
struct Live {
    encoder: *mut c_void,
    group: *mut c_void,
    /// The group's members, while the core holds its mutex.
    members: Option<EncoderGroup>,
    shutdown: bool,
}

// SAFETY (every method below): the encoder is the caller's live one, which
// stays alive for the call. The group steps run only after load_group()
// returned true, on the group it read, which holds a strong reference to the
// encoder and so outlives the call; the lock and unlock pair as the core
// makes them, on this thread.
impl Encoder for Live {
    fn encoder_type(&mut self) -> i32 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_remove_connection_entry_type(self.encoder) }
    }
    fn disconnect_audio(&mut self) {
        // SAFETY: see the impl. Disconnect from audio-io first so no in-flight
        // or future receive_audio() calls exist, then drain/abort and join the
        // async audio worker before obs_encoder_shutdown() or teardown.
        unsafe { obs_encoder_remove_connection_entry_disconnect_audio(self.encoder) };
        crate::ffi::audio_encoder_worker::detach(self.encoder, self.shutdown);
    }
    fn gpu_encode_available(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_encoder_remove_connection_entry_gpu_encode(self.encoder) }
    }
    fn stop_gpu_encode(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_remove_connection_entry_stop_gpu_encode(self.encoder) }
    }
    fn stop_raw_video(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_remove_connection_entry_stop_raw_video(self.encoder) }
    }
    fn load_group(&mut self) -> bool {
        // SAFETY: see the impl.
        let group = NonNull::new(self.encoder).and_then(|encoder| unsafe { group_of(encoder) });
        self.group = group.map_or(ptr::null_mut(), NonNull::as_ptr);
        !self.group.is_null()
    }
    fn lock_group(&mut self) {
        // SAFETY: see the impl; the group outlives the value, which
        // unlock_group() drops.
        self.members = NonNull::new(self.group).map(|group| unsafe { EncoderGroup::lock(group) });
    }
    fn group_started(&mut self) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_remove_connection_entry_group_started(self.group) }
    }
    fn set_group_started(&mut self, started: u32) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_remove_connection_entry_set_group_started(self.group, started) }
    }
    fn clear_start_timestamp(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_remove_connection_entry_clear_start_timestamp(self.group) }
    }
    fn reset_divisors_lcm(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_remove_connection_entry_reset_divisors_lcm(self.group) }
    }
    fn group_reconfig(&mut self) -> Group {
        let mut reconfig = obs_encoder_group_reconfig::default();
        // SAFETY: see the impl; the adapter writes the whole struct.
        unsafe { obs_encoder_remove_connection_entry_group_reconfig(self.group, &mut reconfig) };
        reconfig.into()
    }
    fn set_group_reconfig(&mut self, reconfig: &Group) {
        let reconfig = obs_encoder_group_reconfig::from(*reconfig);
        // SAFETY: see the impl; the adapter only reads the struct.
        unsafe { obs_encoder_remove_connection_entry_set_group_reconfig(self.group, &reconfig) }
    }
    fn unlock_group(&mut self) {
        self.members = None;
    }
    fn shutdown(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_remove_connection_entry_shutdown(self.encoder) }
    }
    fn clear_initialized(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_remove_connection_entry_clear_initialized(self.encoder) }
    }
    fn set_inactive(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_remove_connection_entry_set_inactive(self.encoder) }
    }
}

/// `void remove_connection(struct obs_encoder *encoder, bool shutdown)`.
///
/// # Safety
/// The encoder is live, as the C requires (both callers pass one they
/// hold).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn remove_connection(encoder: *mut c_void, shutdown: bool) {
    core(
        &mut Live {
            encoder,
            group: ptr::null_mut(),
            members: None,
            shutdown,
        },
        shutdown,
    );
}
