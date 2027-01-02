//! `handle_encoder_group_reconfigure_request()` (hidden, #6704) of
//! `libobs/obs-encoder-group-reconfigure-request.c.h`. The fields of the encoder and its
//! group stay in C, each behind its owner ([`EncoderGroup`], [`EncoderLoopState`],
//! [`EncoderFrames`] and [`EncoderTimebase`], #7706). The steps are the safe core's
//! ([`crate::encoder_group_reconfigure_request::handle_encoder_group_reconfigure_request`]).
use crate::encoder_group_reconfig::{Encoder as EncoderReconfig, Group as GroupReconfig};
use crate::encoder_group_reconfigure_request::{
    GroupReconfigureRequest, handle_encoder_group_reconfigure_request as core_handle,
};
use core::ffi::c_void;
use core::ptr;
use core::ptr::NonNull;
use obs_core::ffi::encoder_frames::EncoderFrames;
use obs_core::ffi::encoder_group::{EncoderGroup, group_of};
use obs_core::ffi::encoder_loop_state::{EncoderLoopState, ReconfigureTimes};
use obs_core::ffi::encoder_timebase::EncoderTimebase;

/// `struct obs_encoder`, opaque here.
type Encoder = c_void;

/// The caller's encoder, and the group `load_group()` read.
struct Live {
    encoder: *mut Encoder,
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

    /// The encoder's timebase and frame rate divisor.
    #[inline]
    fn timebase(&self) -> EncoderTimebase {
        // SAFETY: the live encoder of the impl below, which is never NULL.
        unsafe { EncoderTimebase::of(NonNull::new_unchecked(self.encoder)) }
    }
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
        let group = NonNull::new(self.encoder).and_then(|encoder| unsafe { group_of(encoder) });
        self.group = group.map_or(ptr::null_mut(), NonNull::as_ptr);
        !self.group.is_null()
    }
    fn lock_group(&mut self) {
        // SAFETY: see the impl; the group outlives the value, which
        // unlock_group() drops.
        self.members = NonNull::new(self.group).map(|group| unsafe { EncoderGroup::lock(group) });
    }
    fn group_reconfig(&mut self) -> GroupReconfig {
        let reconfig = self.members.as_ref().map(EncoderGroup::reconfig);
        reconfig.unwrap_or_default().into()
    }
    fn encoder_reconfig(&mut self) -> EncoderReconfig {
        let times = self.loop_state().reconfigure_times();
        EncoderReconfig {
            last_reconfigure_request: times.request,
            last_handled_reconfigure_request: times.handled,
        }
    }
    fn group_encoders(&mut self) -> usize {
        self.members.as_ref().map_or(0, EncoderGroup::len)
    }
    fn group_started(&mut self) -> u32 {
        self.members.as_ref().map_or(0, EncoderGroup::started)
    }
    fn group_divisors_lcm(&mut self) -> u32 {
        self.members.as_ref().map_or(0, EncoderGroup::divisors_lcm)
    }
    fn cur_pts(&mut self) -> i64 {
        // SAFETY: see the impl; the encoder's thread, and it is never NULL.
        unsafe { EncoderFrames::of(NonNull::new_unchecked(self.encoder)) }.pts()
    }
    fn timebase_num(&mut self) -> u32 {
        self.timebase().num()
    }
    fn frame_rate_divisor(&mut self) -> u32 {
        self.timebase().divisor()
    }
    fn request_reconfigure(&mut self) {
        self.loop_state().set_reconfigure_requested(true);
    }
    fn set_encoder_reconfig(&mut self, reconfig: &EncoderReconfig) {
        self.loop_state().set_reconfigure_times(ReconfigureTimes {
            request: reconfig.last_reconfigure_request,
            handled: reconfig.last_handled_reconfigure_request,
        });
    }
    fn set_group_reconfig(&mut self, reconfig: &GroupReconfig) {
        if let Some(group) = &self.members {
            group.set_reconfig(&(*reconfig).into());
        }
    }
    fn unlock_group(&mut self) {
        self.members = None;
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
        members: None,
    });
}
