//! Safe core of `libobs/obs-source-load-entry.c.h`: `obs_load_source()` and
//! `obs_load_private_source()` (#6581), the load of one saved source, its
//! audio and video state and its filters from the `obs_data_t` that
//! `obs_save_source()` wrote.
//!
//! In the original's order: the saved `filters` array, name, uuid, id,
//! versioned id, settings and hotkeys are read, then `prev_ver` (its low 32
//! bits). An empty versioned id falls back to the id. A scene or group
//! finds its canvas by `canvas_uuid`, falling back to a new reference on the
//! main canvas. The source is created with the saved version and privacy;
//! a source that owns its info id gets the saved id as its unversioned id.
//! The canvas reference (none, outside a scene or group) and the hotkeys are
//! released and the output flags read. Then, each default set before its
//! read: volume, balance, sync, mixers, flags (the source's default flags as
//! the default), enabled, muted, push-to-mute and its delay, push-to-talk
//! and its delay, the deinterlace mode and field order, the monitoring
//! migration (mixers set, `monitoring_enabled` stored), monitoring enabled,
//! and the pre-33.0 Monitor Only mute. The old private settings are released
//! and replaced by the saved ones, or a new data when none was saved. Last
//! each saved filter is loaded as a private source, added and released (its
//! item released after it), the array released, then the settings.
//!
//! The value rules are [`crate::source_load`]'s (#2143). The source's
//! layout, the data calls, the canvas lookups and the source setters stay in
//! C, behind [`Host`]; this module decides which reads and calls are made,
//! and in which order.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

use core::ffi::CStr;

/// What the original reads from and calls on a saved source's data and the
/// source it creates.
pub trait Host {
    /// A source, passed by identity.
    type Source: Copy;
    /// An `obs_data_t`, passed by identity (may be NULL).
    type Data: Copy;
    /// An `obs_data_array_t`.
    type Array: Copy;
    /// A canvas reference.
    type Canvas: Copy;
    /// A C string, passed through unchanged.
    type Str: Copy;

    /// `obs_data_get_array(data, name)`: a new reference, or none.
    fn get_array(&mut self, data: Self::Data, name: &'static CStr) -> Option<Self::Array>;
    /// `obs_data_get_string(data, name)`.
    fn get_string(&mut self, data: Self::Data, name: &'static CStr) -> Self::Str;
    /// `obs_data_get_obj(data, name)`: a new reference, or NULL.
    fn get_obj(&mut self, data: Self::Data, name: &'static CStr) -> Self::Data;
    /// `obs_data_get_int(data, name)`.
    fn get_int(&mut self, data: Self::Data, name: &'static CStr) -> i64;
    /// `obs_data_get_double(data, name)`.
    fn get_double(&mut self, data: Self::Data, name: &'static CStr) -> f64;
    /// `obs_data_get_bool(data, name)`.
    fn get_bool(&mut self, data: Self::Data, name: &'static CStr) -> bool;
    /// `obs_data_set_default_double(data, name, value)`.
    fn set_default_double(&mut self, data: Self::Data, name: &'static CStr, value: f64);
    /// `obs_data_set_default_int(data, name, value)`.
    fn set_default_int(&mut self, data: Self::Data, name: &'static CStr, value: i64);
    /// `obs_data_set_default_bool(data, name, value)`.
    fn set_default_bool(&mut self, data: Self::Data, name: &'static CStr, value: bool);
    /// `obs_data_set_bool(data, name, value)`.
    fn set_bool(&mut self, data: Self::Data, name: &'static CStr, value: bool);
    /// `!*text`: the string is empty.
    fn is_empty(&mut self, text: Self::Str) -> bool;
    /// `obs_source_type_is_scene(id)`.
    fn type_is_scene(&mut self, id: Self::Str) -> bool;
    /// `obs_source_type_is_group(id)`.
    fn type_is_group(&mut self, id: Self::Str) -> bool;
    /// `obs_get_canvas_by_uuid(uuid)`: a new reference, or none.
    fn canvas_by_uuid(&mut self, uuid: Self::Str) -> Option<Self::Canvas>;
    /// `obs_canvas_get_ref(obs->data.main_canvas)`: a new reference, or none.
    fn main_canvas_ref(&mut self) -> Option<Self::Canvas>;
    /// `obs_source_create_set_last_ver(canvas, id, name, uuid, settings,
    /// hotkeys, prev_ver, is_private)`.
    #[allow(clippy::too_many_arguments)] // The original's eight.
    fn create(
        &mut self,
        canvas: Option<Self::Canvas>,
        id: Self::Str,
        name: Self::Str,
        uuid: Self::Str,
        settings: Self::Data,
        hotkeys: Self::Data,
        prev_ver: u32,
        is_private: bool,
    ) -> Self::Source;
    /// One read of `source->owns_info_id`.
    fn owns_info_id(&mut self, source: Self::Source) -> bool;
    /// `bfree(source->info.unversioned_id)`, then `source->info.unversioned_id
    /// = bstrdup(id)`.
    fn set_unversioned_id(&mut self, source: Self::Source, id: Self::Str);
    /// `obs_canvas_release(canvas)`, NULL included.
    fn canvas_release(&mut self, canvas: Option<Self::Canvas>);
    /// `obs_data_release(data)`, NULL included.
    fn data_release(&mut self, data: Self::Data);
    /// `obs_source_get_output_flags(source)`.
    fn output_flags(&mut self, source: Self::Source) -> u32;
    /// `obs_source_set_volume(source, volume)`.
    fn set_volume(&mut self, source: Self::Source, volume: f32);
    /// `obs_source_set_balance_value(source, balance)`.
    fn set_balance(&mut self, source: Self::Source, balance: f32);
    /// `obs_source_set_sync_offset(source, offset)`.
    fn set_sync_offset(&mut self, source: Self::Source, offset: i64);
    /// `obs_source_set_audio_mixers(source, mixers)`.
    fn set_audio_mixers(&mut self, source: Self::Source, mixers: u32);
    /// One read of `source->default_flags`.
    fn default_flags(&mut self, source: Self::Source) -> u32;
    /// `obs_source_set_flags(source, flags)`.
    fn set_flags(&mut self, source: Self::Source, flags: u32);
    /// `obs_source_set_enabled(source, enabled)`.
    fn set_enabled(&mut self, source: Self::Source, enabled: bool);
    /// `obs_source_set_muted(source, muted)`.
    fn set_muted(&mut self, source: Self::Source, muted: bool);
    /// `obs_source_enable_push_to_mute(source, enabled)`.
    fn enable_push_to_mute(&mut self, source: Self::Source, enabled: bool);
    /// `obs_source_set_push_to_mute_delay(source, delay)`.
    fn set_push_to_mute_delay(&mut self, source: Self::Source, delay: u64);
    /// `obs_source_enable_push_to_talk(source, enabled)`.
    fn enable_push_to_talk(&mut self, source: Self::Source, enabled: bool);
    /// `obs_source_set_push_to_talk_delay(source, delay)`.
    fn set_push_to_talk_delay(&mut self, source: Self::Source, delay: u64);
    /// `obs_source_set_deinterlace_mode(source, mode)`.
    fn set_deinterlace_mode(&mut self, source: Self::Source, mode: i32);
    /// `obs_source_set_deinterlace_field_order(source, order)`.
    fn set_deinterlace_field_order(&mut self, source: Self::Source, order: i32);
    /// `obs_source_set_monitoring_enabled(source, enabled)`.
    fn set_monitoring_enabled(&mut self, source: Self::Source, enabled: bool);
    /// One read of `source->private_settings`.
    fn private_settings(&mut self, source: Self::Source) -> Self::Data;
    /// One write of `source->private_settings`.
    fn set_private_settings(&mut self, source: Self::Source, data: Self::Data);
    /// Whether a data handle is NULL.
    fn is_null(&mut self, data: Self::Data) -> bool;
    /// `obs_data_create()`.
    fn data_create(&mut self) -> Self::Data;
    /// `obs_data_array_count(array)`.
    fn array_count(&mut self, array: Self::Array) -> usize;
    /// `obs_data_array_item(array, index)`: a new reference.
    fn array_item(&mut self, array: Self::Array, index: usize) -> Self::Data;
    /// `obs_source_filter_add(source, filter)`.
    fn filter_add(&mut self, source: Self::Source, filter: Self::Source);
    /// `obs_source_release(source)`.
    fn release(&mut self, source: Self::Source);
    /// `obs_data_array_release(array)`.
    fn array_release(&mut self, array: Self::Array);
}

/// `obs_load_source_type(source_data, is_private)` over `host`: the new
/// source; the caller owns its reference.
#[allow(clippy::todo)] // RED stub
pub fn load_source<H: Host>(host: &mut H, source_data: H::Data, is_private: bool) -> H::Source {
    let _ = (host, source_data, is_private);
    todo!("obs_load_source port (#6581)")
}
