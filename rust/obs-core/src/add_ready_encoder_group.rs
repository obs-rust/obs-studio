//! Safe core of `libobs/obs-add-ready-encoder-group.c.h`:
//! `add_ready_encoder_group()`, which queues a started encoder group for the
//! graphics thread's `video_sleep()` to start.
//!
//! Four steps, once each and in this order: take one weak reference to the
//! encoder (`obs_encoder_get_weak_encoder()`, outside the lock; no weak
//! reference when the encoder has no control), lock the core's
//! `encoder_group_mutex`, append the weak handle to `ready_encoder_groups`
//! (also when it is NULL, as the C pushes `&weak` either way), and unlock.
//! The list, its mutex and the weak reference's lifetime stay with the
//! caller; `video_sleep()` and the core teardown release the entries.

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

/// The encoder and the core's ready list as the call sees them:
/// `obs_encoder_get_weak_encoder(encoder)`, `obs->video.encoder_group_mutex`
/// and `da_push_back(obs->video.ready_encoder_groups, &weak)`.
pub trait Host {
    /// An `obs_weak_encoder_t *`, passed through untouched.
    type Weak: Copy;
    /// `obs_encoder_get_weak_encoder(encoder)`: one weak addref, or `None`
    /// when the encoder has no control.
    fn get_weak(&mut self) -> Option<Self::Weak>;
    /// Lock `encoder_group_mutex`.
    fn lock(&mut self);
    /// Append one entry to `ready_encoder_groups`, growing it when full.
    fn push(&mut self, weak: Option<Self::Weak>);
    /// Unlock `encoder_group_mutex`.
    fn unlock(&mut self);
}

/// Queue the encoder's group on the core's ready list.
pub fn add_ready_encoder_group<H: Host>(host: &mut H) {
    let weak = host.get_weak();
    host.lock();
    host.push(weak);
    host.unlock();
}
