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
    /// One write of `source->context.hotkey_data`.
    fn set_hotkey_data(&mut self, source: Self::Source, data: Self::Data);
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
#[allow(clippy::todo)]
pub fn save_source<H: Host>(_host: &mut H, _source: H::Source) -> H::Data {
    todo!("obs_save_source (#6549)")
}
