//! Safe core of `libobs/obs-video-start-ready-encoder-groups.c.h`:
//! `obs_video_start_ready_encoder_groups()`, `video_sleep()`'s drain of the
//! encoder groups `add_ready_encoder_group()` queued (#7407).
//!
//! Under the core's `encoder_group_mutex` the ready list is walked in order,
//! its length read again before each step. Each entry is upgraded to a
//! strong encoder and its weak reference released before the encoder is
//! looked at; a dead entry is skipped. For an encoder in a group, the
//! group's mutex is taken inside the core's; when
//! [`crate::video_pacing::group_starts`] says the group starts, its start
//! timestamp becomes `frame_time` and every member, in order (the member
//! count read again before each step), gets a strong reference. The group
//! mutex is released before any member is aligned with the start timestamp
//! and released, in order (#2920: aligning takes video-io's input mutex,
//! which the video thread holds while taking the group mutex). Then the
//! upgraded encoder is released. Finally the list is cleared, keeping its
//! storage, and the core mutex released.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::unreachable
)]

/// The ready list, the encoders and their groups as the drain sees them.
pub trait Host {
    /// An `obs_weak_encoder_t *` list entry (NULL entries included).
    type Weak: Copy;
    /// An `obs_encoder_t *`.
    type Encoder: Copy;
    /// A `struct obs_encoder_group *`.
    type Group: Copy;
    /// Lock the core's `encoder_group_mutex`.
    fn lock(&mut self);
    /// Unlock the core's `encoder_group_mutex`.
    fn unlock(&mut self);
    /// One read of `ready_encoder_groups.num`.
    fn count(&mut self) -> usize;
    /// One read of `ready_encoder_groups.array[index]`.
    fn at(&mut self, index: usize) -> Self::Weak;
    /// `obs_weak_encoder_get_encoder(weak)`: `None` for a dead or NULL entry.
    fn upgrade(&mut self, weak: Self::Weak) -> Option<Self::Encoder>;
    /// `obs_weak_encoder_release(weak)`.
    fn release_weak(&mut self, weak: Self::Weak);
    /// `encoder->encoder_group`.
    fn group(&mut self, encoder: Self::Encoder) -> Option<Self::Group>;
    /// Lock `group->mutex`.
    fn lock_group(&mut self, group: Self::Group);
    /// Unlock `group->mutex`.
    fn unlock_group(&mut self, group: Self::Group);
    /// `group->num_encoders_started`.
    fn started(&mut self, group: Self::Group) -> u32;
    /// One read of `group->encoders.num`.
    fn members(&mut self, group: Self::Group) -> usize;
    /// `group->encoders.array[index]`.
    fn member(&mut self, group: Self::Group, index: usize) -> Self::Encoder;
    /// `group->start_timestamp`.
    fn start(&mut self, group: Self::Group) -> u64;
    /// `group->start_timestamp = start`.
    fn set_start(&mut self, group: Self::Group, start: u64);
    /// `obs_encoder_get_ref(encoder)`, result ignored as in C.
    fn get_ref(&mut self, encoder: Self::Encoder);
    /// `obs_encoder_align_frame_rate_divisor(encoder, start)`.
    fn align(&mut self, encoder: Self::Encoder, start: u64);
    /// `obs_encoder_release(encoder)`.
    fn release(&mut self, encoder: Self::Encoder);
    /// `da_clear(ready_encoder_groups)`: empty, storage kept.
    fn clear(&mut self);
}

/// Start every queued group whose last member just started, on `frame_time`,
/// then empty the ready list.
pub fn start_ready_encoder_groups<H: Host>(host: &mut H, frame_time: u64) {
    let _ = (host, frame_time);
    todo!("start_ready_encoder_groups (#7407)")
}
