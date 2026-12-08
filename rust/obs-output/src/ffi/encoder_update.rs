//! `obs_encoder_update()` (#6329) over the live adapter
//! `libobs/obs-encoder-update-fields.c.h`, which keeps the settings object,
//! the codec data, the type's callback and its profiler timing, the active
//! flag, the group mutex and fields and the reconfigure copies in C.
use crate::encoder_group_reconfig::Group;
use crate::encoder_update::{Encoder, update as core};
use crate::ffi::encoder_group_reconfig::obs_encoder_group_reconfig;
use ::core::ffi::{c_char, c_int, c_void};

unsafe extern "C" {
    fn obs_encoder_update_entry_settings(encoder: *const c_void) -> *mut c_void;
    fn obs_encoder_update_entry_has_data(encoder: *const c_void) -> bool;
    fn obs_encoder_update_entry_has_callback(encoder: *const c_void) -> bool;
    fn obs_encoder_update_entry_active(encoder: *const c_void) -> bool;
    fn obs_encoder_update_entry_call(encoder: *mut c_void);
    fn obs_encoder_update_entry_group(encoder: *const c_void) -> *mut c_void;
    fn obs_encoder_update_entry_request_reconfigure(encoder: *mut c_void);
    fn obs_encoder_update_entry_lock_group(group: *mut c_void);
    fn obs_encoder_update_entry_unlock_group(group: *mut c_void);
    fn obs_encoder_update_entry_group_reconfig(
        group: *const c_void,
        reconfig: *mut obs_encoder_group_reconfig,
    );
    fn obs_encoder_update_entry_set_group_reconfig(
        group: *mut c_void,
        reconfig: *const obs_encoder_group_reconfig,
    );
    fn obs_encoder_update_entry_group_encoders(group: *const c_void) -> usize;
    fn obs_encoder_update_entry_last_handled(encoder: *const c_void) -> u64;
    fn obs_data_apply(target: *mut c_void, apply_data: *mut c_void);
    fn blog(level: c_int, format: *const c_char, ...);
}

/// The caller's encoder and incoming settings, and the group `load_group()`
/// read.
struct Live {
    encoder: *mut c_void,
    settings: *mut c_void,
    group: *mut c_void,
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
        // SAFETY: see the impl.
        unsafe { obs_encoder_update_entry_active(self.encoder) }
    }
    fn call_update(&mut self) {
        // SAFETY: see the impl; the core calls this only with codec data
        // and a callback, and nothing of the encoder is held across it.
        unsafe { obs_encoder_update_entry_call(self.encoder) }
    }
    fn load_group(&mut self) -> bool {
        // SAFETY: see the impl.
        self.group = unsafe { obs_encoder_update_entry_group(self.encoder) };
        !self.group.is_null()
    }
    fn request_reconfigure(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_update_entry_request_reconfigure(self.encoder) }
    }
    fn lock_group(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_update_entry_lock_group(self.group) }
    }
    fn group_reconfig(&mut self) -> Group {
        let mut reconfig = obs_encoder_group_reconfig::default();
        // SAFETY: see the impl; the adapter writes the whole struct.
        unsafe { obs_encoder_update_entry_group_reconfig(self.group, &mut reconfig) };
        reconfig.into()
    }
    fn group_encoders(&mut self) -> usize {
        // SAFETY: see the impl.
        unsafe { obs_encoder_update_entry_group_encoders(self.group) }
    }
    fn last_handled_reconfigure_request(&mut self) -> u64 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_update_entry_last_handled(self.encoder) }
    }
    fn set_group_reconfig(&mut self, reconfig: &Group) {
        let reconfig = obs_encoder_group_reconfig::from(*reconfig);
        // SAFETY: see the impl; the adapter only reads the struct.
        unsafe { obs_encoder_update_entry_set_group_reconfig(self.group, &reconfig) }
    }
    fn unlock_group(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_update_entry_unlock_group(self.group) }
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
        group: ::core::ptr::null_mut(),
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
