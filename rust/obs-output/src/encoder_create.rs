//! `obs_video_encoder_create()` and `obs_audio_encoder_create()`
//! (`libobs/obs-encoder-create.c.h`, #6612), with the private engine
//! `create_encoder()` they share.
//!
//! A NULL id or name returns NULL before anything else. The type is looked
//! up next; a registered type of the other kind (an audio id passed to the
//! video constructor, or the reverse) returns NULL before anything is
//! allocated. The new encoder stores the mixer index the caller gave (0 for
//! video). An unknown id logs `Encoder ID '<id>' not found` and keeps an
//! owned copy of the id with the requested type, as both its current and
//! its original info; a registered type's info becomes both.
//!
//! Then the shared init (`init_encoder()`, already Rust, #6052); its failure
//! logs `creating encoder '<name>' (<id>) failed`, destroys the encoder and
//! returns NULL. A registered type's module becomes the owner (#5879). The
//! encoder takes the next profiler serial (#6046), its control block points
//! at it and it goes to the head of the core encoder list. A video encoder's
//! frame rate divisor becomes 1. Every encoder returned logs its `created`
//! debug line, and a registered type with `OBS_ENCODER_CAP_DEPRECATED` then
//! logs the deprecation warning.
//!
//! Every read and write goes through [`Create`], in the original's order,
//! so the private layout, the list, the logs and the plugin data stay in C.

/// `OBS_ENCODER_AUDIO` (`enum obs_encoder_type`).
pub const OBS_ENCODER_AUDIO: i32 = crate::encoder_size::OBS_ENCODER_AUDIO;
/// `OBS_ENCODER_VIDEO` (`enum obs_encoder_type`).
pub const OBS_ENCODER_VIDEO: i32 = crate::encoder_size::OBS_ENCODER_VIDEO;
/// `OBS_ENCODER_CAP_DEPRECATED`.
pub const OBS_ENCODER_CAP_DEPRECATED: u32 = 1 << 0;

/// The constructor the caller used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `obs_video_encoder_create()`: mixer index 0.
    Video,
    /// `obs_audio_encoder_create()`, with its mixer index.
    Audio(usize),
}

impl Kind {
    /// The `enum obs_encoder_type` the constructor asks for.
    #[must_use]
    pub const fn encoder_type(self) -> i32 {
        match self {
            Self::Video => OBS_ENCODER_VIDEO,
            Self::Audio(_) => OBS_ENCODER_AUDIO,
        }
    }

    /// The mixer index `create_encoder()` stores.
    #[must_use]
    pub const fn mixer_idx(self) -> usize {
        match self {
            Self::Video => 0,
            Self::Audio(mixer_idx) => mixer_idx,
        }
    }
}

/// One `create_encoder(id, type, name, settings, mixer_idx, hotkey_data)`
/// call, as the engine sees it.
pub trait Create {
    /// `ei = find_encoder(id)`, kept for the later steps; true when the
    /// type is registered.
    fn find_info(&mut self) -> bool;
    /// `ei->type` (only for a registered type).
    fn info_type(&mut self) -> i32;
    /// `bzalloc(sizeof(struct obs_encoder))`, then `encoder->mixer_idx =
    /// mixer_idx`.
    fn alloc(&mut self, mixer_idx: usize);
    /// `blog(LOG_ERROR, "Encoder ID '%s' not found", id)`.
    fn log_not_found(&mut self);
    /// `encoder->info.id = bstrdup(id)`, `encoder->info.type =
    /// encoder_type`, `encoder->owns_info_id = true`, `encoder->orig_info =
    /// encoder->info`.
    fn own_id(&mut self, encoder_type: i32);
    /// `encoder->info = *ei`, `encoder->orig_info = *ei`.
    fn copy_info(&mut self);
    /// `init_encoder(encoder, name, settings, hotkey_data)`.
    fn init(&mut self) -> bool;
    /// `blog(LOG_ERROR, "creating encoder '%s' (%s) failed", name, id)`.
    fn log_create_failed(&mut self);
    /// `obs_encoder_destroy(encoder)`: the failure path.
    fn destroy(&mut self);
    /// `encoder->context.owner = obs_encoder_get_module(ei->id)`.
    fn set_owner(&mut self);
    /// `encoder->profiler_serial` = the next encoder serial.
    fn assign_serial(&mut self);
    /// `obs_context_init_control(&encoder->context, encoder,
    /// obs_encoder_destroy)`.
    fn init_control(&mut self);
    /// `obs_context_data_insert()` at the head of the core encoder list.
    fn insert(&mut self);
    /// `encoder->frame_rate_divisor = 1`.
    fn set_frame_rate_divisor(&mut self);
    /// `blog(LOG_DEBUG, "encoder '%s' (%s) created", name, id)`.
    fn log_created(&mut self);
    /// `ei->caps` (only for a registered type).
    fn info_caps(&mut self) -> u32;
    /// `blog(LOG_WARNING, "Encoder ID '%s' is deprecated and may be removed
    /// in a future version.", id)`.
    fn log_deprecated(&mut self);
}

/// The constructors' admission: both the id and the name are set.
#[must_use]
pub const fn admitted(has_id: bool, has_name: bool) -> bool {
    has_id && has_name
}

/// `create_encoder()`: true when the new encoder is returned, false when
/// NULL is (a registered type of the other kind, or a failed init).
pub fn create<C: Create>(encoder: &mut C, kind: Kind) -> bool {
    let encoder_type = kind.encoder_type();
    let registered = encoder.find_info();
    if registered && encoder.info_type() != encoder_type {
        return false;
    }

    encoder.alloc(kind.mixer_idx());

    if registered {
        encoder.copy_info();
    } else {
        encoder.log_not_found();
        encoder.own_id(encoder_type);
    }

    if !encoder.init() {
        encoder.log_create_failed();
        encoder.destroy();
        return false;
    }

    if registered {
        encoder.set_owner();
    }

    encoder.assign_serial();
    encoder.init_control();
    encoder.insert();

    if encoder_type == OBS_ENCODER_VIDEO {
        encoder.set_frame_rate_divisor();
    }

    encoder.log_created();

    if registered && encoder.info_caps() & OBS_ENCODER_CAP_DEPRECATED != 0 {
        encoder.log_deprecated();
    }
    true
}
