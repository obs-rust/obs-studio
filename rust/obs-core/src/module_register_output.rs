//! Safe Rust core for `obs_register_output_s` (`libobs/obs-module-register-output.c.h`,
//! #6339).
//!
//! Registering an output type, in the C's order: an id already registered is
//! refused first; then the type rules of [`crate::module_type_rules::output_check`]
//! over the caller's flags and the callbacks that lie wholly within the
//! caller's size; then the size gate of [`crate::module_register_copy::gate`].
//! A refused type has its type data freed, except a registration from outside
//! `obs_module_load` (size 0), which returns at once, as the C does. An
//! accepted type is copied onto `obs->output_types`; a service output
//! (`OBS_OUTPUT_SERVICE`) then adds each of its `;`-separated protocols that
//! is not empty and not yet registered to the protocol list; last, its id is
//! added to the loading module's output list when a module is loading.
//!
//! The caller's `struct obs_output_info`, `find_output()`, the type list,
//! the protocol list, the loading module and the `free_type_data` call stay
//! behind thin C adapters in `libobs/obs-module-register-output-fields.c.h`;
//! Rust mirrors no C struct layout.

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
use crate::module_type_rules::{Broken, Callbacks, OUTPUT_SERVICE};

/// A callback the type rules found missing, named in the log line
/// `Required value '<field>' for '<id>' not found.  obs_register_output failed.`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Required {
    GetName,
    Create,
    Destroy,
    Start,
    Stop,
    Protocols,
    EncodedPacket,
    RawVideo,
    RawAudio,
    RawAudio2,
}

/// Why a registration was refused: each is one log line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// `Output id '%s' already exists!  Duplicate library?` (warning).
    Duplicate,
    /// `Required value '<field>' for '%s' not found.  obs_register_output
    /// failed.` (error).
    Required(Required),
    /// `Tried to register obs_output_info outside of obs_module_load`
    /// (error).
    OutsideLoad,
    /// `Tried to register obs_output_info with size %llu which is more than
    /// libobs currently supports (%llu)` (error).
    TooLarge,
}

/// The output rule an [`output_check`](crate::module_type_rules::output_check)
/// result breaks, as its log line. Encoder and service rules never come from
/// the output check; they map to nothing, as the C's `default:` logs
/// nothing.
pub const fn refusal(broken: Broken) -> Option<Refusal> {
    match broken {
        Broken::NoGetName => Some(Refusal::Required(Required::GetName)),
        Broken::NoCreate => Some(Refusal::Required(Required::Create)),
        Broken::NoDestroy => Some(Refusal::Required(Required::Destroy)),
        Broken::NoStart => Some(Refusal::Required(Required::Start)),
        Broken::NoStop => Some(Refusal::Required(Required::Stop)),
        Broken::NoProtocols => Some(Refusal::Required(Required::Protocols)),
        Broken::NoEncodedPacket => Some(Refusal::Required(Required::EncodedPacket)),
        Broken::NoRawVideo => Some(Refusal::Required(Required::RawVideo)),
        Broken::NoRawAudio => Some(Refusal::Required(Required::RawAudio)),
        Broken::NoRawAudio2 => Some(Refusal::Required(Required::RawAudio2)),
        Broken::TextureScaling
        | Broken::NoEncodeTexture
        | Broken::NoEncode
        | Broken::NoGetFrameSize
        | Broken::NoGetProtocol => None,
    }
}

/// The protocols of a service output, as `strlist_split(protocols, ';',
/// false)` gives them: the `;`-separated segments, empty ones left out.
pub fn split_protocols(protocols: &[u8]) -> impl Iterator<Item = &[u8]> {
    protocols
        .split(|byte| *byte == b';')
        .filter(|protocol| !protocol.is_empty())
}

/// The reads and writes `obs_register_output_s` makes, for one caller's
/// structure and size.
pub trait Registrar {
    /// `find_output(info->id) != NULL`.
    fn exists(&mut self) -> bool;
    /// The callbacks `HAS_VAL()` finds set and whole within the size.
    fn callbacks(&mut self) -> Callbacks;
    /// `info->flags`.
    fn flags(&mut self) -> u32;
    /// `obs_module_register_copy_gate(size, sizeof(struct obs_output_info))`.
    fn gate(&mut self) -> Gate;
    /// The refusal's log line.
    fn log(&mut self, refusal: Refusal);
    /// Copy the whole fields onto a zeroed structure and append it to
    /// `obs->output_types`.
    fn push(&mut self);
    /// The bytes of `info->protocols` (read only for a service output,
    /// whose rules require them).
    fn protocols(&mut self) -> Vec<u8>;
    /// `obs_module_type_rules_protocol_listed(protocol,
    /// obs->data.protocols.array, obs->data.protocols.num)`.
    fn protocol_listed(&mut self, protocol: &[u8]) -> bool;
    /// Append `bstrdup(protocol)` to `obs->data.protocols`.
    fn add_protocol(&mut self, protocol: &[u8]);
    /// `loadingModule != NULL`.
    fn loading(&mut self) -> bool;
    /// Append `bstrdup(info->id)` to `loadingModule->outputs`.
    fn record(&mut self);
    /// `HANDLE_ERROR()`: free the caller's type data when `type_data` and
    /// `free_type_data` lie wholly within the size and are both set.
    fn free_type_data(&mut self);
}

/// `obs_register_output_s(info, size)`, in the C's order.
pub fn register_output<R: Registrar>(registrar: &mut R) {
    if registrar.exists() {
        refuse(registrar, Refusal::Duplicate);
        return;
    }

    let callbacks = registrar.callbacks();
    let flags = registrar.flags();
    if let Err(broken) = crate::module_type_rules::output_check(flags, callbacks) {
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

    if flags & OUTPUT_SERVICE != 0 {
        let protocols = registrar.protocols();
        for protocol in split_protocols(&protocols) {
            if !registrar.protocol_listed(protocol) {
                registrar.add_protocol(protocol);
            }
        }
    }

    if registrar.loading() {
        registrar.record();
    }
}

/// Log the refusal, then free the caller's type data (`goto error`).
fn refuse<R: Registrar>(registrar: &mut R, refusal: Refusal) {
    registrar.log(refusal);
    registrar.free_type_data();
}
