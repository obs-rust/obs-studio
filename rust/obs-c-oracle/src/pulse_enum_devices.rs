//! `oracle_*` build of
//! `libobs/audio-monitoring/pulse/pulseaudio-enum-devices.c.h` and
//! `pulseaudio-monitoring-available.c.h` (oracle/pulse_enum_devices.c), and
//! the live adapter translation unit of oracle/pulse_enum_devices_adapter.c.
//! Tier 3 runs the enumeration on both sides over the fake libpulse of
//! oracle/pulse_wrapper_shim.c and compares the steps and callbacks each
//! records.

use core::ffi::{c_char, c_void};

/// `obs_enum_audio_device_cb`: the description and name of one device;
/// returning `false` stops the enumeration.
pub type EnumDeviceCallback = Option<
    unsafe extern "C" fn(
        data: *mut c_void,
        description: *const c_char,
        name: *const c_char,
    ) -> bool,
>;

unsafe extern "C" {
    pub fn oracle_obs_enum_audio_monitoring_devices(cb: EnumDeviceCallback, data: *mut c_void);
    pub fn oracle_obs_audio_monitoring_available() -> bool;

    /// The step and callback trace, one NUL-terminated line per entry,
    /// since `oracle_pulse_enum_trace_reset()`.
    pub fn oracle_pulse_enum_trace_reset();
    pub fn oracle_pulse_enum_trace_len() -> usize;
    pub fn oracle_pulse_enum_trace_at(index: usize) -> *const c_char;
}
