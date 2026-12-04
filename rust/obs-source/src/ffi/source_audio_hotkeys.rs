//! C ABI of `obs_source_init_audio_hotkeys()` (hidden, in
//! `libobs/cmake/rust-hidden.d`). Every read,
//! registration and store stays behind the adapters of
//! `obs-source-audio-hotkeys-fields.c.h`.
use crate::audio_hotkeys::{
    AudioHotkeys, Description as Which, Key, Pair, Push, init_audio_hotkeys,
};
use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr::NonNull;

unsafe extern "C" {
    fn obs_source_audio_hotkeys_output_flags(source: *const c_void) -> u32;
    fn obs_source_audio_hotkeys_type(source: *const c_void) -> c_int;
    fn obs_source_audio_hotkeys_description(which: c_int) -> *const c_char;
    fn obs_source_audio_hotkeys_register_pair(
        source: *mut c_void,
        monitor: bool,
        name0: *const c_char,
        description0: *const c_char,
        name1: *const c_char,
        description1: *const c_char,
    ) -> usize;
    fn obs_source_audio_hotkeys_register(
        source: *mut c_void,
        talk: bool,
        name: *const c_char,
        description: *const c_char,
    ) -> usize;
    fn obs_source_audio_hotkeys_set_key(source: *mut c_void, key: c_int, id: usize);
}

/// A source as the C passes it; only the adapters dereference it. The C
/// has no NULL check (its one caller passes the source it just made), so
/// neither does this.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source(*mut c_void);

impl Source {
    /// A C source.
    pub fn from_raw(ptr: NonNull<c_void>) -> Self {
        Self(ptr.as_ptr())
    }
}

/// One of the core's descriptions (`const char *`, possibly NULL); only the
/// C reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Description(*const c_char);

/// libobs.
#[derive(Clone, Copy, Debug, Default)]
pub struct Libobs;

fn which(description: Which) -> c_int {
    match description {
        Which::Mute => 0,
        Which::Unmute => 1,
        Which::MonitorOn => 2,
        Which::MonitorOff => 3,
        Which::PushToMute => 4,
        Which::PushToTalk => 5,
    }
}

fn field(key: Key) -> c_int {
    match key {
        Key::MuteUnmute => 0,
        Key::MonitorOnOff => 1,
        Key::PushToMute => 2,
        Key::PushToTalk => 3,
    }
}

impl AudioHotkeys for Libobs {
    type Source = Source;
    type Description = Description;

    fn output_flags(&mut self, source: Source) -> u32 {
        // SAFETY: the new source, which the C dereferences unchecked.
        unsafe { obs_source_audio_hotkeys_output_flags(source.0) }
    }
    fn source_type(&mut self, source: Source) -> i32 {
        // SAFETY: the new source, which the C dereferences unchecked.
        unsafe { obs_source_audio_hotkeys_type(source.0) }
    }
    fn description(&mut self, description: Which) -> Description {
        // SAFETY: reads one of the core's description pointers.
        Description(unsafe { obs_source_audio_hotkeys_description(which(description)) })
    }
    fn register_pair(
        &mut self,
        source: Source,
        pair: Pair,
        names: [&'static CStr; 2],
        descriptions: [Description; 2],
    ) -> usize {
        let [name0, name1] = names;
        let [description0, description1] = descriptions;
        // SAFETY: the new source; the names are static strings and the
        // descriptions the core's own, which the hotkey core copies.
        unsafe {
            obs_source_audio_hotkeys_register_pair(
                source.0,
                pair == Pair::MonitorOnOff,
                name0.as_ptr(),
                description0.0,
                name1.as_ptr(),
                description1.0,
            )
        }
    }
    fn register(
        &mut self,
        source: Source,
        push: Push,
        name: &'static CStr,
        description: Description,
    ) -> usize {
        // SAFETY: as for the pair.
        unsafe {
            obs_source_audio_hotkeys_register(
                source.0,
                push == Push::ToTalk,
                name.as_ptr(),
                description.0,
            )
        }
    }
    fn set_key(&mut self, source: Source, key: Key, id: usize) {
        // SAFETY: the new source, whose field the C writes.
        unsafe { obs_source_audio_hotkeys_set_key(source.0, field(key), id) }
    }
}

/// `obs_source_init_audio_hotkeys()`.
///
/// # Safety
/// `source` is the live source `obs_source_create_internal()` is making (a
/// NULL one is dereferenced, as in the C).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_init_audio_hotkeys(source: *mut c_void) {
    init_audio_hotkeys(&mut Libobs, Source(source));
}
