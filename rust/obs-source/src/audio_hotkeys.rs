//! `obs_source_init_audio_hotkeys()` (hidden; `obs_source_create_internal()`
//! calls it for every source that is not private): whether a new source
//! gets the four audio hotkeys, and their registration.
//!
//! A public audio input registers the mute/unmute pair, the
//! monitor-on/off pair, push-to-mute and push-to-talk, in that order, each
//! owned by the source with the source as its data, and stores each ID as
//! it comes back. Any other source registers nothing and stores the
//! invalid IDs. The source's type and flags, the core's descriptions
//! (`obs->hotkeys`), the registrations with their static callbacks and the
//! four fields stay C and are reached through [`AudioHotkeys`].
#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::unreachable
)]

use core::ffi::CStr;

/// `OBS_SOURCE_AUDIO` (`obs-source.h`).
pub const OBS_SOURCE_AUDIO: u32 = 1 << 1;
/// `OBS_SOURCE_TYPE_INPUT` (`enum obs_source_type`).
pub const OBS_SOURCE_TYPE_INPUT: i32 = 0;
/// `OBS_INVALID_HOTKEY_ID` and `OBS_INVALID_HOTKEY_PAIR_ID`: both
/// `~(size_t)0`.
pub const INVALID_ID: usize = usize::MAX;

/// The four hotkey fields of a source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// `mute_unmute_key` (a pair ID).
    MuteUnmute,
    /// `monitor_on_off_key` (a pair ID).
    MonitorOnOff,
    /// `push_to_mute_key`.
    PushToMute,
    /// `push_to_talk_key`.
    PushToTalk,
}

/// The core's descriptions, `obs->hotkeys.*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Description {
    /// `obs->hotkeys.mute`.
    Mute,
    /// `obs->hotkeys.unmute`.
    Unmute,
    /// `obs->hotkeys.monitor_on`.
    MonitorOn,
    /// `obs->hotkeys.monitor_off`.
    MonitorOff,
    /// `obs->hotkeys.push_to_mute`.
    PushToMute,
    /// `obs->hotkeys.push_to_talk`.
    PushToTalk,
}

/// The callbacks of a pair: which static pair of `obs-source.c.h`'s
/// registration files the C passes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pair {
    /// `obs_source_hotkey_mute` and `obs_source_hotkey_unmute`.
    MuteUnmute,
    /// `obs_source_hotkey_monitor_on` and `obs_source_hotkey_monitor_off`.
    MonitorOnOff,
}

/// The callback of a single hotkey.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Push {
    /// `obs_source_hotkey_push_to_mute`.
    ToMute,
    /// `obs_source_hotkey_push_to_talk`.
    ToTalk,
}

/// What the registration reads and writes, each method one C step.
pub trait AudioHotkeys {
    /// A source as the C passes it.
    type Source: Copy;
    /// A description (`const char *`, possibly NULL; only the C reads it).
    type Description: Copy;

    /// `source->info.output_flags`.
    fn output_flags(&mut self, source: Self::Source) -> u32;
    /// `source->info.type`, as an `int`.
    fn source_type(&mut self, source: Self::Source) -> i32;
    /// One of the core's descriptions.
    fn description(&mut self, which: Description) -> Self::Description;
    /// `obs_hotkey_pair_register_source(source, name0, description0, name1,
    /// description1, <pair's callbacks>, source, source)`.
    fn register_pair(
        &mut self,
        source: Self::Source,
        pair: Pair,
        names: [&'static CStr; 2],
        descriptions: [Self::Description; 2],
    ) -> usize;
    /// `obs_hotkey_register_source(source, name, description, <callback>,
    /// source)`.
    fn register(
        &mut self,
        source: Self::Source,
        push: Push,
        name: &'static CStr,
        description: Self::Description,
    ) -> usize;
    /// Stores `id` in one of the source's four fields.
    fn set_key(&mut self, source: Self::Source, key: Key, id: usize);
}

/// `obs_source_init_audio_hotkeys(source)`: a source without
/// `OBS_SOURCE_AUDIO` (its type is then not read), or one whose type is not
/// `OBS_SOURCE_TYPE_INPUT`, stores the invalid ID in its four fields and
/// registers nothing. An audio input registers the mute/unmute pair, the
/// monitor-on/off pair, push-to-mute and push-to-talk, in that order, each
/// with the core's descriptions, and stores each ID as it comes back
/// (an invalid one from a failed registration too).
pub fn init_audio_hotkeys<H: AudioHotkeys>(h: &mut H, source: H::Source) {
    if h.output_flags(source) & OBS_SOURCE_AUDIO == 0
        || h.source_type(source) != OBS_SOURCE_TYPE_INPUT
    {
        for key in [
            Key::MuteUnmute,
            Key::MonitorOnOff,
            Key::PushToMute,
            Key::PushToTalk,
        ] {
            h.set_key(source, key, INVALID_ID);
        }
        return;
    }

    let descriptions = [
        h.description(Description::Mute),
        h.description(Description::Unmute),
    ];
    let id = h.register_pair(
        source,
        Pair::MuteUnmute,
        [c"libobs.mute", c"libobs.unmute"],
        descriptions,
    );
    h.set_key(source, Key::MuteUnmute, id);

    let descriptions = [
        h.description(Description::MonitorOn),
        h.description(Description::MonitorOff),
    ];
    let id = h.register_pair(
        source,
        Pair::MonitorOnOff,
        [c"libobs.monitor-on", c"libobs.monitor-off"],
        descriptions,
    );
    h.set_key(source, Key::MonitorOnOff, id);

    let description = h.description(Description::PushToMute);
    let id = h.register(source, Push::ToMute, c"libobs.push-to-mute", description);
    h.set_key(source, Key::PushToMute, id);

    let description = h.description(Description::PushToTalk);
    let id = h.register(source, Push::ToTalk, c"libobs.push-to-talk", description);
    h.set_key(source, Key::PushToTalk, id);
}
