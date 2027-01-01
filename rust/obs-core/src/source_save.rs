//! Safe core of `libobs/obs-source-save-entry.c.h`: `obs_save_source()`
//! (#6549), the save of one source, its hotkeys and its filters into a new
//! `obs_data_t` that scene collections, the filter backup and the frontend
//! use.
//!
//! In the original's order: the filter array and the source's data are made;
//! the settings (a new reference), the hotkey data, volume, balance, mixers,
//! sync offset, flags, name, uuid, unversioned and versioned ids, enabled,
//! muted, push-to-mute and its delay, push-to-talk and its delay,
//! monitoring, deinterlace mode and field order and the canvas (a new
//! reference) are read. Then the source's own save callback runs and its
//! hotkeys are saved; new hotkey data replaces the source's, releasing the
//! data read before the callbacks. The keys are written in the original's
//! order (`prev_ver` to `monitoring_enabled`, `canvas_uuid` when there is a
//! canvas, whose reference is then dropped, and `private_settings`), and a
//! transition saves its own state. Under the filter mutex a reference is
//! taken on each filter (one with none left is skipped); after the unlock
//! the filters are saved in reverse order, each pushed, its save released
//! and its reference dropped, and the `filters` array is set only when at
//! least one filter was kept. Last the settings and the filter array are
//! released and the data returned; the caller owns it.
//!
//! The source's layout, the data calls and the source getters stay in C,
//! behind [`Host`]; this module decides which reads and calls are made, and
//! in which order.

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

use crate::version::LIBOBS_API_VER;

/// `OBS_MONITORING_TYPE_NONE`.
pub const MONITORING_TYPE_NONE: i64 = 0;
/// `OBS_MONITORING_TYPE_MONITOR_AND_OUTPUT`.
pub const MONITORING_TYPE_MONITOR_AND_OUTPUT: i64 = 2;

/// A source's state, its data calls and its filter list, as the original
/// sees them.
pub trait Host {
    /// A source, passed by identity.
    type Source: Copy;
    /// An `obs_data_t`, passed by identity (may be NULL).
    type Data: Copy;
    /// An `obs_data_array_t`, passed by identity.
    type Array: Copy;
    /// A canvas reference.
    type Canvas: Copy;
    /// A C string, passed through unchanged (may be NULL).
    type Str: Copy;

    /// `obs_data_array_create()`.
    fn array_create(&mut self) -> Self::Array;
    /// `obs_data_create()`.
    fn data_create(&mut self) -> Self::Data;
    /// `obs_source_get_settings(source)`, a new reference.
    fn settings(&mut self, source: Self::Source) -> Self::Data;
    /// One read of `source->context.hotkey_data`.
    fn hotkey_data(&mut self, source: Self::Source) -> Self::Data;
    /// `obs_source_get_volume(source)`.
    fn volume(&mut self, source: Self::Source) -> f32;
    /// `obs_source_get_balance_value(source)`.
    fn balance(&mut self, source: Self::Source) -> f32;
    /// `obs_source_get_audio_mixers(source)`.
    fn mixers(&mut self, source: Self::Source) -> u32;
    /// `obs_source_get_sync_offset(source)`.
    fn sync_offset(&mut self, source: Self::Source) -> i64;
    /// `obs_source_get_flags(source)`.
    fn flags(&mut self, source: Self::Source) -> u32;
    /// `obs_source_get_name(source)`.
    fn name(&mut self, source: Self::Source) -> Self::Str;
    /// `obs_source_get_uuid(source)`.
    fn uuid(&mut self, source: Self::Source) -> Self::Str;
    /// One read of `source->info.unversioned_id`.
    fn unversioned_id(&mut self, source: Self::Source) -> Self::Str;
    /// One read of `source->info.id`.
    fn versioned_id(&mut self, source: Self::Source) -> Self::Str;
    /// `obs_source_enabled(source)`.
    fn enabled(&mut self, source: Self::Source) -> bool;
    /// `obs_source_muted(source)`.
    fn muted(&mut self, source: Self::Source) -> bool;
    /// `obs_source_push_to_mute_enabled(source)`.
    fn push_to_mute(&mut self, source: Self::Source) -> bool;
    /// `obs_source_get_push_to_mute_delay(source)`.
    fn push_to_mute_delay(&mut self, source: Self::Source) -> u64;
    /// `obs_source_push_to_talk_enabled(source)`.
    fn push_to_talk(&mut self, source: Self::Source) -> bool;
    /// `obs_source_get_push_to_talk_delay(source)`.
    fn push_to_talk_delay(&mut self, source: Self::Source) -> u64;
    /// `obs_source_get_monitoring_enabled(source)`.
    fn monitoring(&mut self, source: Self::Source) -> bool;
    /// `obs_source_get_deinterlace_mode(source)` as an `int`.
    fn deinterlace_mode(&mut self, source: Self::Source) -> i32;
    /// `obs_source_get_deinterlace_field_order(source)` as an `int`.
    fn deinterlace_field_order(&mut self, source: Self::Source) -> i32;
    /// `obs_source_get_canvas(source)`, a new reference or none.
    fn canvas(&mut self, source: Self::Source) -> Option<Self::Canvas>;
    /// `obs_source_save(source)`: the source's own save callback.
    fn source_save(&mut self, source: Self::Source);
    /// `obs_hotkeys_save_source(source)`: new data, or none.
    fn hotkeys_save(&mut self, source: Self::Source) -> Option<Self::Data>;
    /// Stores `data` in `source->context.hotkey_data` and returns the data
    /// it replaces, both under the hotkey mutex, which the readers of that
    /// field on other threads hold (#8421).
    fn swap_hotkey_data(&mut self, source: Self::Source, data: Self::Data) -> Self::Data;
    /// `obs_data_release(data)`.
    fn data_release(&mut self, data: Self::Data);
    /// `obs_data_set_int(data, name, value)`.
    fn set_int(&mut self, data: Self::Data, name: &'static CStr, value: i64);
    /// `obs_data_set_string(data, name, value)`.
    fn set_string(&mut self, data: Self::Data, name: &'static CStr, value: Self::Str);
    /// `obs_data_set_obj(data, name, obj)`.
    fn set_obj(&mut self, data: Self::Data, name: &'static CStr, obj: Self::Data);
    /// `obs_data_set_double(data, name, value)`.
    fn set_double(&mut self, data: Self::Data, name: &'static CStr, value: f64);
    /// `obs_data_set_bool(data, name, value)`.
    fn set_bool(&mut self, data: Self::Data, name: &'static CStr, value: bool);
    /// `obs_data_set_array(data, name, array)`.
    fn set_array(&mut self, data: Self::Data, name: &'static CStr, array: Self::Array);
    /// `obs_canvas_get_uuid(canvas)`.
    fn canvas_uuid(&mut self, canvas: Self::Canvas) -> Self::Str;
    /// `obs_canvas_release(canvas)`.
    fn canvas_release(&mut self, canvas: Self::Canvas);
    /// One read of `source->private_settings`.
    fn private_settings(&mut self, source: Self::Source) -> Self::Data;
    /// One read of whether `source->info.type` is `OBS_SOURCE_TYPE_TRANSITION`.
    fn is_transition(&mut self, source: Self::Source) -> bool;
    /// `obs_transition_save(source, data)`.
    fn transition_save(&mut self, source: Self::Source, data: Self::Data);
    /// Locks `source->filter_mutex`.
    fn filter_lock(&mut self, source: Self::Source);
    /// Unlocks it once.
    fn filter_unlock(&mut self, source: Self::Source);
    /// One read of `source->filters.num`.
    fn filter_count(&mut self, source: Self::Source) -> usize;
    /// One read of `source->filters.array[index]`, `index` below the count.
    fn filter_at(&mut self, source: Self::Source, index: usize) -> Self::Source;
    /// `obs_source_get_ref(source)`: a new reference, or none for a source
    /// with none left.
    fn get_ref(&mut self, source: Self::Source) -> Option<Self::Source>;
    /// `obs_source_release(source)`.
    fn release(&mut self, source: Self::Source);
    /// `obs_data_array_push_back(array, data)`.
    fn array_push(&mut self, array: Self::Array, data: Self::Data);
    /// `obs_data_array_release(array)`.
    fn array_release(&mut self, array: Self::Array);
}

/// `obs_save_source(source)` over `host`.
pub fn save_source<H: Host>(host: &mut H, source: H::Source) -> H::Data {
    let filters = host.array_create();
    let source_data = host.data_create();
    let settings = host.settings(source);
    let mut hotkey_data = host.hotkey_data(source);
    let volume = host.volume(source);
    let balance = host.balance(source);
    let mixers = host.mixers(source);
    let sync = host.sync_offset(source);
    let flags = host.flags(source);
    let name = host.name(source);
    let uuid = host.uuid(source);
    let id = host.unversioned_id(source);
    let v_id = host.versioned_id(source);
    let enabled = host.enabled(source);
    let muted = host.muted(source);
    let push_to_mute = host.push_to_mute(source);
    let ptm_delay = host.push_to_mute_delay(source);
    let push_to_talk = host.push_to_talk(source);
    let ptt_delay = host.push_to_talk_delay(source);
    let monitoring = host.monitoring(source);
    let di_mode = host.deinterlace_mode(source);
    let di_order = host.deinterlace_field_order(source);
    let canvas = host.canvas(source);

    host.source_save(source);
    if let Some(hotkeys) = host.hotkeys_save(source) {
        // The data released is the one the swap replaced (#8421).
        let old = host.swap_hotkey_data(source, hotkeys);
        host.data_release(old);
        hotkey_data = hotkeys;
    }

    host.set_int(source_data, c"prev_ver", i64::from(LIBOBS_API_VER));
    host.set_string(source_data, c"name", name);
    host.set_string(source_data, c"uuid", uuid);
    host.set_string(source_data, c"id", id);
    host.set_string(source_data, c"versioned_id", v_id);
    host.set_obj(source_data, c"settings", settings);
    host.set_int(source_data, c"mixers", i64::from(mixers));
    host.set_int(source_data, c"sync", sync);
    host.set_int(source_data, c"flags", i64::from(flags));
    host.set_double(source_data, c"volume", f64::from(volume));
    host.set_double(source_data, c"balance", f64::from(balance));
    host.set_bool(source_data, c"enabled", enabled);
    host.set_bool(source_data, c"muted", muted);
    host.set_bool(source_data, c"push-to-mute", push_to_mute);
    // `(long long)` of the u64 delay: the same bits.
    host.set_int(source_data, c"push-to-mute-delay", ptm_delay.cast_signed());
    host.set_bool(source_data, c"push-to-talk", push_to_talk);
    host.set_int(source_data, c"push-to-talk-delay", ptt_delay.cast_signed());
    host.set_obj(source_data, c"hotkeys", hotkey_data);
    host.set_int(source_data, c"deinterlace_mode", i64::from(di_mode));
    host.set_int(source_data, c"deinterlace_field_order", i64::from(di_order));
    host.set_int(
        source_data,
        c"monitoring_type",
        if monitoring {
            MONITORING_TYPE_MONITOR_AND_OUTPUT
        } else {
            MONITORING_TYPE_NONE
        },
    );
    host.set_bool(source_data, c"monitoring_enabled", monitoring);

    if let Some(canvas) = canvas {
        let canvas_uuid = host.canvas_uuid(canvas);
        host.set_string(source_data, c"canvas_uuid", canvas_uuid);
        host.canvas_release(canvas);
    }

    let private_settings = host.private_settings(source);
    host.set_obj(source_data, c"private_settings", private_settings);

    if host.is_transition(source) {
        host.transition_save(source, source_data);
    }

    host.filter_lock(source);
    let mut filters_copy = Vec::with_capacity(host.filter_count(source));
    let mut index = 0usize;
    while index < host.filter_count(source) {
        let listed = host.filter_at(source, index);
        if let Some(filter) = host.get_ref(listed) {
            filters_copy.push(filter);
        }
        index = index.saturating_add(1);
    }
    host.filter_unlock(source);

    if !filters_copy.is_empty() {
        for filter in filters_copy.iter().rev().copied() {
            let filter_data = save_source(host, filter);
            host.array_push(filters, filter_data);
            host.data_release(filter_data);
            host.release(filter);
        }
        host.set_array(source_data, c"filters", filters);
    }

    host.data_release(settings);
    host.array_release(filters);

    source_data
}
