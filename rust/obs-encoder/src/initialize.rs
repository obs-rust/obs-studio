//! `obs_encoder_initialize()` (`libobs/obs-encoder-initialize.c.h`, #6285):
//! the start of an encoder's plugin instance, run by
//! `obs_output_initialize_encoders()` for each of an output's encoders.
//!
//! Under the init mutex, an encoder with no media logs and fails; an active
//! encoder, or one already initialized, succeeds with nothing else done.
//! Otherwise the encoder is shut down, its GPU rescaling is set up, and when
//! its original type has a create, reroute is allowed for that call only:
//! the active info is restored from the original and the plugin's create
//! runs. No data fails. A video encoder with no CPU encode callback and no
//! GPU textures to encode is refused: the video format's name is read once,
//! the refusal is logged, the encoder is shut down and the last error names
//! the format. An encoder whose original type is audio gets its audio
//! buffers set up; then it is marked initialized.
//!
//! Every read and write goes through [`Encoder`], in the original's order,
//! so the private layout, the mutex, the log lines, the plugin call, the GPU
//! rescale setup and the reroute admission flag stay in C.

use core::ffi::c_char;

/// `OBS_ENCODER_AUDIO`.
pub const AUDIO: i32 = 0;
/// `OBS_ENCODER_VIDEO`.
pub const VIDEO: i32 = 1;

/// One encoder being initialized, as the initializer sees it.
pub trait Encoder {
    /// `pthread_mutex_lock(&encoder->init_mutex)`.
    fn lock_init(&mut self);
    /// `encoder->media` is not NULL.
    fn has_media(&mut self) -> bool;
    /// The "has no media set" error line.
    fn log_no_media(&mut self);
    /// `encoder_active(encoder)`.
    fn active(&mut self) -> bool;
    /// `encoder->initialized`.
    fn initialized(&mut self) -> bool;
    /// `obs_encoder_shutdown(encoder)`.
    fn shutdown(&mut self);
    /// `maybe_set_up_gpu_rescale(encoder)`.
    fn gpu_rescale(&mut self);
    /// `encoder->orig_info.create` is not NULL.
    fn has_create(&mut self) -> bool;
    /// `can_reroute = allowed`.
    fn set_reroute(&mut self, allowed: bool);
    /// `encoder->info = encoder->orig_info`.
    fn restore_info(&mut self);
    /// `encoder->context.data = encoder->orig_info.create(settings, encoder)`.
    fn plugin_create(&mut self);
    /// `encoder->context.data` is not NULL.
    fn has_data(&mut self) -> bool;
    /// `encoder->info.type`.
    fn info_type(&mut self) -> i32;
    /// `encoder->info.encode` is not NULL.
    fn has_encode(&mut self) -> bool;
    /// `gpu_encode_available(encoder)`.
    fn gpu_encode_available(&mut self) -> bool;
    /// The video format's name, or "unknown" with no video output info.
    fn format_name(&mut self) -> *const c_char;
    /// The "can only encode GPU textures" error line.
    fn log_texture_only(&mut self, format: *const c_char);
    /// `obs_encoder_set_last_error()` with the texture-only message.
    fn texture_only_error(&mut self, format: *const c_char);
    /// `encoder->orig_info.type`.
    fn orig_type(&mut self) -> i32;
    /// `intitialize_audio_encoder(encoder)`.
    fn init_audio(&mut self);
    /// `encoder->initialized = true`.
    fn set_initialized(&mut self);
    /// `pthread_mutex_unlock(&encoder->init_mutex)`.
    fn unlock_init(&mut self);
}

/// `obs_encoder_initialize_internal(encoder)`.
fn initialize_internal<E: Encoder>(encoder: &mut E) -> bool {
    if !encoder.has_media() {
        encoder.log_no_media();
        return false;
    }
    if encoder.active() || encoder.initialized() {
        return true;
    }

    encoder.shutdown();
    encoder.gpu_rescale();

    if encoder.has_create() {
        encoder.set_reroute(true);
        encoder.restore_info();
        encoder.plugin_create();
        encoder.set_reroute(false);
    }
    if !encoder.has_data() {
        return false;
    }

    if encoder.info_type() == VIDEO && !encoder.has_encode() && !encoder.gpu_encode_available() {
        let format = encoder.format_name();
        encoder.log_texture_only(format);
        encoder.shutdown();
        encoder.texture_only_error(format);
        return false;
    }

    if encoder.orig_type() == AUDIO {
        encoder.init_audio();
    }
    encoder.set_initialized();
    true
}

/// `obs_encoder_initialize(encoder)` for a non-NULL encoder.
pub fn initialize<E: Encoder>(encoder: &mut E) -> bool {
    encoder.lock_init();
    let success = initialize_internal(encoder);
    encoder.unlock_init();
    success
}
