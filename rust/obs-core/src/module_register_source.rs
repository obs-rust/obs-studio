//! Safe Rust core for `obs_register_source_s` (`libobs/obs-module-register-source.c.h`,
//! #6343).
//!
//! Registering a source type, in the C's order: a type that is not a source
//! type is refused first ([`crate::module_source_rules::list_of`]); then an
//! (id, version) already registered, the version being the caller's only
//! when it lies wholly within the caller's size; then a size above the one
//! libobs knows ([`crate::module_source_rules::size_supported`]). The
//! caller's structure is then copied (whole fields only): a transition's
//! `get_width` and `get_height` are warned about
//! ([`crate::module_register_copy::ignores_size`]), the copy's flags are
//! normalized ([`crate::module_source_rules::output_flags`]), and the rules
//! of [`crate::module_source_rules::check`] run over the caller's type and
//! flags, the normalized flags and the callbacks that lie wholly within the
//! size. Every refusal logs one line and frees the caller's type data. An
//! accepted type gets its versioned id
//! ([`crate::module_source_rules::versioned_id`]) and is appended to its
//! list (input, filter or transition; none for a scene) and to the list of
//! every source type; last, its id is added to the loading module's source
//! list when a module is loading.
//!
//! The caller's `struct obs_source_info`, `get_source_info2()`, the type
//! lists, the loading module and the `free_type_data` call stay behind thin
//! C adapters in `libobs/obs-module-register-source-fields.c.h`; Rust
//! mirrors no C struct layout.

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

use crate::module_register_copy::ignores_size;
use crate::module_source_rules::{
    Broken, Callbacks, List, check, list_of, output_flags, size_supported, versioned_id,
};

/// One log line of a registration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Log {
    /// `Tried to register unknown source type: %u` (warning), with the
    /// caller's type.
    UnknownType(u32),
    /// `Source '%s' already exists!  Duplicate library?` (warning).
    Duplicate,
    /// `Tried to register obs_source_info with size %llu which is more than
    /// libobs currently supports (%llu)` (warning).
    TooLarge,
    /// `get_width ignored registering transition '%s'` (warning), with the
    /// copy's id.
    IgnoredWidth,
    /// `get_height ignored registering transition '%s'` (warning), with the
    /// copy's id.
    IgnoredHeight,
    /// A rule of [`check`] the source breaks: the composite rules warn, the
    /// required callbacks are errors.
    Broken(Broken),
}

/// The fields of the copy the registration reads: the caller's fields that
/// lie wholly within the size, zero otherwise.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Copied {
    /// `data.type`.
    pub source_type: u32,
    /// `data.output_flags`.
    pub flags: u32,
    /// `data.get_width != NULL`.
    pub get_width: bool,
    /// `data.get_height != NULL`.
    pub get_height: bool,
    /// `data.version`.
    pub version: u32,
}

/// The reads and writes `obs_register_source_s` makes, for one caller's
/// structure and size.
pub trait Registrar {
    /// `info->type`, read whatever the size.
    fn source_type(&mut self) -> u32;
    /// `info->output_flags`, read whatever the size.
    fn info_flags(&mut self) -> u32;
    /// `HAS_VAL(version) ? info->version : 0`.
    fn version(&mut self) -> u32;
    /// `get_source_info2(info->id, version) != NULL`.
    fn exists(&mut self, version: u32) -> bool;
    /// The caller's size and `sizeof(struct obs_source_info)`.
    fn sizes(&mut self) -> (usize, usize);
    /// The copy's fields; read only once the size is supported.
    fn copied(&mut self) -> Copied;
    /// The copy's id (`data.id`), `None` for NULL.
    fn copied_id(&mut self) -> Option<Vec<u8>>;
    /// The callbacks `HAS_VAL()` finds set and whole within the size.
    fn callbacks(&mut self) -> Callbacks;
    /// The log line.
    fn log(&mut self, log: Log);
    /// Copy the whole fields onto a zeroed structure, set its flags, its
    /// `unversioned_id` (the copy's id) and its id (a copy of `id`), and
    /// append it to `list`'s type list, then to `obs->source_types`.
    fn push(&mut self, list: List, flags: u32, id: Option<&[u8]>);
    /// `loadingModule != NULL`.
    fn loading(&mut self) -> bool;
    /// Append `bstrdup(info->id)` to `loadingModule->sources`.
    fn record(&mut self);
    /// `HANDLE_ERROR()`: free the caller's type data when `type_data` and
    /// `free_type_data` lie wholly within the size and are both set.
    fn free_type_data(&mut self);
}

/// `obs_register_source_s(info, size)`, in the C's order.
pub fn register_source<R: Registrar>(registrar: &mut R) {
    let source_type = registrar.source_type();
    let list = list_of(source_type);
    if list == List::Unknown {
        refuse(registrar, Log::UnknownType(source_type));
        return;
    }

    let version = registrar.version();
    if registrar.exists(version) {
        refuse(registrar, Log::Duplicate);
        return;
    }

    let (size, supported) = registrar.sizes();
    if !size_supported(size, supported) {
        refuse(registrar, Log::TooLarge);
        return;
    }

    let copied = registrar.copied();
    if ignores_size(copied.source_type) {
        if copied.get_width {
            registrar.log(Log::IgnoredWidth);
        }
        if copied.get_height {
            registrar.log(Log::IgnoredHeight);
        }
    }

    let flags = output_flags(copied.source_type, copied.flags);
    let callbacks = registrar.callbacks();
    let info_flags = registrar.info_flags();
    if let Err(broken) = check(source_type, info_flags, flags, callbacks) {
        refuse(registrar, Log::Broken(broken));
        return;
    }

    let id = versioned_id(registrar.copied_id().as_deref(), copied.version);
    registrar.push(list, flags, id.as_deref());

    if registrar.loading() {
        registrar.record();
    }
}

/// Log the refusal, then free the caller's type data (`goto error`).
fn refuse<R: Registrar>(registrar: &mut R, log: Log) {
    registrar.log(log);
    registrar.free_type_data();
}
