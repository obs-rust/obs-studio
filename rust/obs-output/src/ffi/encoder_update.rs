//! `obs_encoder_update()` (#6329) over the live adapter
//! `libobs/obs-encoder-update-fields.c.h`, which keeps the settings object,
//! the codec data, the type's callback and its profiler timing, the group
//! mutex and fields and the reconfigure copies in C. The active flag goes
//! through its owner ([`EncoderState`], #7706).
use crate::encoder_group_reconfig::Group;
use crate::encoder_update::{Encoder, update as core};
use ::core::ffi::{c_char, c_int, c_void};
use ::core::ptr;
use ::core::ptr::NonNull;
use obs_core::ffi::encoder_group::{EncoderGroup, group_of};
use obs_core::ffi::encoder_loop_state::EncoderLoopState;
use obs_core::ffi::encoder_state::EncoderState;

unsafe extern "C" {
    fn obs_encoder_update_entry_settings(encoder: *const c_void) -> *mut c_void;
    fn obs_encoder_update_entry_has_data(encoder: *const c_void) -> bool;
    fn obs_encoder_update_entry_has_callback(encoder: *const c_void) -> bool;
    fn obs_encoder_update_entry_call(encoder: *mut c_void);
    fn obs_data_apply(target: *mut c_void, apply_data: *mut c_void);
    fn blog(level: c_int, format: *const c_char, ...);
}

/// The caller's encoder and incoming settings, and the group `load_group()`
/// read.
struct Live {
    encoder: *mut c_void,
    settings: *mut c_void,
    group: *mut c_void,
    /// The group's members, while the core holds its mutex.
    members: Option<EncoderGroup>,
}

impl Live {
    /// What the encode thread keeps from frame to frame.
    fn loop_state(&self) -> EncoderLoopState {
        // SAFETY: the live encoder of the impl below, which is never NULL.
        unsafe { EncoderLoopState::of(NonNull::new_unchecked(self.encoder)) }
    }

    /// The encoder's state flags.
    fn state(&self) -> EncoderState {
        // SAFETY: the live encoder of the impl below, which is never NULL.
        unsafe { EncoderState::of(NonNull::new_unchecked(self.encoder)) }
    }
}

// SAFETY (every method below): the encoder is the caller's live one, which
// stays alive for the call, and the incoming settings are NULL or a live
// data object. The group steps run only after load_group() returned true,
// on the group it read, which holds a strong reference to the encoder and so
// outlives the call; the lock and unlock pair as the core makes them, on
// this thread.
impl Encoder for Live {
    fn apply_settings(&mut self) {
        // SAFETY: see the impl; obs_data_apply() accepts NULL for either.
        unsafe {
            obs_data_apply(
                obs_encoder_update_entry_settings(self.encoder),
                self.settings,
            )
        }
    }
    fn has_data(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_encoder_update_entry_has_data(self.encoder) }
    }
    fn has_update(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_encoder_update_entry_has_callback(self.encoder) }
    }
    fn active(&mut self) -> bool {
        self.state().active()
    }
    fn call_update(&mut self) {
        // SAFETY: see the impl; the core calls this only with codec data
        // and a callback, and nothing of the encoder is held across it.
        unsafe { obs_encoder_update_entry_call(self.encoder) }
    }
    fn load_group(&mut self) -> bool {
        // SAFETY: see the impl.
        let group = NonNull::new(self.encoder).and_then(|encoder| unsafe { group_of(encoder) });
        self.group = group.map_or(ptr::null_mut(), NonNull::as_ptr);
        !self.group.is_null()
    }
    fn request_reconfigure(&mut self) {
        self.loop_state().set_reconfigure_requested(true);
    }
    fn lock_group(&mut self) {
        // SAFETY: see the impl; the group outlives the value, which
        // unlock_group() drops.
        self.members = NonNull::new(self.group).map(|group| unsafe { EncoderGroup::lock(group) });
    }
    fn group_reconfig(&mut self) -> Group {
        let reconfig = self.members.as_ref().map(EncoderGroup::reconfig);
        reconfig.unwrap_or_default().into()
    }
    fn group_encoders(&mut self) -> usize {
        self.members.as_ref().map_or(0, EncoderGroup::len)
    }
    fn last_handled_reconfigure_request(&mut self) -> u64 {
        self.loop_state().reconfigure_times().handled
    }
    fn set_group_reconfig(&mut self, reconfig: &Group) {
        if let Some(group) = &self.members {
            group.set_reconfig(&(*reconfig).into());
        }
    }
    fn unlock_group(&mut self) {
        self.members = None;
    }
}

/// `void obs_encoder_update(obs_encoder_t *encoder, obs_data_t *settings)`.
///
/// # Safety
/// A non-NULL encoder is live; `settings` is NULL or a live data object.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_update(encoder: *mut c_void, settings: *mut c_void) {
    let mut live = Live {
        encoder,
        settings,
        group: ptr::null_mut(),
        members: None,
    };
    core((!encoder.is_null()).then_some(&mut live), |name| {
        // SAFETY: both strings are static and NUL terminated.
        unsafe {
            blog(
                400,
                c"%s: Null '%s' parameter".as_ptr(),
                name.as_ptr(),
                c"encoder".as_ptr(),
            )
        }
    });
}
