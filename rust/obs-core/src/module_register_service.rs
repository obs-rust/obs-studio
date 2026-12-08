//! Safe Rust core for `obs_register_service_s` (`libobs/obs-module-register-service.c.h`,
//! #6335).
//!
//! Registering a service type, in the C's order: an id already registered is
//! refused first; then the type rules of [`crate::module_type_rules::service_check`]
//! over the callbacks that lie wholly within the caller's size; then the size
//! gate of [`crate::module_register_copy::gate`]. A refused type has its type
//! data freed, except a registration from outside `obs_module_load` (size 0),
//! which returns at once, as the C does. An accepted type is copied onto
//! `obs->service_types`, and its id is added to the loading module's service
//! list when a module is loading.
//!
//! The caller's `struct obs_service_info`, `find_service()`, the type list,
//! the loading module and the `free_type_data` call stay behind thin C
//! adapters in `libobs/obs-module-register-service-fields.c.h`; Rust mirrors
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
/// `Required value '<field>' for '<id>' not found.  obs_register_service failed.`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Required {
    GetName,
    Create,
    Destroy,
    GetProtocol,
}

/// Why a registration was refused: each is one log line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// `Service id '%s' already exists!  Duplicate library?` (warning).
    Duplicate,
    /// `Required value '<field>' for '%s' not found.  obs_register_service
    /// failed.` (error).
    Required(Required),
    /// `Tried to register obs_service_info outside of obs_module_load`
    /// (error).
    OutsideLoad,
    /// `Tried to register obs_service_info with size %llu which is more than
    /// libobs currently supports (%llu)` (error).
    TooLarge,
}

/// The service rule a [`service_check`](crate::module_type_rules::service_check)
/// result breaks, as its log line. Output and encoder rules never come from
/// the service check; they map to nothing, as the C's `default:` logs
/// nothing.
pub const fn refusal(broken: Broken) -> Option<Refusal> {
    match broken {
        Broken::NoGetName => Some(Refusal::Required(Required::GetName)),
        Broken::NoCreate => Some(Refusal::Required(Required::Create)),
        Broken::NoDestroy => Some(Refusal::Required(Required::Destroy)),
        Broken::NoGetProtocol => Some(Refusal::Required(Required::GetProtocol)),
        Broken::TextureScaling
        | Broken::NoEncodeTexture
        | Broken::NoEncode
        | Broken::NoGetFrameSize
        | Broken::NoStart
        | Broken::NoStop
        | Broken::NoProtocols
        | Broken::NoEncodedPacket
        | Broken::NoRawVideo
        | Broken::NoRawAudio
        | Broken::NoRawAudio2 => None,
    }
}

/// The reads and writes `obs_register_service_s` makes, for one caller's
/// structure and size.
pub trait Registrar {
    /// `find_service(info->id) != NULL`.
    fn exists(&mut self) -> bool;
    /// The callbacks `HAS_VAL()` finds set and whole within the size.
    fn callbacks(&mut self) -> Callbacks;
    /// `obs_module_register_copy_gate(size, sizeof(struct obs_service_info))`.
    fn gate(&mut self) -> Gate;
    /// The refusal's log line.
    fn log(&mut self, refusal: Refusal);
    /// Copy the whole fields onto a zeroed structure and append it to
    /// `obs->service_types`.
    fn push(&mut self);
    /// `loadingModule != NULL`.
    fn loading(&mut self) -> bool;
    /// Append `bstrdup(info->id)` to `loadingModule->services`.
    fn record(&mut self);
    /// `HANDLE_ERROR()`: free the caller's type data when `type_data` and
    /// `free_type_data` lie wholly within the size and are both set.
    fn free_type_data(&mut self);
}

/// `obs_register_service_s(info, size)`, in the C's order.
#[allow(clippy::todo, unreachable_code)]
pub fn register_service<R: Registrar>(registrar: &mut R) {
    todo!("#6335 GREEN");
    if registrar.exists() {
        refuse(registrar, Refusal::Duplicate);
        return;
    }

    let callbacks = registrar.callbacks();
    if let Err(broken) = crate::module_type_rules::service_check(callbacks) {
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
