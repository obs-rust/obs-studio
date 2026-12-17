//! Safe core of the CoreAudio audio monitor's device enumeration (#7068):
//! the device list `obs_enum_audio_monitoring_devices()` hands the settings
//! UI, `devices_match()`, `get_desktop_default_id()` and the availability
//! answer.
//!
//! The C half is
//! `libobs/audio-monitoring/osx/coreaudio-enum-devices.c.h`. It keeps the
//! two-call walks, the branches and the cleanup order; every CoreAudio
//! property call and its address, CFString conversion and release,
//! allocation, log and callback is a step of
//! `coreaudio-enum-devices-adapter.c.h`. This module makes the decisions:
//! which step runs, in what order, and what a failed one means. The device
//! rules themselves are [`crate::coreaudio_devices`].
//!
//! What the core does not own is the handles and strings: they stay behind
//! [`Host`], whose shipped implementation
//! (`ffi/coreaudio_enum_devices.rs` over
//! `coreaudio-enum-devices-adapter.c.h`) keeps every pointer on its side of
//! the ABI.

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

/// The C state the enumeration's rules run on. Each method is one step of
/// `coreaudio-enum-devices.c.h` or of the adapter it includes.
pub trait Host {
    /// `AudioDeviceID`.
    type Device: Copy;
    /// `CFStringRef`.
    type CfString: Copy;
    /// An allocated C string (`char *`).
    type CString: Copy;
    /// The buffer `malloc(size)` returned, holding `AudioDeviceID`s.
    type Ids: Copy;

    /// The device's output stream list size in bytes; the property call's
    /// status is ignored, as in the C.
    fn device_streams_size(&mut self, device: Self::Device) -> u32;

    /// The device's UID CFString and the property call's status.
    fn device_uid(&mut self, device: Self::Device) -> (i32, Option<Self::CfString>);

    /// The device's name CFString and the property call's status.
    fn device_name(&mut self, device: Self::Device) -> (i32, Option<Self::CfString>);

    /// The system device list's byte size and the property call's status.
    fn device_list_size(&mut self) -> (i32, u32);

    /// `malloc(size)`: the id buffer, or `None` for NULL.
    fn malloc(&mut self, size: u32) -> Option<Self::Ids>;

    /// The device list property call, writing the ids into `ids` and the
    /// second byte size into `size`; returns its status.
    fn get_device_list(&mut self, ids: Self::Ids, size: &mut u32) -> i32;

    /// `ids[index]`.
    fn device_at(&mut self, ids: Self::Ids, index: u32) -> Self::Device;

    /// `free(ids)`.
    fn free_ids(&mut self, ids: Self::Ids);

    /// The default output device property call: its status and the id it
    /// wrote.
    fn default_output_device(&mut self) -> (i32, Self::Device);

    /// The default system output device property call: its status and the
    /// id it wrote.
    fn system_output_device(&mut self) -> (i32, Self::Device);

    /// `cfstr_copy_cstr(cfstr, kCFStringEncodingUTF8)`, or `None` for NULL.
    fn copy_cstr(&mut self, cfstr: Self::CfString) -> Option<Self::CString>;

    /// `CFRelease(cfstr)`.
    fn cf_release(&mut self, cfstr: Self::CfString);

    /// `success_(stat, func, call)`: logs and answers false on a failed
    /// status.
    fn success(&mut self, stat: i32, func: &str, call: &str) -> bool;

    /// `blog(LOG_WARNING, "%s: failed to convert %s", func, what)`.
    fn log_conversion(&mut self, func: &str, what: &str);

    /// `bstrdup(text)`, or `None` for NULL.
    fn bstrdup(&mut self, text: Self::CString) -> Option<Self::CString>;

    /// `bzalloc(size)`, or `None` for NULL.
    fn bzalloc(&mut self, size: u32) -> Option<Self::CString>;

    /// `bfree(ptr)`; `None` is the C's NULL.
    fn bfree(&mut self, ptr: Option<Self::CString>);

    /// The bytes of a NUL-terminated string, without the NUL.
    fn cstr_bytes(&self, s: Self::CString) -> &[u8];

    /// `cb(data, name, id)`: true keeps the walk going.
    fn call_callback(&mut self, name: Self::CString, id: Self::CString) -> bool;
}

/// `obs_enum_audio_monitoring_devices()`: walk the device list, skipping
/// devices without output streams, and hand each device's name and UID to
/// the callback until it answers false or the list ends.
pub fn enumerate_devices<H: Host>(host: &mut H) {
    let _ = host;
    todo!()
}

/// `devices_match()`: whether two device ids (or `"default"`) name devices
/// with the same name. A `None` id matches nothing.
pub fn devices_match<H: Host>(host: &mut H, id1: Option<&[u8]>, id2: Option<&[u8]>) -> bool {
    let _ = (host, id1, id2);
    todo!()
}

/// `get_desktop_default_id()`: fill `*p_id` with the system default output
/// device when it is a virtual device, else with the first virtual device
/// of the output list, else with an empty string. An id already set is
/// kept.
pub fn get_desktop_default_id<H: Host>(host: &mut H, p_id: &mut Option<H::CString>) {
    let _ = (host, p_id);
    todo!()
}

/// `obs_audio_monitoring_available()`: the CoreAudio backend always has a
/// monitoring device to offer.
pub fn available() -> bool {
    todo!()
}
