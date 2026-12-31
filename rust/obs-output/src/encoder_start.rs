//! `obs_encoder_start()` (`libobs/obs-encoder-start.c.h`, #6282).
//!
//! An output's begin data capture calls it for each of its encoders, with
//! the packet callback and parameter the encoder delivers to.
//!
//! A NULL encoder, then a NULL callback, is refused with the original's
//! debug line. Then, under the init mutex, `obs_encoder_start_internal()`
//! runs: an encoder with no media is left alone. One whose plugin data is gone
//! is initialized again, and left alone when that fails: an intentional
//! difference from the C, which leaves every encoder without data alone
//! (#8375). Then, under the callbacks mutex, the start
//! is the encoder's first when it has no callback yet
//! ([`crate::encoder_lifecycle::first`], asked before the lookup), and the
//! callback and parameter are added when they are not there already
//! ([`crate::encoder_lifecycle::found`]). After the callbacks mutex is
//! released, the first start clears `paused`, resets the pause data, empties
//! the packet times, zeroes `cur_pts` and connects the encoder
//! (`add_connection()`). A later start that added its callback asks a video
//! encoder ([`crate::encoder_audio_start::not_video`], the type read only
//! when the callback was added) for a keyframe when the plugin has
//! `request_keyframe` (read only for a video encoder). The init mutex is
//! released last.
//!
//! Every read and write goes through [`Encoder`], in the original's order,
//! so the private layout, the mutexes, the callback list, the pause data,
//! `add_connection()` and the plugin call stay in C.

/// One encoder being started, as the start sees it.
pub trait Encoder {
    /// `obs_encoder_valid(encoder, "obs_encoder_start")`, with its debug
    /// line.
    fn valid(&mut self) -> bool;
    /// `obs_ptr_valid(new_packet_obj.obj, "obs_encoder_start")`, with its
    /// debug line.
    fn callback_valid(&mut self) -> bool;
    /// `pthread_mutex_lock(&init_mutex)`.
    fn lock_init(&mut self);
    /// `pthread_mutex_unlock(&init_mutex)`.
    fn unlock_init(&mut self);
    /// `context.data != NULL`.
    fn has_data(&mut self) -> bool;
    /// `media != NULL`.
    fn has_media(&mut self) -> bool;
    /// `obs_encoder_initialize(encoder)`: creates the plugin data again; false
    /// when that fails.
    fn initialize(&mut self) -> bool;
    /// `pthread_mutex_lock(&callbacks_mutex)`.
    fn lock_callbacks(&mut self);
    /// `pthread_mutex_unlock(&callbacks_mutex)`.
    fn unlock_callbacks(&mut self);
    /// `callbacks.num`.
    fn callback_count(&mut self) -> usize;
    /// `get_callback_idx(encoder, new_packet, param)`.
    fn callback_idx(&mut self) -> usize;
    /// `da_push_back(callbacks, &cb)` with `{false, new_packet, param}`.
    fn push_callback(&mut self);
    /// `os_atomic_set_bool(&paused, false)`.
    fn unpause(&mut self);
    /// `pause_reset(&pause)`.
    fn pause_reset(&mut self);
    /// `encoder_packet_times.num = 0`.
    fn clear_packet_times(&mut self);
    /// `cur_pts = 0`.
    fn zero_pts(&mut self);
    /// `add_connection(encoder)`.
    fn add_connection(&mut self);
    /// `(int)info.type`.
    fn encoder_type(&mut self) -> i32;
    /// `info.request_keyframe != NULL`.
    fn has_request_keyframe(&mut self) -> bool;
    /// `info.request_keyframe(context.data)`.
    fn request_keyframe(&mut self);
}

/// `obs_encoder_start(encoder, new_packet, param)`.
pub fn start<E: Encoder>(encoder: &mut E) {
    if !encoder.valid() {
        return;
    }
    if !encoder.callback_valid() {
        return;
    }

    encoder.lock_init();
    start_internal(encoder);
    encoder.unlock_init();
}

/// `obs_encoder_start_internal()`, under the init mutex.
fn start_internal<E: Encoder>(encoder: &mut E) {
    let has_data = encoder.has_data();
    if !encoder.has_media() {
        return;
    }
    // The output initialized its encoders before it began to connect. Since
    // then, the last other output on this one can have stopped, which shuts
    // the encoder down (#8375). That stop holds the init mutex too, so none
    // gets in between here.
    if !has_data && !encoder.initialize() {
        return;
    }

    encoder.lock_callbacks();

    let first = crate::encoder_lifecycle::first(encoder.callback_count());

    let idx = encoder.callback_idx();
    let added = !crate::encoder_lifecycle::found(idx);
    if added {
        encoder.push_callback();
    }

    encoder.unlock_callbacks();

    if first {
        encoder.unpause();
        encoder.pause_reset();

        // do_encode() appends without a lock on the delivering thread, so
        // the packet times can only be reset while the encoder is
        // disconnected. The pts restarts here, so no old entry may match
        // it (the original's comment).
        encoder.clear_packet_times();
        encoder.zero_pts();
        encoder.add_connection();
    } else if added
        && !crate::encoder_audio_start::not_video(encoder.encoder_type())
        && encoder.has_request_keyframe()
    {
        // The new output gets no packet before a keyframe, and the running
        // encoder's next scheduled one can be many seconds away (the
        // original's comment).
        encoder.request_keyframe();
    }
}
