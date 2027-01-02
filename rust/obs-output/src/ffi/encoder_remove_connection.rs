//! The hidden `remove_connection()` (#6296) over the live adapter
//! `libobs/obs-encoder-remove-connection-fields.c.h`, which keeps the type,
//! the media calls with `receive_audio()` and `receive_video()`,
//! `gpu_encode_available()`, the group mutex and fields, the reconfigure
//! copies, `obs_encoder_shutdown()` and the encoder's flags in C.
use crate::encoder_group_reconfig::Group;
use crate::encoder_remove_connection::{Encoder, remove_connection as core};
use ::core::ffi::{c_int, c_void};
use ::core::ptr;
use ::core::ptr::NonNull;
use obs_core::ffi::encoder_group::{EncoderGroup, group_of};
use obs_core::ffi::encoder_media::EncoderMedia;
use obs_core::ffi::encoder_state::EncoderState;

unsafe extern "C" {
    fn obs_encoder_remove_connection_entry_type(encoder: *const c_void) -> c_int;
    fn obs_encoder_remove_connection_entry_disconnect_audio(
        encoder: *mut c_void,
        audio: *mut c_void,
    );
    fn obs_encoder_remove_connection_entry_gpu_encode(encoder: *const c_void) -> bool;
    fn obs_encoder_remove_connection_entry_stop_gpu_encode(encoder: *mut c_void);
    fn obs_encoder_remove_connection_entry_stop_raw_video(encoder: *mut c_void, video: *mut c_void);
    fn obs_encoder_remove_connection_entry_shutdown(encoder: *mut c_void);
}

/// The caller's encoder, and the group `load_group()` read.
struct Live {
    encoder: *mut c_void,
    group: *mut c_void,
    /// The group's members, while the core holds its mutex.
    members: Option<EncoderGroup>,
    shutdown: bool,
}

impl Live {
    /// The output that the encoder is bound to.
    fn media_owner(&self) -> EncoderMedia {
        // SAFETY: the live encoder of the impl below, which is never NULL.
        unsafe { EncoderMedia::of(NonNull::new_unchecked(self.encoder)) }
    }

    /// The encoder's state flags.
    fn state(&self) -> EncoderState {
        // SAFETY: the live encoder of the impl below, which is never NULL.
        unsafe { EncoderState::of(NonNull::new_unchecked(self.encoder)) }
    }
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
        unsafe {
            obs_encoder_remove_connection_entry_disconnect_audio(
                self.encoder,
                self.media_owner().media(),
            )
        };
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
        unsafe {
            obs_encoder_remove_connection_entry_stop_raw_video(
                self.encoder,
                self.media_owner().media(),
            )
        }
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
        self.members.as_ref().map_or(0, EncoderGroup::started)
    }
    fn set_group_started(&mut self, started: u32) {
        if let Some(group) = &self.members {
            group.set_started(started);
        }
    }
    fn clear_start_timestamp(&mut self) {
        if let Some(group) = &self.members {
            group.set_start_timestamp(0);
        }
    }
    fn reset_divisors_lcm(&mut self) {
        if let Some(group) = &self.members {
            group.set_divisors_lcm(1);
        }
    }
    fn group_reconfig(&mut self) -> Group {
        let reconfig = self.members.as_ref().map(EncoderGroup::reconfig);
        reconfig.unwrap_or_default().into()
    }
    fn set_group_reconfig(&mut self, reconfig: &Group) {
        if let Some(group) = &self.members {
            group.set_reconfig(&(*reconfig).into());
        }
    }
    fn unlock_group(&mut self) {
        self.members = None;
    }
    fn shutdown(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_remove_connection_entry_shutdown(self.encoder) }
    }
    fn clear_initialized(&mut self) {
        self.state().set_initialized(false);
    }
    fn set_inactive(&mut self) {
        self.state().set_active(false);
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
