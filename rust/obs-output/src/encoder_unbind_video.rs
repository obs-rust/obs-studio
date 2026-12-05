//! `obs_encoder_unbind_video()` and `obs_encoder_rebind_video()`
//! (`libobs/obs-encoder-unbind-video.c.h`, #6166).
//!
//! `obs_reset_video()` calls them for every video encoder: unbind before it
//! frees the video mixes, rebind after it created the new ones.
//!
//! Unbind refuses an encoder that is not a video encoder
//! ([`crate::encoder_audio_start::not_video`]) before it takes the init
//! lock. Under the lock, an encoder whose media is one of the freed videos
//! and that is not active is shut down first when it is initialized (and
//! marked not initialized), then its media, read after the shutdown (a GPU
//! rescaled encoder's shutdown puts its main video back), is returned, the
//! binding is cleared through `encoder_set_video(encoder, NULL)` and its
//! original video is cleared. Any other encoder is left alone and gets NULL.
//!
//! Rebind, under the init lock, binds the new video through
//! `encoder_set_video()` only when the encoder has no media, is not
//! initialized and is not active.
//!
//! Every read and write of the encoder goes through [`Encoder`], in the
//! original's order, so the private layout stays in C.

/// One encoder, as unbind and rebind see it.
pub trait Encoder {
    /// A video (`video_t *`).
    type Video: Copy + PartialEq;

    /// `info.type`.
    fn kind(&mut self) -> i32;
    /// `pthread_mutex_lock(&init_mutex)`.
    fn lock(&mut self);
    /// `pthread_mutex_unlock(&init_mutex)`.
    fn unlock(&mut self);
    /// `media`, `None` for NULL.
    fn media(&mut self) -> Option<Self::Video>;
    /// `encoder_active()`.
    fn active(&mut self) -> bool;
    /// `initialized`.
    fn initialized(&mut self) -> bool;
    /// `obs_encoder_shutdown(encoder)`, then `initialized = false`.
    fn shut_down(&mut self);
    /// `encoder_set_video(encoder, video)`.
    fn set_video(&mut self, video: Option<Self::Video>);
    /// `original_video = NULL`.
    fn clear_original(&mut self);
}

/// `obs_encoder_unbind_video(encoder, videos, num)`: the video the encoder
/// was bound to, or `None` when it was left alone.
pub fn unbind<E: Encoder>(encoder: &mut E, videos: &[E::Video]) -> Option<E::Video> {
    if crate::encoder_audio_start::not_video(encoder.kind()) {
        return None;
    }

    encoder.lock();
    let bound = encoder.media().is_some_and(|media| videos.contains(&media));

    let mut video = None;
    if bound && !encoder.active() {
        if encoder.initialized() {
            encoder.shut_down();
        }
        video = encoder.media();
        encoder.set_video(None);
        encoder.clear_original();
    }
    encoder.unlock();
    video
}

/// `obs_encoder_rebind_video(encoder, video)`.
pub fn rebind<E: Encoder>(encoder: &mut E, video: Option<E::Video>) {
    encoder.lock();
    if encoder.media().is_none() && !encoder.initialized() && !encoder.active() {
        encoder.set_video(video);
    }
    encoder.unlock();
}
