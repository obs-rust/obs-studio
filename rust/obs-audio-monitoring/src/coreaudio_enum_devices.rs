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

use core::mem::size_of;

use crate::coreaudio_devices::{count, is_default, is_virtual, listed, names_match};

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
    let mut callback =
        |host: &mut H, name: H::CString, id: H::CString| host.call_callback(name, id);
    enum_audio_devices(host, false, &mut callback);
}

/// `devices_match()`: whether two device ids (or `"default"`) name devices
/// with the same name. A `None` id matches nothing.
pub fn devices_match<H: Host>(host: &mut H, id1: Option<&[u8]>, id2: Option<&[u8]>) -> bool {
    let (Some(left), Some(right)) = (id1, id2) else {
        return false;
    };

    let mut default_id: Option<H::CString> = None;
    let left_bytes = if is_default(left) {
        get_default_id(host, &mut default_id);
        default_id.map_or_else(Vec::new, |id| host.cstr_bytes(id).to_vec())
    } else {
        left.to_vec()
    };
    let right_bytes = if is_default(right) {
        get_default_id(host, &mut default_id);
        default_id.map_or_else(Vec::new, |id| host.cstr_bytes(id).to_vec())
    } else {
        right.to_vec()
    };

    let name1 = find_device_name(host, &left_bytes);
    let name2 = find_device_name(host, &right_bytes);

    let matched = {
        let name1_bytes = name1.map(|name| host.cstr_bytes(name));
        let name2_bytes = name2.map(|name| host.cstr_bytes(name));
        names_match(name1_bytes, name2_bytes)
    };

    host.bfree(default_id);
    host.bfree(name1);
    host.bfree(name2);

    matched
}

/// `get_desktop_default_id()`: fill `*p_id` with the system default output
/// device when it is a virtual device, else with the first virtual device
/// of the output list, else with an empty string. An id already set is
/// kept.
pub fn get_desktop_default_id<H: Host>(host: &mut H, p_id: &mut Option<H::CString>) {
    const FUNC: &str = "get_desktop_default_id";

    if p_id.is_some() {
        return;
    }

    let (stat, id) = host.system_output_device();
    if host.success(stat, FUNC, "AudioObjectGetPropertyData") {
        let mut chosen: Option<H::CString> = None;
        {
            let mut callback = |host: &mut H, _name: H::CString, id: H::CString| {
                chosen = host.bstrdup(id);
                false
            };
            obs_enum_audio_monitoring_device(host, false, id, &mut callback);
        }
        *p_id = chosen;

        let non_virtual = match *p_id {
            Some(id) => !is_virtual(host.cstr_bytes(id)),
            None => false,
        };
        if non_virtual {
            host.bfree(*p_id);
            *p_id = None;
            let mut found: Option<H::CString> = None;
            {
                let mut callback = |host: &mut H, _name: H::CString, id: H::CString| {
                    if is_virtual(host.cstr_bytes(id)) {
                        found = host.bstrdup(id);
                        false
                    } else {
                        true
                    }
                };
                enum_audio_devices(host, false, &mut callback);
            }
            *p_id = found;
        }
    }

    if p_id.is_none() {
        *p_id = host.bzalloc(1);
    }
}

/// `obs_audio_monitoring_available()`: the CoreAudio backend always has a
/// monitoring device to offer.
pub fn available() -> bool {
    true
}

/// `obs_enum_audio_monitoring_device()`: whether the walk continues, asking
/// the device's output stream count and its name and UID, then handing them
/// to `cb`. Every property and allocation is released in the C's order.
fn obs_enum_audio_monitoring_device<H, F>(
    host: &mut H,
    allow_inputs: bool,
    id: H::Device,
    cb: &mut F,
) -> bool
where
    H: Host,
    F: FnMut(&mut H, H::CString, H::CString) -> bool,
{
    const FUNC: &str = "obs_enum_audio_monitoring_device";

    let size = host.device_streams_size(id);
    if !listed(allow_inputs, size) {
        return true;
    }

    let mut cf_name: Option<H::CfString> = None;
    let mut name: Option<H::CString> = None;
    let mut uid: Option<H::CString> = None;
    let mut cont = true;
    let mut failed = false;

    let (stat, got_uid) = host.device_uid(id);
    let cf_uid = got_uid;
    if !host.success(stat, FUNC, "get audio device UID") {
        failed = true;
    }

    if !failed {
        let (stat, got_name) = host.device_name(id);
        cf_name = got_name;
        if !host.success(stat, FUNC, "get audio device name") {
            failed = true;
        }
    }

    if !failed {
        match cf_name {
            Some(cfstr) => match host.copy_cstr(cfstr) {
                Some(converted) => name = Some(converted),
                None => {
                    host.log_conversion(FUNC, "name");
                    failed = true;
                }
            },
            None => {
                host.log_conversion(FUNC, "name");
                failed = true;
            }
        }
    }

    if !failed {
        match cf_uid {
            Some(cfstr) => match host.copy_cstr(cfstr) {
                Some(converted) => uid = Some(converted),
                None => {
                    host.log_conversion(FUNC, "uid");
                    failed = true;
                }
            },
            None => {
                host.log_conversion(FUNC, "uid");
                failed = true;
            }
        }
    }

    if !failed && let (Some(name), Some(uid)) = (name, uid) {
        cont = cb(host, name, uid);
    }

    host.bfree(name);
    host.bfree(uid);
    if let Some(cfstr) = cf_name {
        host.cf_release(cfstr);
    }
    if let Some(cfstr) = cf_uid {
        host.cf_release(cfstr);
    }

    cont
}

/// `enum_audio_devices()`: ask for the system device list and walk the ids.
fn enum_audio_devices<H, F>(host: &mut H, allow_inputs: bool, cb: &mut F)
where
    H: Host,
    F: FnMut(&mut H, H::CString, H::CString) -> bool,
{
    const FUNC: &str = "enum_audio_devices";

    let (stat, mut size) = host.device_list_size();
    if !host.success(stat, FUNC, "get data size") {
        return;
    }

    let Some(ids) = host.malloc(size) else {
        return;
    };
    let first_size = size;

    let stat = host.get_device_list(ids, &mut size);
    if host.success(stat, FUNC, "get data") {
        let count = count(first_size, size, size_of::<u32>());
        for index in 0..count {
            let id = host.device_at(ids, index);
            if !obs_enum_audio_monitoring_device(host, allow_inputs, id, cb) {
                break;
            }
        }
    }

    host.free_ids(ids);
}

/// `get_default_id()`: the default output device's UID, or an empty string.
fn get_default_id<H: Host>(host: &mut H, p_id: &mut Option<H::CString>) {
    const FUNC: &str = "get_default_id";

    if p_id.is_some() {
        return;
    }

    let (stat, id) = host.default_output_device();
    if host.success(stat, FUNC, "AudioObjectGetPropertyData") {
        let mut chosen: Option<H::CString> = None;
        {
            let mut callback = |host: &mut H, _name: H::CString, id: H::CString| {
                chosen = host.bstrdup(id);
                false
            };
            obs_enum_audio_monitoring_device(host, true, id, &mut callback);
        }
        *p_id = chosen;
    }

    if p_id.is_none() {
        *p_id = host.bzalloc(1);
    }
}

/// `enum_device_name()`: look up the device whose UID is `target` and keep
/// a copy of its name.
fn find_device_name<H: Host>(host: &mut H, target: &[u8]) -> Option<H::CString> {
    let mut name = None;
    {
        let mut callback = |host: &mut H, device_name: H::CString, id: H::CString| {
            if host.cstr_bytes(id) == target {
                name = host.bstrdup(device_name);
                false
            } else {
                true
            }
        };
        enum_audio_devices(host, true, &mut callback);
    }
    name
}
