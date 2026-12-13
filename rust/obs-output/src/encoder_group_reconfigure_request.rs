//! `handle_encoder_group_reconfigure_request()`
//! (`libobs/obs-encoder-group-reconfigure-request.c.h`, #6704): the
//! per-frame group reconfigure of a grouped video encoder, which
//! `receive_video()` and the GPU encode thread run before each frame.
//!
//! An encoder without a group does nothing. Otherwise, under the group
//! mutex: the group's reconfigure fields (`group_reconfig_get()`) and the
//! encoder's are copied out, the decision is
//! [`crate::encoder_group_reconfig::frame`] over the group's
//! `encoders.num`, `num_encoders_started` and `frame_rate_divisors_lcm` and
//! the encoder's `cur_pts`, `timebase_num` and `frame_rate_divisor`; when it
//! says the encoder applies its settings on this frame,
//! `reconfigure_requested` is set. Then the encoder's fields and the
//! group's (`group_reconfig_set()`) are written back, and the mutex is
//! unlocked.
//!
//! Every read, write and lock goes through [`GroupReconfigureRequest`], so
//! the encoder, the group, its mutex and the reconfigure copies stay in C.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

use crate::encoder_group_reconfig::{self as reconfig, Encoder, FrameInput, Group};

/// One grouped video encoder at one frame, as
/// `handle_encoder_group_reconfigure_request()` sees it.
pub trait GroupReconfigureRequest {
    /// `encoder->encoder_group`, kept for the group steps below; true when
    /// it is not NULL.
    fn load_group(&mut self) -> bool;
    /// `pthread_mutex_lock(&group->mutex)` on the loaded group.
    fn lock_group(&mut self);
    /// `group_reconfig_get(group)`.
    fn group_reconfig(&mut self) -> Group;
    /// The encoder's `last_reconfigure_request` and
    /// `last_handled_reconfigure_request`.
    fn encoder_reconfig(&mut self) -> Encoder;
    /// The group's `encoders.num`.
    fn group_encoders(&mut self) -> usize;
    /// The group's `num_encoders_started`.
    fn group_started(&mut self) -> u32;
    /// The group's `frame_rate_divisors_lcm`.
    fn group_divisors_lcm(&mut self) -> u32;
    /// The encoder's `cur_pts`.
    fn cur_pts(&mut self) -> i64;
    /// The encoder's `timebase_num`.
    fn timebase_num(&mut self) -> u32;
    /// The encoder's `frame_rate_divisor`.
    fn frame_rate_divisor(&mut self) -> u32;
    /// `encoder->reconfigure_requested = true`.
    fn request_reconfigure(&mut self);
    /// Writes the encoder's `last_reconfigure_request`, then its
    /// `last_handled_reconfigure_request`.
    fn set_encoder_reconfig(&mut self, reconfig: &Encoder);
    /// `group_reconfig_set(group, &reconfig)`.
    fn set_group_reconfig(&mut self, reconfig: &Group);
    /// `pthread_mutex_unlock(&group->mutex)` on the loaded group.
    fn unlock_group(&mut self);
}

/// `handle_encoder_group_reconfigure_request(encoder)`.
pub fn handle_encoder_group_reconfigure_request<E: GroupReconfigureRequest>(encoder: &mut E) {
    if !encoder.load_group() {
        return;
    }

    encoder.lock_group();
    let mut group = encoder.group_reconfig();
    let mut encoder_reconfig = encoder.encoder_reconfig();
    let input = FrameInput {
        num_encoders: encoder.group_encoders(),
        num_encoders_started: encoder.group_started(),
        frame_rate_divisors_lcm: encoder.group_divisors_lcm(),
        cur_pts: encoder.cur_pts(),
        timebase_num: encoder.timebase_num(),
        frame_rate_divisor: encoder.frame_rate_divisor(),
    };
    if reconfig::frame(&mut group, &mut encoder_reconfig, &input) {
        encoder.request_reconfigure();
    }
    encoder.set_encoder_reconfig(&encoder_reconfig);
    encoder.set_group_reconfig(&group);
    encoder.unlock_group();
}
