//! `obs_output_audio()` (`libobs/obs-output-audio.c.h`, #5655).
//!
//! The getter refuses a NULL output (the `obs_output_valid()` diagnostic)
//! with NULL. A raw output (not `OBS_OUTPUT_ENCODED`) gives its own audio,
//! whatever its other flags. An encoded output gives the audio of the
//! encoder in its first occupied audio slot (`get_first_audio_encoder_index()`,
//! whose rule is [`crate::output_slots::first_slot`]), which may itself be
//! NULL, or NULL when no slot is occupied.
//!
//! Every read of the output goes through [`Output`], in the original's
//! order, so the private layout stays in C.

/// One output, as the getter sees it.
pub trait Output {
    /// An audio (`audio_t *`), never NULL.
    type Audio: Copy;

    /// `obs_output_valid(output, "obs_output_audio")`: false, after its
    /// debug log, for a NULL output.
    fn valid(&mut self) -> bool;
    /// `flag_encoded()`.
    fn encoded(&mut self) -> bool;
    /// `output->audio`.
    fn own_audio(&mut self) -> Option<Self::Audio>;
    /// `get_first_audio_encoder_index()`: the first occupied audio slot.
    fn first_encoder(&mut self) -> Option<usize>;
    /// `obs_encoder_audio(output->audio_encoders[index])`.
    fn encoder_audio(&mut self, index: usize) -> Option<Self::Audio>;
}

/// `obs_output_audio(output)`.
pub fn audio<O: Output>(output: &mut O) -> Option<O::Audio> {
    if !output.valid() {
        return None;
    }
    if !output.encoded() {
        return output.own_audio();
    }
    output
        .first_encoder()
        .and_then(|index| output.encoder_audio(index))
}
