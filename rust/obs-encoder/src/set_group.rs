//! `obs_encoder_set_group()` from `libobs/obs-encoder-set-group.c.h`: put an
//! encoder into a GOP-aligned encoder group, move it between groups, or take
//! it out.
//!
//! The order and every lock and unlock point stay here. The host owns the C
//! private layout: validity, the active flag, the encoder's group pointer, the
//! groups' mutexes and `num_encoders_started`, the encoder darrays, and the
//! reference pair. The two group mutexes are never held together: the
//! destination is checked first through [`Host::num_started`] (which takes and
//! releases its own mutex), the old group is left completely before the new
//! one is locked.

/// An encoder group as the C API sees it. Opaque to the safe core.
pub trait Host {
    /// The caller's live encoder, never NULL once [`Host::valid`] accepts it.
    type Encoder: Copy + PartialEq;
    /// A live group; `None` in [`set_group`] is the C NULL group.
    type Group: Copy + PartialEq;

    /// `obs_encoder_valid(encoder, "obs_encoder_set_group")`: the NULL check
    /// and its debug line.
    fn valid(&mut self, encoder: Option<Self::Encoder>) -> bool;

    /// `obs_encoder_active(encoder)`, the atomic active flag.
    fn active(&mut self, encoder: Self::Encoder) -> bool;

    /// The error line naming the encoder that is already active.
    fn log_already_active(&mut self, encoder: Self::Encoder);

    /// `encoder->encoder_group`, the group the encoder is currently in.
    fn group_of(&mut self, encoder: Self::Encoder) -> Option<Self::Group>;

    /// `obs_encoder_group_num_started(group)`: takes and releases the
    /// destination group's own mutex.
    fn num_started(&mut self, group: Self::Group) -> u32;

    /// The error line for a destination group that has started encoders.
    fn log_specified_started(&mut self);

    /// Take a group's mutex.
    fn lock(&mut self, group: Self::Group);

    /// `group->num_encoders_started`, read with the group's mutex held.
    fn started(&mut self, group: Self::Group) -> u32;

    /// The error line for an existing group that has started encoders.
    fn log_old_started(&mut self, encoder: Self::Encoder);

    /// `da_erase_item(group->encoders, &encoder)`, under the group's mutex.
    fn erase(&mut self, group: Self::Group, encoder: Self::Encoder);

    /// Clear `encoder->encoder_group`.
    fn clear_group(&mut self, encoder: Self::Encoder);

    /// Drop the group's strong reference, under the group's mutex.
    fn release(&mut self, encoder: Self::Encoder);

    /// Release a group's mutex.
    fn unlock(&mut self, group: Self::Group);

    /// `obs_encoder_get_ref(encoder)`, under the destination group's mutex.
    fn get_ref(&mut self, encoder: Self::Encoder) -> Option<Self::Encoder>;

    /// `da_push_back(group->encoders, &reference)`, under the group's mutex.
    fn push_back(&mut self, group: Self::Group, reference: Self::Encoder);

    /// Set `encoder->encoder_group = group`, under the group's mutex.
    fn set_group(&mut self, encoder: Self::Encoder, group: Self::Group);
}

pub fn set_group<H: Host>(
    _host: &mut H,
    _encoder: Option<H::Encoder>,
    _group: Option<H::Group>,
) -> bool {
    todo!("port obs_encoder_set_group")
}
