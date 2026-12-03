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

/// Put `encoder` into `group`, move it from its current group, or take it out
/// with a NULL group. Returns whether the encoder belongs to the group
/// afterwards.
///
/// The destination is checked before the old group is left, so a refused move
/// leaves the encoder where it was (#2932). The join checks the destination
/// again under its mutex; the two group mutexes are never held together.
pub fn set_group<H: Host>(
    host: &mut H,
    encoder: Option<H::Encoder>,
    group: Option<H::Group>,
) -> bool {
    if !host.valid(encoder) {
        return false;
    }
    let Some(encoder) = encoder else {
        return false;
    };

    if host.active(encoder) {
        host.log_already_active(encoder);
        return false;
    }

    // Already in this group: nothing to leave or join. Like the C, read the
    // encoder's group only when a destination is given.
    if group.is_some() && host.group_of(encoder) == group {
        return true;
    }

    // Check the new group before leaving the old one. The join below checks
    // again under the new group's mutex.
    if let Some(group) = group
        && host.num_started(group) != 0
    {
        host.log_specified_started();
        return false;
    }

    // The C reads `encoder->encoder_group` again here, after the destination
    // check: a refused move must still leave the encoder where it was.
    if let Some(old_group) = host.group_of(encoder) {
        host.lock(old_group);
        if host.started(old_group) != 0 {
            host.unlock(old_group);
            host.log_old_started(encoder);
            return false;
        }
        host.erase(old_group, encoder);
        host.clear_group(encoder);
        host.release(encoder);
        host.unlock(old_group);
    }

    let Some(group) = group else {
        return true;
    };

    host.lock(group);

    if host.started(group) != 0 {
        host.unlock(group);
        host.log_specified_started();
        return false;
    }

    let Some(reference) = host.get_ref(encoder) else {
        host.unlock(group);
        return false;
    };
    host.push_back(group, reference);
    host.set_group(encoder, group);

    host.unlock(group);

    true
}
