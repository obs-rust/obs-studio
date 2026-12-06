//! `obs_output_initialize_encoders()`
//! (`libobs/obs-output-initialize-encoders.c.h`, #6212).
//!
//! It refuses a NULL output (the `obs_output_valid()` diagnostic) and an
//! output without the encoded flag (the `log_flag_encoded()` warning, which
//! logs as it tests). An active output returns whether its delay is active
//! and initializes nothing. Otherwise, when [`init_video`] allows it, every
//! occupied video slot is initialized in slot order, then, when
//! [`init_audio`] allows it, every occupied audio slot; the first encoder
//! that fails gives the output its last error and the call returns false
//! without trying the encoders after it. `flags` is ignored, as in C.
//!
//! Every read of the output and every call goes through [`Output`], in the
//! original's order, so the private layout stays in C.
use crate::output_start::{init_audio, init_video};
use core::ffi::CStr;

/// `obs_output_initialize_encoders`: the name its checks log.
pub const INITIALIZE_ENCODERS: &CStr = c"obs_output_initialize_encoders";

/// One output, as `obs_output_initialize_encoders()` sees it.
pub trait Output {
    /// An encoder (`obs_encoder_t *`), never NULL.
    type Encoder: Copy;

    /// `obs_output_valid(output, func)`: false, after its debug log, for a
    /// NULL output.
    fn valid(&mut self, func: &'static CStr) -> bool;
    /// `log_flag_encoded(output, func, false)`: the output has the encoded
    /// flag, else a warning.
    fn flag_encoded(&mut self, func: &'static CStr) -> bool;
    /// `active(output)`.
    fn active(&mut self) -> bool;
    /// `delay_active(output)`.
    fn delay_active(&mut self) -> bool;
    /// `output->info.flags`.
    fn flags(&mut self) -> u32;
    /// `MAX_OUTPUT_VIDEO_ENCODERS`.
    fn video_slots(&self) -> usize;
    /// `MAX_OUTPUT_AUDIO_ENCODERS`.
    fn audio_slots(&self) -> usize;
    /// `output->video_encoders[index]`, below [`Output::video_slots`].
    fn video_encoder(&mut self, index: usize) -> Option<Self::Encoder>;
    /// `output->audio_encoders[index]`, below [`Output::audio_slots`].
    fn audio_encoder(&mut self, index: usize) -> Option<Self::Encoder>;
    /// `obs_encoder_initialize(encoder)`.
    fn initialize(&mut self, encoder: Self::Encoder) -> bool;
    /// `obs_output_set_last_error(output, obs_encoder_get_last_error(encoder))`.
    fn take_last_error(&mut self, encoder: Self::Encoder);
}

/// `obs_output_initialize_encoders(output, flags)`.
pub fn initialize_encoders<O: Output>(output: &mut O, flags: u32) -> bool {
    let _ = flags;
    if !output.valid(INITIALIZE_ENCODERS) {
        return false;
    }
    if !output.flag_encoded(INITIALIZE_ENCODERS) {
        return false;
    }
    if output.active() {
        return output.delay_active();
    }

    if init_video(output.flags()) && !initialize_video(output) {
        return false;
    }
    if init_audio(output.flags()) && !initialize_audio(output) {
        return false;
    }

    true
}

/// `initialize_video_encoders(output)`.
fn initialize_video<O: Output>(output: &mut O) -> bool {
    for index in 0..output.video_slots() {
        if let Some(video) = output.video_encoder(index)
            && !output.initialize(video)
        {
            output.take_last_error(video);
            return false;
        }
    }
    true
}

/// `initialize_audio_encoders(output)`.
fn initialize_audio<O: Output>(output: &mut O) -> bool {
    for index in 0..output.audio_slots() {
        if let Some(audio) = output.audio_encoder(index)
            && !output.initialize(audio)
        {
            output.take_last_error(audio);
            return false;
        }
    }
    true
}
