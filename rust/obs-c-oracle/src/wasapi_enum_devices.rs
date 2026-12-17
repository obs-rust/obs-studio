//! `oracle_*` build of `libobs/audio-monitoring/win32/wasapi-enum-devices.c.h`
//! (#7051): the Windows WASAPI monitor's device enumeration and
//! `devices_match()` over the fake COM host of
//! oracle/wasapi_enum_devices_windows.c: the unmodified C compiled with its
//! exported functions renamed, so it can link next to the Rust shims. The
//! adapter the hybrid keeps is compiled from
//! oracle/wasapi_enum_devices_adapter_windows.c, so its COM calls run against
//! the same fakes and land in the same trace.
//!
//! One driver, `oracle_wasapi_enum_run()`, runs one scenario from a clean
//! host and leaves the trace of the calls it made, how many callbacks it
//! delivered and its one result behind for the parity test.

use core::ffi::{c_char, c_int};

unsafe extern "C" {
    /// Runs one `enum oracle_wasapi_enum_scenario` from a clean host and
    /// leaves the trace, the callback count and the result behind.
    pub fn oracle_wasapi_enum_run(scenario: c_int);
    /// How many calls the scenario made.
    pub fn oracle_wasapi_enum_trace_len() -> usize;
    /// The `index`th call; a NUL-terminated name.
    pub fn oracle_wasapi_enum_trace_at(index: usize) -> *const c_char;
    /// The scenario's result: `devices_match()`, the availability answer, or
    /// 0 for an enumeration scenario.
    pub fn oracle_wasapi_enum_result() -> c_int;
    /// How many times the callback ran in the scenario.
    pub fn oracle_wasapi_enum_callbacks() -> usize;
}

/// `enum oracle_wasapi_enum_scenario` in oracle/wasapi_enum_devices_host.h:
/// `ORACLE_ENUM_TWO_DEVICES`.
pub const ENUM_TWO_DEVICES: c_int = 0;
/// The callback returns `false` on the first device.
pub const ENUM_CALLBACK_STOPS: c_int = 1;
/// `CoCreateInstance()` fails.
pub const ENUM_CREATE_FAILS: c_int = 2;
/// `EnumAudioEndpoints()` fails.
pub const ENUM_ENDPOINTS_FAIL: c_int = 3;
/// `GetCount()` fails.
pub const ENUM_COUNT_FAILS: c_int = 4;
/// `Item(0)` fails; the walk skips the first device.
pub const ENUM_ITEM_FAILS: c_int = 5;
/// `GetId()` fails for the first device.
pub const ENUM_GET_ID_FAILS: c_int = 6;
/// `OpenPropertyStore()` fails for the first device.
pub const ENUM_OPEN_STORE_FAILS: c_int = 7;
/// `GetValue()` fails for the first device.
pub const ENUM_GET_VALUE_FAILS: c_int = 8;
/// The collection reports no endpoints.
pub const ENUM_NO_DEVICES: c_int = 9;
/// `devices_match(NULL, "id-0")`.
pub const ENUM_MATCH_NULL_LEFT: c_int = 10;
/// `devices_match("id-0", NULL)`.
pub const ENUM_MATCH_NULL_RIGHT: c_int = 11;
/// `devices_match("id-0", "id-0")`.
pub const ENUM_MATCH_EQUAL: c_int = 12;
/// `devices_match("id-0", "id-1")`.
pub const ENUM_MATCH_DIFFERENT: c_int = 13;
/// `devices_match("default", "id-0")`.
pub const ENUM_MATCH_DEFAULT_LEFT: c_int = 14;
/// `devices_match("id-0", "default")`.
pub const ENUM_MATCH_DEFAULT_RIGHT: c_int = 15;
/// `devices_match("default", "default")`.
pub const ENUM_MATCH_DEFAULT_BOTH: c_int = 16;
/// `devices_match("default", "id-1")`.
pub const ENUM_MATCH_DEFAULT_MISMATCH: c_int = 17;
/// `GetDefaultAudioEndpoint()` fails; `"default"` is the empty string.
pub const ENUM_MATCH_DEFAULT_ENDPOINT_FAILS: c_int = 18;
/// The default endpoint's `GetId()` fails; `"default"` is the empty string.
pub const ENUM_MATCH_DEFAULT_GET_ID_FAILS: c_int = 19;
/// `CoCreateInstance()` fails; `"default"` is the empty string.
pub const ENUM_MATCH_DEFAULT_CREATE_FAILS: c_int = 20;
/// `obs_audio_monitoring_available()`.
pub const ENUM_AVAILABLE: c_int = 21;
