//! `obs_encoder_initialize()` (hidden, #6285) over the live adapter
//! `libobs/obs-encoder-initialize-fields.c.h`, which keeps
//! the log lines, the shutdown, the GPU rescale setup, the plugin's create,
//! the GPU texture check, the last error and the audio buffers in C, and the
//! hybrid-only `libobs/obs-encoder-initialize-reroute.c.h`, which keeps the
//! thread-local reroute admission flag.
//! The init mutex goes through its guard ([`EncoderInitLock`], #7706).
use crate::initialize::{Encoder, initialize};
use ::core::ffi::{c_char, c_int, c_void};
use ::core::ptr::NonNull;
use obs_core::ffi::encoder_init_lock::EncoderInitLock;
use obs_core::ffi::encoder_media::EncoderMedia;
use obs_core::ffi::encoder_state::EncoderState;

unsafe extern "C" {
    fn obs_encoder_initialize_entry_log_no_media(encoder: *const c_void);
    fn obs_encoder_initialize_entry_shutdown(encoder: *mut c_void);
    fn obs_encoder_initialize_entry_gpu_rescale(encoder: *mut c_void);
    fn obs_encoder_initialize_entry_has_create(encoder: *const c_void) -> bool;
    fn obs_encoder_initialize_entry_set_reroute(allowed: bool);
    fn obs_encoder_initialize_entry_restore_info(encoder: *mut c_void);
    fn obs_encoder_initialize_entry_plugin_create(encoder: *mut c_void);
    fn obs_encoder_initialize_entry_has_data(encoder: *const c_void) -> bool;
    fn obs_encoder_initialize_entry_type(encoder: *const c_void) -> c_int;
    fn obs_encoder_initialize_entry_has_encode(encoder: *const c_void) -> bool;
    fn obs_encoder_initialize_entry_gpu_encode_available(encoder: *const c_void) -> bool;
    fn obs_encoder_initialize_entry_format_name(video: *const c_void) -> *const c_char;
    fn obs_encoder_initialize_entry_log_texture_only(encoder: *const c_void, format: *const c_char);
    fn obs_encoder_initialize_entry_texture_only_error(encoder: *mut c_void, format: *const c_char);
    fn obs_encoder_initialize_entry_orig_type(encoder: *const c_void) -> c_int;
    fn obs_encoder_initialize_entry_init_audio(encoder: *mut c_void);
}

/// The caller's live, non-NULL encoder.
struct Live {
    encoder: *mut c_void,
    /// The init mutex, while the core holds it.
    init: Option<EncoderInitLock>,
}

impl Live {
    /// The output that the encoder is bound to.
    fn media_owner(&self) -> EncoderMedia {
        // SAFETY: the live encoder of the impl below, which is never NULL.
        unsafe { EncoderMedia::of(NonNull::new_unchecked(self.encoder)) }
    }

    /// The encoder's state flags.
    fn state(&self) -> EncoderState {
        // SAFETY: the live encoder of the impl below, which is never NULL.
        unsafe { EncoderState::of(NonNull::new_unchecked(self.encoder)) }
    }
}

// SAFETY (every method below): the pointer is the caller's live, non-NULL
// encoder, which stays alive for the call, and the core holds its init
// mutex from `lock_init()` to `unlock_init()`.
impl Encoder for Live {
    fn lock_init(&mut self) {
        // SAFETY: see the impl; the encoder outlives the value, which unlock_init() drops.
        self.init =
            NonNull::new(self.encoder).map(|encoder| unsafe { EncoderInitLock::lock(encoder) });
    }
    fn has_media(&mut self) -> bool {
        !self.media_owner().media().is_null()
    }
    fn log_no_media(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_initialize_entry_log_no_media(self.encoder) }
    }
    fn active(&mut self) -> bool {
        self.state().active()
    }
    fn initialized(&mut self) -> bool {
        self.state().initialized()
    }
    fn shutdown(&mut self) {
        // SAFETY: see the impl; the shutdown takes the recursive init
        // mutex again, as in C.
        unsafe { obs_encoder_initialize_entry_shutdown(self.encoder) }
    }
    fn gpu_rescale(&mut self) {
        // SAFETY: see the impl; has_media() found the media.
        unsafe { obs_encoder_initialize_entry_gpu_rescale(self.encoder) }
    }
    fn has_create(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_encoder_initialize_entry_has_create(self.encoder) }
    }
    fn set_reroute(&mut self, allowed: bool) {
        // SAFETY: writes this thread's flag.
        unsafe { obs_encoder_initialize_entry_set_reroute(allowed) }
    }
    fn restore_info(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_initialize_entry_restore_info(self.encoder) }
    }
    fn plugin_create(&mut self) {
        // SAFETY: see the impl; has_create() found the create.
        unsafe { obs_encoder_initialize_entry_plugin_create(self.encoder) }
    }
    fn has_data(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_encoder_initialize_entry_has_data(self.encoder) }
    }
    fn info_type(&mut self) -> i32 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_initialize_entry_type(self.encoder) }
    }
    fn has_encode(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_encoder_initialize_entry_has_encode(self.encoder) }
    }
    fn gpu_encode_available(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_encoder_initialize_entry_gpu_encode_available(self.encoder) }
    }
    fn format_name(&mut self) -> *const c_char {
        // SAFETY: see the impl; the name is a static string.
        unsafe { obs_encoder_initialize_entry_format_name(self.media_owner().media()) }
    }
    fn log_texture_only(&mut self, format: *const c_char) {
        // SAFETY: see the impl; format is the static name format_name()
        // gave.
        unsafe { obs_encoder_initialize_entry_log_texture_only(self.encoder, format) }
    }
    fn texture_only_error(&mut self, format: *const c_char) {
        // SAFETY: as in log_texture_only().
        unsafe { obs_encoder_initialize_entry_texture_only_error(self.encoder, format) }
    }
    fn orig_type(&mut self) -> i32 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_initialize_entry_orig_type(self.encoder) }
    }
    fn init_audio(&mut self) {
        // SAFETY: see the impl; the plugin's data is set.
        unsafe { obs_encoder_initialize_entry_init_audio(self.encoder) }
    }
    fn set_initialized(&mut self) {
        self.state().set_initialized(true);
    }
    fn unlock_init(&mut self) {
        self.init = None;
    }
}

/// `bool obs_encoder_initialize(obs_encoder_t *encoder)`.
///
/// # Safety
/// The encoder is NULL or live, as the C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_initialize(encoder: *mut c_void) -> bool {
    if encoder.is_null() {
        return false;
    }
    initialize(&mut Live {
        encoder,
        init: None,
    })
}
