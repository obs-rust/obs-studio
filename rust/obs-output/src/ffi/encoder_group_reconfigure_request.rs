//! `handle_encoder_group_reconfigure_request()` (hidden, #6704) of
//! `libobs/obs-encoder-group-reconfigure-request.c.h` over the private
//! adapters of `libobs/obs-encoder-group-reconfigure-request-fields.c.h`,
//! which keep the encoder, its group, the group mutex and the group
//! reconfigure copies in C. The reconfigure fields cross as the
//! `#[repr(C)]` mirrors of `obs-encoder-group-reconfig.h`. The steps are
//! the safe core's
//! ([`crate::encoder_group_reconfigure_request::handle_encoder_group_reconfigure_request`]).
use crate::encoder_group_reconfig::{Encoder as EncoderReconfig, Group as GroupReconfig};
use crate::encoder_group_reconfigure_request::{
    GroupReconfigureRequest, handle_encoder_group_reconfigure_request as core_handle,
};
use crate::ffi::encoder_group_reconfig::{obs_encoder_group_reconfig, obs_encoder_reconfig};
use core::ffi::c_void;
use core::ptr;

/// `struct obs_encoder`, opaque here.
type Encoder = c_void;
/// `struct obs_encoder_group`, opaque here.
type EncoderGroup = c_void;

unsafe extern "C" {
    fn obs_encoder_group_reconfigure_request_group(encoder: *const Encoder) -> *mut EncoderGroup;
    fn obs_encoder_group_reconfigure_request_lock_group(group: *mut EncoderGroup);
    fn obs_encoder_group_reconfigure_request_unlock_group(group: *mut EncoderGroup);
    fn obs_encoder_group_reconfigure_request_group_reconfig(
        group: *const EncoderGroup,
        reconfig: *mut obs_encoder_group_reconfig,
    );
    fn obs_encoder_group_reconfigure_request_set_group_reconfig(
        group: *mut EncoderGroup,
        reconfig: *const obs_encoder_group_reconfig,
    );
    fn obs_encoder_group_reconfigure_request_group_encoders(group: *const EncoderGroup) -> usize;
    fn obs_encoder_group_reconfigure_request_group_started(group: *const EncoderGroup) -> u32;
    fn obs_encoder_group_reconfigure_request_group_lcm(group: *const EncoderGroup) -> u32;
    fn obs_encoder_group_reconfigure_request_encoder_reconfig(
        encoder: *const Encoder,
        reconfig: *mut obs_encoder_reconfig,
    );
    fn obs_encoder_group_reconfigure_request_set_encoder_reconfig(
        encoder: *mut Encoder,
        reconfig: *const obs_encoder_reconfig,
    );
    fn obs_encoder_group_reconfigure_request_cur_pts(encoder: *const Encoder) -> i64;
    fn obs_encoder_group_reconfigure_request_timebase_num(encoder: *const Encoder) -> u32;
    fn obs_encoder_group_reconfigure_request_frame_rate_divisor(encoder: *const Encoder) -> u32;
    fn obs_encoder_group_reconfigure_request_request_reconfigure(encoder: *mut Encoder);
}

/// The caller's encoder, and the group `load_group()` read.
struct Live {
    encoder: *mut Encoder,
    group: *mut EncoderGroup,
}

// SAFETY (every method below): the export's contract: `encoder` is a live
// video encoder on its encode thread for the whole call. The group steps
// run only after load_group() returned true, on the group it read, which
// holds a strong reference to the encoder and so outlives the call; the
// lock and unlock pair as the core makes them, on this thread, and every
// encoder and group field is read and written between them.
impl GroupReconfigureRequest for Live {
    fn load_group(&mut self) -> bool {
        // SAFETY: see the impl.
        self.group = unsafe { obs_encoder_group_reconfigure_request_group(self.encoder) };
        !self.group.is_null()
    }
    fn lock_group(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_group_reconfigure_request_lock_group(self.group) }
    }
    fn group_reconfig(&mut self) -> GroupReconfig {
        let mut reconfig = obs_encoder_group_reconfig::default();
        // SAFETY: see the impl; the adapter writes the whole struct.
        unsafe { obs_encoder_group_reconfigure_request_group_reconfig(self.group, &mut reconfig) };
        reconfig.into()
    }
    fn encoder_reconfig(&mut self) -> EncoderReconfig {
        let mut reconfig = obs_encoder_reconfig::default();
        // SAFETY: see the impl; the adapter writes the whole struct.
        unsafe {
            obs_encoder_group_reconfigure_request_encoder_reconfig(self.encoder, &mut reconfig)
        };
        reconfig.into()
    }
    fn group_encoders(&mut self) -> usize {
        // SAFETY: see the impl.
        unsafe { obs_encoder_group_reconfigure_request_group_encoders(self.group) }
    }
    fn group_started(&mut self) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_group_reconfigure_request_group_started(self.group) }
    }
    fn group_divisors_lcm(&mut self) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_group_reconfigure_request_group_lcm(self.group) }
    }
    fn cur_pts(&mut self) -> i64 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_group_reconfigure_request_cur_pts(self.encoder) }
    }
    fn timebase_num(&mut self) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_group_reconfigure_request_timebase_num(self.encoder) }
    }
    fn frame_rate_divisor(&mut self) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_group_reconfigure_request_frame_rate_divisor(self.encoder) }
    }
    fn request_reconfigure(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_group_reconfigure_request_request_reconfigure(self.encoder) }
    }
    fn set_encoder_reconfig(&mut self, reconfig: &EncoderReconfig) {
        let reconfig = obs_encoder_reconfig::from(*reconfig);
        // SAFETY: see the impl; the adapter only reads the struct.
        unsafe {
            obs_encoder_group_reconfigure_request_set_encoder_reconfig(self.encoder, &reconfig)
        }
    }
    fn set_group_reconfig(&mut self, reconfig: &GroupReconfig) {
        let reconfig = obs_encoder_group_reconfig::from(*reconfig);
        // SAFETY: see the impl; the adapter only reads the struct.
        unsafe { obs_encoder_group_reconfigure_request_set_group_reconfig(self.group, &reconfig) }
    }
    fn unlock_group(&mut self) {
        // SAFETY: the mutex lock_group() locked.
        unsafe { obs_encoder_group_reconfigure_request_unlock_group(self.group) }
    }
}

/// `void handle_encoder_group_reconfigure_request(obs_encoder_t *encoder)`.
///
/// # Safety
/// As for the C function: `encoder` is a live video encoder, called on its
/// encode thread (the video thread for `receive_video()`, the GPU encode
/// thread otherwise), for the whole call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn handle_encoder_group_reconfigure_request(encoder: *mut Encoder) {
    core_handle(&mut Live {
        encoder,
        group: ptr::null_mut(),
    });
}
