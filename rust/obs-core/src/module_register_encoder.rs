//! Safe Rust core for `obs_register_encoder_s` (`libobs/obs-module-register-encoder.c.h`,
//! #6331).
//!
//! Registering an encoder type, in the C's order: an id already registered is
//! refused first; then the type rules of [`crate::module_type_rules::encoder_check`]
//! over the callbacks and capabilities that lie wholly within the caller's
//! size; then the size gate of [`crate::module_register_copy::gate`]. A
//! refused type has its type data freed, except a registration from outside
//! `obs_module_load` (size 0), which returns at once, as the C does. An
//! accepted type is copied onto `obs->encoder_types`, and its id is added to
//! the loading module's encoder list when a module is loading.
//!
//! The caller's `struct obs_encoder_info`, `find_encoder()`, the type list,
//! the loading module and the `free_type_data` call stay behind thin C
//! adapters in `libobs/obs-module-register-encoder-fields.c.h`; Rust mirrors
//! no C struct layout.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

use crate::module_register_copy::Gate;
use crate::module_type_rules::{Broken, Callbacks};

/// A callback the type rules found missing, named in the log line
/// `Required value '<field>' for '<id>' not found.  obs_register_encoder failed.`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Required {
    GetName,
    Create,
    Destroy,
    Encode,
    GetFrameSize,
}

/// Why a registration was refused: each is one log line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// `Encoder id '%s' already exists!  Duplicate library?` (warning).
    Duplicate,
    /// `Texture encoders cannot self-scale. Encoder id '%s' not registered.`
    /// (warning).
    TextureScaling,
    /// `Required value '<field>' for '%s' not found.  obs_register_encoder
    /// failed.` (error).
    Required(Required),
    /// `Neither 'encode_texture' nor 'encode_texture2' for '%s' found.
    /// obs_register_encoder failed.` (error).
    NoEncodeTexture,
    /// `Tried to register obs_encoder_info outside of obs_module_load`
    /// (error).
    OutsideLoad,
    /// `Tried to register obs_encoder_info with size %llu which is more than
    /// libobs currently supports (%llu)` (error).
    TooLarge,
}

/// The encoder rule an [`encoder_check`](crate::module_type_rules::encoder_check)
/// result breaks, as its log line. Output and service rules never come from
/// the encoder check; they map to nothing.
pub const fn refusal(broken: Broken) -> Option<Refusal> {
    match broken {
        Broken::TextureScaling => Some(Refusal::TextureScaling),
        Broken::NoGetName => Some(Refusal::Required(Required::GetName)),
        Broken::NoCreate => Some(Refusal::Required(Required::Create)),
        Broken::NoDestroy => Some(Refusal::Required(Required::Destroy)),
        Broken::NoEncodeTexture => Some(Refusal::NoEncodeTexture),
        Broken::NoEncode => Some(Refusal::Required(Required::Encode)),
        Broken::NoGetFrameSize => Some(Refusal::Required(Required::GetFrameSize)),
        Broken::NoStart
        | Broken::NoStop
        | Broken::NoProtocols
        | Broken::NoEncodedPacket
        | Broken::NoRawVideo
        | Broken::NoRawAudio
        | Broken::NoRawAudio2
        | Broken::NoGetProtocol => None,
    }
}

/// The reads and writes `obs_register_encoder_s` makes, for one caller's
/// structure and size.
pub trait Registrar {
    /// `find_encoder(info->id) != NULL`.
    fn exists(&mut self) -> bool;
    /// The callbacks `HAS_VAL()` finds set and whole within the size.
    fn callbacks(&mut self) -> Callbacks;
    /// `info->type`.
    fn encoder_type(&mut self) -> u32;
    /// `info->caps` when it lies wholly within the size, else 0.
    fn caps(&mut self) -> u32;
    /// `obs_module_register_copy_gate(size, sizeof(struct obs_encoder_info))`.
    fn gate(&mut self) -> Gate;
    /// The refusal's log line.
    fn log(&mut self, refusal: Refusal);
    /// Copy the whole fields onto a zeroed structure and append it to
    /// `obs->encoder_types`.
    fn push(&mut self);
    /// `loadingModule != NULL`.
    fn loading(&mut self) -> bool;
    /// Append `bstrdup(info->id)` to `loadingModule->encoders`.
    fn record(&mut self);
    /// `HANDLE_ERROR()`: free the caller's type data when `type_data` and
    /// `free_type_data` lie wholly within the size and are both set.
    fn free_type_data(&mut self);
}

/// `obs_register_encoder_s(info, size)`, in the C's order.
#[allow(clippy::todo, unreachable_code)]
pub fn register_encoder<R: Registrar>(registrar: &mut R) {
    todo!("#6331 GREEN");
    if registrar.exists() {
        refuse(registrar, Refusal::Duplicate);
        return;
    }

    let callbacks = registrar.callbacks();
    let encoder_type = registrar.encoder_type();
    let caps = registrar.caps();
    if let Err(broken) = crate::module_type_rules::encoder_check(encoder_type, caps, callbacks) {
        if let Some(refusal) = refusal(broken) {
            registrar.log(refusal);
        }
        registrar.free_type_data();
        return;
    }

    match registrar.gate() {
        Gate::OutsideLoad => {
            registrar.log(Refusal::OutsideLoad);
            return;
        }
        Gate::TooLarge => {
            refuse(registrar, Refusal::TooLarge);
            return;
        }
        Gate::Copy => {}
    }

    registrar.push();
    if registrar.loading() {
        registrar.record();
    }
}

/// Log the refusal, then free the caller's type data (`goto error`).
fn refuse<R: Registrar>(registrar: &mut R, refusal: Refusal) {
    registrar.log(refusal);
    registrar.free_type_data();
}
