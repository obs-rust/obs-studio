//! `obs_encoder_stop()` (`libobs/obs-encoder-stop.c.h`, #6277).
//!
//! An output's end of data capture calls it for each of its encoders, with
//! the packet callback and parameter it started the encoder with.
//!
//! A NULL encoder, then a NULL callback, is refused with the original's
//! debug line. Then, under the init mutex and the callbacks mutex, the
//! callback is looked up and, when found ([`crate::encoder_lifecycle::found`]),
//! erased; the stop is the encoder's last when no callback is left
//! ([`crate::encoder_lifecycle::last`]). The callbacks mutex is released. A
//! stop that is not the last releases the init mutex and is done. The last
//! one disconnects the encoder (`remove_connection(encoder, true)`) before
//! releasing the init mutex; then, when the encoder is in a group (read after
//! the release), it takes the group's mutex and destroys the group when the
//! group was marked to be destroyed on stop and none of its encoders is
//! started any more ([`crate::encoder_lifecycle::group_idle`]; the
//! destruction releases the mutex), or releases the mutex.
//!
//! Every read and write goes through [`Encoder`], in the original's order,
//! so the private layout, the mutexes, the callback list,
//! `remove_connection()` and the group's destruction stay in C.

/// One encoder being stopped, as the stop sees it.
pub trait Encoder {
    /// `obs_encoder_valid(encoder, "obs_encoder_stop")`, with its debug line.
    fn valid(&mut self) -> bool;
    /// `obs_ptr_valid(new_packet_obj.obj, "obs_encoder_stop")`, with its
    /// debug line.
    fn callback_valid(&mut self) -> bool;
    /// `pthread_mutex_lock(&init_mutex)`.
    fn lock_init(&mut self);
    /// `pthread_mutex_unlock(&init_mutex)`.
    fn unlock_init(&mut self);
    /// `pthread_mutex_lock(&callbacks_mutex)`.
    fn lock_callbacks(&mut self);
    /// `pthread_mutex_unlock(&callbacks_mutex)`.
    fn unlock_callbacks(&mut self);
    /// `get_callback_idx(encoder, new_packet, param)`.
    fn callback_idx(&mut self) -> usize;
    /// `da_erase(callbacks, idx)`.
    fn erase_callback(&mut self, idx: usize);
    /// `callbacks.num`.
    fn callback_count(&mut self) -> usize;
    /// `remove_connection(encoder, true)`.
    fn remove_connection(&mut self);
    /// `encoder_group`, kept for the group steps below; true when it is not
    /// NULL.
    fn load_group(&mut self) -> bool;
    /// `pthread_mutex_lock(&group->mutex)` on the loaded group.
    fn lock_group(&mut self);
    /// `pthread_mutex_unlock(&group->mutex)` on the loaded group.
    fn unlock_group(&mut self);
    /// `group->destroy_on_stop`.
    fn destroy_on_stop(&mut self) -> bool;
    /// `group->num_encoders_started`.
    fn group_started(&mut self) -> u32;
    /// `obs_encoder_group_actually_destroy(group)`, which releases the
    /// group's mutex.
    fn destroy_group(&mut self);
}

/// `obs_encoder_stop(encoder, new_packet, param)`.
pub fn stop<E: Encoder>(encoder: &mut E) {
    if !encoder.valid() {
        return;
    }
    if !encoder.callback_valid() {
        return;
    }

    encoder.lock_init();
    encoder.lock_callbacks();

    let mut last = false;
    let idx = encoder.callback_idx();
    if crate::encoder_lifecycle::found(idx) {
        encoder.erase_callback(idx);
        last = crate::encoder_lifecycle::last(encoder.callback_count());
    }

    encoder.unlock_callbacks();

    if last {
        encoder.remove_connection();
        encoder.unlock_init();

        // Destroying the group only here, with the init mutex released,
        // keeps its destruction from destroying the encoder inside the
        // functions above (the original's comment).
        if encoder.load_group() {
            encoder.lock_group();
            if encoder.destroy_on_stop()
                && crate::encoder_lifecycle::group_idle(encoder.group_started())
            {
                encoder.destroy_group();
            } else {
                encoder.unlock_group();
            }
        }
        return;
    }

    encoder.unlock_init();
}
