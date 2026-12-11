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

use crate::source_load;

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

/// `(uint32_t)` of a saved `int64`: its low 32 bits, as the C's cast.
#[allow(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
const fn low_u32(value: i64) -> u32 {
    value as u32
}

/// `(int)` of a saved `int64`: its low 32 bits, as the C's cast.
#[allow(clippy::as_conversions, clippy::cast_possible_truncation)]
const fn low_i32(value: i64) -> i32 {
    value as i32
}

/// `obs_load_source_type(source_data, is_private)` over `host`: the new
/// source; the caller owns its reference.
pub fn load_source<H: Host>(host: &mut H, source_data: H::Data, is_private: bool) -> H::Source {
    let filters = host.get_array(source_data, c"filters");
    let name = host.get_string(source_data, c"name");
    let uuid = host.get_string(source_data, c"uuid");
    let id = host.get_string(source_data, c"id");
    let mut v_id = host.get_string(source_data, c"versioned_id");
    let settings = host.get_obj(source_data, c"settings");
    let hotkeys = host.get_obj(source_data, c"hotkeys");

    let prev_ver = source_load::prev_ver(host.get_int(source_data, c"prev_ver"));

    if host.is_empty(v_id) {
        v_id = id;
    }

    let mut canvas = None;
    if host.type_is_scene(id) || host.type_is_group(id) {
        let canvas_uuid = host.get_string(source_data, c"canvas_uuid");
        canvas = host.canvas_by_uuid(canvas_uuid);
        // Fall back to the main canvas if the canvas cannot be found.
        if canvas.is_none() {
            canvas = host.main_canvas_ref();
        }
    }

    let source = host.create(
        canvas, v_id, name, uuid, settings, hotkeys, prev_ver, is_private,
    );

    if host.owns_info_id(source) {
        host.set_unversioned_id(source, id);
    }

    host.canvas_release(canvas);
    host.data_release(hotkeys);

    let caps = host.output_flags(source);

    host.set_default_double(source_data, c"volume", 1.0);
    let volume = host.get_double(source_data, c"volume");
    host.set_volume(source, source_load::volume(volume));

    host.set_default_double(source_data, c"balance", 0.5);
    let balance = host.get_double(source_data, c"balance");
    host.set_balance(source, source_load::balance(balance));

    let sync = host.get_int(source_data, c"sync");
    host.set_sync_offset(source, sync);

    host.set_default_int(source_data, c"mixers", i64::from(source_load::ALL_MIXERS));
    let mixers = low_u32(host.get_int(source_data, c"mixers"));
    host.set_audio_mixers(source, mixers);

    let default_flags = host.default_flags(source);
    host.set_default_int(source_data, c"flags", i64::from(default_flags));
    let flags = low_u32(host.get_int(source_data, c"flags"));
    host.set_flags(source, flags);

    host.set_default_bool(source_data, c"enabled", true);
    let enabled = host.get_bool(source_data, c"enabled");
    host.set_enabled(source, enabled);

    host.set_default_bool(source_data, c"muted", false);
    let muted = host.get_bool(source_data, c"muted");
    host.set_muted(source, muted);

    host.set_default_bool(source_data, c"push-to-mute", false);
    let push_to_mute = host.get_bool(source_data, c"push-to-mute");
    host.enable_push_to_mute(source, push_to_mute);

    host.set_default_int(source_data, c"push-to-mute-delay", 0);
    let ptm_delay = host.get_int(source_data, c"push-to-mute-delay");
    host.set_push_to_mute_delay(source, source_load::delay(ptm_delay));

    host.set_default_bool(source_data, c"push-to-talk", false);
    let push_to_talk = host.get_bool(source_data, c"push-to-talk");
    host.enable_push_to_talk(source, push_to_talk);

    host.set_default_int(source_data, c"push-to-talk-delay", 0);
    let ptt_delay = host.get_int(source_data, c"push-to-talk-delay");
    host.set_push_to_talk_delay(source, source_load::delay(ptt_delay));

    let di_mode = host.get_int(source_data, c"deinterlace_mode");
    host.set_deinterlace_mode(source, source_load::deinterlace_mode(di_mode));

    let di_order = low_i32(host.get_int(source_data, c"deinterlace_field_order"));
    host.set_deinterlace_field_order(source, di_order);

    let monitoring_type = host.get_int(source_data, c"monitoring_type");
    let monitoring = source_load::monitoring_migration(prev_ver, caps, monitoring_type);
    if monitoring.set_mixers {
        host.set_audio_mixers(source, monitoring.mixers);
    }

    host.set_default_bool(source_data, c"monitoring_enabled", false);
    if monitoring.store_enabled {
        host.set_bool(source_data, c"monitoring_enabled", monitoring.enabled);
    }
    let monitoring_enabled = host.get_bool(source_data, c"monitoring_enabled");
    host.set_monitoring_enabled(source, monitoring_enabled);
    // A pre-33.0 Monitor Only source is monitored and muted, so it stays
    // out of the outputs (#2444).
    if source_load::monitor_only_mutes(prev_ver, caps, monitoring_type) {
        host.set_muted(source, true);
    }

    let old_private = host.private_settings(source);
    host.data_release(old_private);
    let private_settings = host.get_obj(source_data, c"private_settings");
    host.set_private_settings(source, private_settings);
    if host.is_null(private_settings) {
        let created = host.data_create();
        host.set_private_settings(source, created);
    }

    if let Some(filters) = filters {
        let count = host.array_count(filters);
        for index in 0..count {
            let filter_data = host.array_item(filters, index);
            // The original checks the filter for NULL, but the load it calls
            // dereferences every source it creates, so a filter is always
            // added.
            let filter = load_source(host, filter_data, true);
            host.filter_add(source, filter);
            host.release(filter);
            host.data_release(filter_data);
        }
        host.array_release(filters);
    }

    host.data_release(settings);

    source
}
