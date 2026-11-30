//! Safe core of `libobs/obs-source-create-internal.c.h`:
//! `obs_source_create_internal()`, the creation every public source
//! constructor runs (`obs_source_create()`, `obs_source_create_private()`,
//! `obs_source_create_canvas()`, `obs_source_create_private_with_canvas()`
//! and `obs_source_create_set_last_ver()`). It is static; the C reaches the
//! port through the hidden wrapper `obs_source_create_internal_entry()`.
//!
//! [`create`], in the C's order:
//!
//! - the source is allocated zeroed and its type looked up by id; an
//!   unknown id logs `Source ID '%s' not found` and gives the source its own
//!   copies of the id and of the unversioned id (`owns_info_id`); a known one
//!   copies the registered type info, and a filter type is always private;
//! - the four audio hotkey ids are set invalid and `last_obs_ver` stored;
//! - `obs_source_init_context()` failing goes to the failure path;
//! - a known type sets `context.owner` from the module of its unversioned
//!   id, then runs `get_defaults` and `get_defaults2` on the settings;
//! - `obs_source_create_internal_init()` failing goes to the failure path;
//! - a type that requires a canvas (`OBS_SOURCE_REQUIRES_CANVAS`), created
//!   without one, logs a warning and uses the main canvas;
//! - a public source gets its audio hotkeys;
//! - `flags` takes `default_flags` and `enabled` is set before the type's
//!   `create`, whose result is `context.data`; no data from a type with a
//!   `create` (or an unknown type) logs `Failed to create source '%s'!`, and
//!   the source is kept either way; the creation is logged at debug level;
//! - `flags` goes back to `default_flags` only when `create` changed it, and
//!   `audio_is_duplicated` is cleared;
//! - `obs_source_create_internal_finalize()`, then, for a public source,
//!   `source_create_canvas` on its canvas and `source_create` when it has
//!   no canvas or the main one (read again);
//! - the failure path logs `obs_source_create failed` and destroys the
//!   source; the creation then returns NULL.
//!
//! Every allocation, read, store, log line and call stays C, reached
//! through [`SourceCreateInternal`] one access at a time.
//!
//! No intentional differences from C.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

/// `OBS_SOURCE_TYPE_FILTER`.
pub const OBS_SOURCE_TYPE_FILTER: u32 = 1;
/// `OBS_SOURCE_REQUIRES_CANVAS`.
pub const OBS_SOURCE_REQUIRES_CANVAS: u32 = 1 << 17;

/// What `obs_source_create_internal(id, name, uuid, settings, hotkey_data,
/// private, last_obs_ver, canvas)` allocates, reads, stores, logs and
/// calls, in the order it does it. The host keeps the new source, the
/// registered type info it found and the caller's arguments; `info` below
/// is that registered info, `source->info` the source's own copy.
pub trait SourceCreateInternal {
    /// A canvas pointer, compared by address.
    type Canvas: Copy + PartialEq;

    /// `source = bzalloc(sizeof(struct obs_source))`.
    fn alloc(&mut self);
    /// `info = get_source_info(id)`; whether it found one.
    fn find_info(&mut self) -> bool;
    /// `blog(LOG_ERROR, "Source ID '%s' not found", id)`.
    fn log_not_found(&mut self);
    /// `source->info.id = bstrdup(id)`.
    fn set_unknown_id(&mut self);
    /// `source->owns_info_id = true`.
    fn set_owns_info_id(&mut self);
    /// `source->info.unversioned_id = bstrdup(source->info.id)`.
    fn set_unknown_unversioned_id(&mut self);
    /// `source->info = *info`.
    fn copy_info(&mut self);
    /// `info->type`, read now.
    fn info_type(&mut self) -> u32;
    /// `source->mute_unmute_key = OBS_INVALID_HOTKEY_PAIR_ID`.
    fn set_mute_unmute_key(&mut self);
    /// `source->monitor_on_off_key = OBS_INVALID_HOTKEY_PAIR_ID`.
    fn set_monitor_on_off_key(&mut self);
    /// `source->push_to_mute_key = OBS_INVALID_HOTKEY_ID`.
    fn set_push_to_mute_key(&mut self);
    /// `source->push_to_talk_key = OBS_INVALID_HOTKEY_ID`.
    fn set_push_to_talk_key(&mut self);
    /// `source->last_obs_ver = last_obs_ver`.
    fn set_last_obs_ver(&mut self);
    /// `obs_source_init_context(source, settings, name, uuid, hotkey_data,
    /// private)`.
    fn init_context(&mut self, private: bool) -> bool;
    /// `source->context.owner = obs_source_get_module(info->unversioned_id)`.
    fn set_owner(&mut self);
    /// `info->get_defaults != NULL`, read now.
    fn has_get_defaults(&mut self) -> bool;
    /// `info->get_defaults(source->context.settings)`.
    fn get_defaults(&mut self);
    /// `info->get_defaults2 != NULL`, read now.
    fn has_get_defaults2(&mut self) -> bool;
    /// `info->get_defaults2(info->type_data, source->context.settings)`.
    fn get_defaults2(&mut self);
    /// `obs_source_create_internal_init(source)`.
    fn init(&mut self) -> bool;
    /// `source->info.output_flags`, read now.
    fn output_flags(&mut self) -> u32;
    /// `blog(LOG_WARNING, "Attempted to add Scene without specifying a
    /// canvas! Using default canvas instead.")`.
    fn log_no_canvas(&mut self);
    /// `obs->data.main_canvas`, read now.
    fn main_canvas(&mut self) -> Option<Self::Canvas>;
    /// `obs_source_init_audio_hotkeys(source)`.
    fn init_audio_hotkeys(&mut self);
    /// `source->flags = source->default_flags`.
    fn set_flags_to_default(&mut self);
    /// `source->enabled = true`.
    fn set_enabled(&mut self);
    /// `info->create != NULL`, read now.
    fn has_create(&mut self) -> bool;
    /// `source->context.data = info->create(source->context.settings,
    /// source)`.
    fn call_create(&mut self);
    /// `source->context.data != NULL`, read now.
    fn has_data(&mut self) -> bool;
    /// `blog(LOG_ERROR, "Failed to create source '%s'!", name)`.
    fn log_create_failed(&mut self);
    /// `blog(LOG_DEBUG, "%ssource '%s' (%s) created", private ? "private " :
    /// "", name, id)`.
    fn log_created(&mut self, private: bool);
    /// `source->flags != source->default_flags`, read now.
    fn flags_changed(&mut self) -> bool;
    /// `source->audio_is_duplicated = false`.
    fn clear_audio_is_duplicated(&mut self);
    /// `obs_source_create_internal_finalize(source, canvas)`.
    fn finalize(&mut self, canvas: Option<Self::Canvas>);
    /// `obs_source_dosignal_canvas(source, canvas, "source_create_canvas",
    /// NULL)`.
    fn signal_create_canvas(&mut self, canvas: Self::Canvas);
    /// `obs_source_dosignal(source, "source_create", NULL)`.
    fn signal_create(&mut self);
    /// `blog(LOG_ERROR, "obs_source_create failed")`.
    fn log_failed(&mut self);
    /// `obs_source_destroy(source)`.
    fn destroy(&mut self);
}

/// `requires_canvas(source)`: the flags read now.
fn requires_canvas<H: SourceCreateInternal>(host: &mut H) -> bool {
    host.output_flags() & OBS_SOURCE_REQUIRES_CANVAS != 0
}

/// `obs_source_create_internal(...)` with the caller's `private` and
/// `canvas`: true when it returns the source, false when it destroyed it
/// and returns NULL.
pub fn create<H: SourceCreateInternal>(
    host: &mut H,
    mut private: bool,
    mut canvas: Option<H::Canvas>,
) -> bool {
    host.alloc();

    let known = host.find_info();
    if !known {
        host.log_not_found();

        host.set_unknown_id();
        host.set_owns_info_id();
        host.set_unknown_unversioned_id();
    } else {
        host.copy_info();

        // Always mark filters as private so they aren't found by source
        // enum/search functions.
        if host.info_type() == OBS_SOURCE_TYPE_FILTER {
            private = true;
        }
    }

    host.set_mute_unmute_key();
    host.set_monitor_on_off_key();
    host.set_push_to_mute_key();
    host.set_push_to_talk_key();
    host.set_last_obs_ver();

    if !host.init_context(private) {
        return fail(host);
    }

    if known {
        host.set_owner();
    }

    if known {
        if host.has_get_defaults() {
            host.get_defaults();
        }
        if host.has_get_defaults2() {
            host.get_defaults2();
        }
    }

    if !host.init() {
        return fail(host);
    }

    // Scenes need canvases: fall back to the main canvas if none is given.
    if requires_canvas(host) && canvas.is_none() {
        host.log_no_canvas();
        canvas = host.main_canvas();
    }

    if !private {
        host.init_audio_hotkeys();
    }

    host.set_flags_to_default();
    host.set_enabled();

    // The source is kept even if creation fails, so that the user's data
    // is not lost.
    if known && host.has_create() {
        host.call_create();
    }
    if (!known || host.has_create()) && !host.has_data() {
        host.log_create_failed();
    }

    host.log_created(private);

    if host.flags_changed() {
        host.set_flags_to_default();
    }

    host.clear_audio_is_duplicated();

    host.finalize(canvas);
    if !private {
        if let Some(canvas) = canvas {
            host.signal_create_canvas(canvas);
        }
        if canvas.is_none() || canvas == host.main_canvas() {
            host.signal_create();
        }
    }

    true
}

/// The C's `fail:` label.
fn fail<H: SourceCreateInternal>(host: &mut H) -> bool {
    host.log_failed();
    host.destroy();
    false
}
