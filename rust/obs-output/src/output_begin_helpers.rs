//! `pair_encoders()` and `calculate_batch_size()`
//! (`libobs/obs-output-begin-helpers.c.h`, #6713): the two helpers that
//! `obs_output_begin_data_capture()` runs before it hooks the encoders.
//!
//! Pair: with no video encoder (`get_first_video_encoder_index()`) nothing
//! happens. Otherwise the first video encoder's `init_mutex` is locked; when
//! it is already active ([`pair_video`]) it is unlocked and nothing changes.
//! Then each audio slot in order: its encoder's `init_mutex` is locked and,
//! when it is inactive and unpaired ([`pair_audio`]), a weak reference of the
//! audio encoder, then one of the video encoder, are taken, and each is pushed
//! onto the other's `paired_encoders`; the audio encoder is unlocked. Last the
//! video encoder is unlocked.
//!
//! Batch size: the output's `interleaver_max_batch_size` is set to 0, the
//! video info read, then each video slot's interval ([`video_interval`] of
//! the frame rate and the encoder's frame rate divisor) and each audio
//! slot's ([`audio_interval`] of its sample rate and frame size) collected
//! in slot order, video first; [`batch_size`] of them is stored and logged
//! at debug level.
//!
//! Every read, write, lock, weak reference, push and the log go through
//! [`BeginHelpers`], so the output and its encoders stay in C.
//!
//! Intentional difference: the C reads the video slot at the index
//! `get_first_video_encoder_index()` returned and locks it unchecked; a slot
//! emptied by another thread in between crashes the C. Here nothing is
//! paired, as with no video encoder. With no video the C reads an
//! uninitialized `struct obs_video_info`; the adapter reads a frame rate of
//! 0/0, whose interval is 0 ([`crate::output_begin`]'s own difference).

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


/// One output and its encoders, as the two helpers see them.
pub trait BeginHelpers {
    /// An encoder of the output (never NULL).
    type Encoder: Copy;
    /// A weak reference of an encoder (`obs_weak_encoder_t *`).
    type Weak: Copy;
    /// `output->video_encoders[slot]`; `None` for NULL.
    fn video_encoder(&mut self, slot: usize) -> Option<Self::Encoder>;
    /// `output->audio_encoders[slot]`; `None` for NULL.
    fn audio_encoder(&mut self, slot: usize) -> Option<Self::Encoder>;
    /// `get_first_video_encoder_index(output, &index)`: the index, or `None`
    /// when it returns false.
    fn first_video_encoder_index(&mut self) -> Option<usize>;
    /// `pthread_mutex_lock(&encoder->init_mutex)`.
    fn lock(&mut self, encoder: Self::Encoder);
    /// `pthread_mutex_unlock(&encoder->init_mutex)`.
    fn unlock(&mut self, encoder: Self::Encoder);
    /// `encoder->active`.
    fn active(&mut self, encoder: Self::Encoder) -> bool;
    /// `encoder->paired_encoders.num`.
    fn paired_count(&mut self, encoder: Self::Encoder) -> usize;
    /// `obs_encoder_get_weak_encoder(encoder)`.
    fn weak(&mut self, encoder: Self::Encoder) -> Self::Weak;
    /// `da_push_back(encoder->paired_encoders, &weak)`.
    fn push_paired(&mut self, encoder: Self::Encoder, weak: Self::Weak);
    /// `output->interleaver_max_batch_size = size`.
    fn set_batch_size(&mut self, size: usize);
    /// `obs_get_video_info(&ovi)`: `(ovi.fps_num, ovi.fps_den)`.
    fn video_info(&mut self) -> (u32, u32);
    /// `obs_encoder_get_frame_rate_divisor(encoder)`.
    fn frame_rate_divisor(&mut self, encoder: Self::Encoder) -> u32;
    /// `obs_encoder_get_sample_rate(encoder)`.
    fn sample_rate(&mut self, encoder: Self::Encoder) -> u32;
    /// `obs_encoder_get_frame_size(encoder)`.
    fn frame_size(&mut self, encoder: Self::Encoder) -> usize;
    /// The debug line "Maximum interleaver batch size for '<name>'
    /// calculated to be <interleaver_max_batch_size> packets".
    fn log_batch_size(&mut self);
}

/// `pair_encoders(output)`.
pub fn pair_encoders<H: BeginHelpers>(_helpers: &mut H) {
    todo!("pair_encoders (#6713)")
}

/// `calculate_batch_size(output)`.
pub fn calculate_batch_size<H: BeginHelpers>(_helpers: &mut H) {
    todo!("calculate_batch_size (#6713)")
}
