//! `obs_encoder_update()` (`libobs/obs-encoder-update.c.h`, #6329): a
//! settings change on an encoder.
//!
//! A NULL encoder logs `obs_encoder_update: Null 'encoder' parameter` and
//! does nothing else. Otherwise the incoming settings are merged into the
//! stored ones (`obs_data_apply()`, which takes NULL), and that is all while
//! the encoder has no codec data yet or its type has no `update` callback.
//! An inactive encoder calls `update` at once, timed for the source
//! profiler. An active one defers it, since the codec may not be
//! re-entrant: ungrouped, `reconfigure_requested` is set and the encoder
//! thread applies it at the next frame; grouped, the group's reconfigure
//! state is stepped under the group mutex
//! ([`crate::encoder_group_reconfig::update`]) so every encoder of the group
//! applies it on the same frame.
//!
//! Every read and write goes through [`Encoder`], in the original's order,
//! so the private layout, the plugin callback, the profiler and the group
//! mutex stay in C. Nothing of the encoder is held while the callback runs,
//! which may update the same encoder again.

use crate::encoder_group_reconfig::Group;
use core::ffi::CStr;

/// One live encoder being updated, as `obs_encoder_update()` sees it.
pub trait Encoder {
    /// `obs_data_apply(encoder->context.settings, settings)` with the
    /// caller's incoming settings.
    fn apply_settings(&mut self);
    /// `encoder->context.data != NULL`.
    fn has_data(&mut self) -> bool;
    /// `encoder->info.update != NULL`.
    fn has_update(&mut self) -> bool;
    /// `os_atomic_load_bool(&encoder->active)`.
    fn active(&mut self) -> bool;
    /// `encoder->info.update(encoder->context.data,
    /// encoder->context.settings)`, timed for the source profiler.
    fn call_update(&mut self);
    /// `encoder->encoder_group`, kept for the group steps below; true when
    /// it is not NULL.
    fn load_group(&mut self) -> bool;
    /// `encoder->reconfigure_requested = true`.
    fn request_reconfigure(&mut self);
    /// `pthread_mutex_lock(&group->mutex)` on the loaded group.
    fn lock_group(&mut self);
    /// `group_reconfig_get(group)`.
    fn group_reconfig(&mut self) -> Group;
    /// `group->encoders.num`.
    fn group_encoders(&mut self) -> usize;
    /// `encoder->last_handled_reconfigure_request`.
    fn last_handled_reconfigure_request(&mut self) -> u64;
    /// `group_reconfig_set(group, &reconfig)`.
    fn set_group_reconfig(&mut self, reconfig: &Group);
    /// `pthread_mutex_unlock(&group->mutex)` on the loaded group.
    fn unlock_group(&mut self);
}

/// `obs_encoder_update(encoder, settings)`; `None` is a NULL encoder, for
/// which `log` gets the function's name.
pub fn update<E: Encoder>(encoder: Option<&mut E>, log: impl FnOnce(&'static CStr)) {
    let Some(encoder) = encoder else {
        log(c"obs_encoder_update");
        return;
    };

    encoder.apply_settings();

    // Not initialized yet: only the settings change.
    if !encoder.has_data() {
        return;
    }
    // The type does not take updates.
    if !encoder.has_update() {
        return;
    }

    if !encoder.active() {
        encoder.call_update();
        return;
    }

    // Active: the codec may not be re-entrant, so the update is deferred to
    // the encoder thread's next frame.
    if !encoder.load_group() {
        encoder.request_reconfigure();
        return;
    }

    // Encoders start a new GOP when reconfigured, so a group reconfigures
    // all of its encoders on the same frame.
    encoder.lock_group();
    let mut reconfig = encoder.group_reconfig();
    let num_encoders = encoder.group_encoders();
    let last_handled = encoder.last_handled_reconfigure_request();
    crate::encoder_group_reconfig::update(&mut reconfig, num_encoders, last_handled);
    encoder.set_group_reconfig(&reconfig);
    encoder.unlock_group();
}
