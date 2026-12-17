//! `oracle_*` build of
//! `libobs/audio-monitoring/osx/coreaudio-enum-devices.c.h` and
//! `coreaudio-monitoring-available.c.h` (#7068): the CoreAudio monitor's
//! device enumeration, `devices_match()`, `get_desktop_default_id()` and
//! availability answer over the fake property store of
//! `oracle/coreaudio_enum_devices.c`: the unmodified C compiled with its
//! entry points renamed, so it can link next to the Rust shims. The adapter
//! the hybrid keeps is compiled from
//! `oracle/coreaudio_enum_devices_adapter.c`, so its Apple and libobs calls
//! run against the same fakes and land in the same trace.
//!
//! One driver, `oracle_coreaudio_enum_run()`, runs one scenario from a clean
//! host and leaves the trace of the calls it made, how many callbacks it
//! delivered and its result behind for the parity test.

use core::ffi::{c_char, c_int};

unsafe extern "C" {
    /// Runs one `oracle_coreaudio_enum_scenario` from a clean host and
    /// leaves the trace, the callback count and the result behind.
    pub fn oracle_coreaudio_enum_run(scenario: c_int);
    /// How many calls the scenario made.
    pub fn oracle_coreaudio_enum_trace_len() -> usize;
    /// The `index`th call; a NUL-terminated name.
    pub fn oracle_coreaudio_enum_trace_at(index: usize) -> *const c_char;
    /// The boolean result (`devices_match()` or the availability answer),
    /// 0 for the other scenarios.
    pub fn oracle_coreaudio_enum_result() -> c_int;
    /// The id result of `get_desktop_default_id()`, or "" for the other
    /// scenarios; always NUL-terminated.
    pub fn oracle_coreaudio_enum_id() -> *const c_char;
    /// How many times the caller's callback ran.
    pub fn oracle_coreaudio_enum_callbacks() -> usize;
}

// Enumeration scenarios.
pub const ENUM_TWO_DEVICES: i32 = 0;
pub const ENUM_CALLBACK_STOPS: i32 = 1;
pub const ENUM_STREAMS_ZERO_SKIPPED: i32 = 2;
pub const ENUM_LIST_SIZE_FAILS: i32 = 3;
pub const ENUM_LIST_DATA_FAILS: i32 = 4;
pub const ENUM_UID_FAILS: i32 = 5;
pub const ENUM_NAME_FAILS: i32 = 6;
pub const ENUM_NAME_CONVERSION_FAILS: i32 = 7;
pub const ENUM_UID_CONVERSION_FAILS: i32 = 8;
pub const ENUM_NO_DEVICES: i32 = 9;

// devices_match() scenarios.
pub const MATCH_NULL_LEFT: i32 = 10;
pub const MATCH_NULL_RIGHT: i32 = 11;
pub const MATCH_EQUAL: i32 = 12;
pub const MATCH_DIFFERENT: i32 = 13;
pub const MATCH_DEFAULT_LEFT: i32 = 14;
pub const MATCH_DEFAULT_RIGHT: i32 = 15;
pub const MATCH_DEFAULT_BOTH: i32 = 16;
pub const MATCH_DEFAULT_MISMATCH: i32 = 17;
pub const MATCH_DEFAULT_OUTPUT_FAILS: i32 = 18;
pub const MATCH_DEFAULT_UID_FAILS: i32 = 19;
pub const MATCH_DEFAULT_STREAMS_ZERO: i32 = 20;
pub const MATCH_SAME_NAME_DIFFERENT_UID: i32 = 21;

// get_desktop_default_id() scenarios.
pub const DESKTOP_ALREADY_SET: i32 = 22;
pub const DESKTOP_VIRTUAL_SYSTEM_OUTPUT: i32 = 23;
pub const DESKTOP_NONVIRTUAL_FALLS_BACK: i32 = 24;
pub const DESKTOP_NO_VIRTUAL_EMPTY: i32 = 25;
pub const DESKTOP_SYSTEM_FAILS: i32 = 26;
pub const DESKTOP_SYSTEM_STREAMS_ZERO: i32 = 27;
pub const DESKTOP_SYSTEM_UID_FAILS: i32 = 28;

// Availability answer.
pub const AVAILABLE: i32 = 29;
