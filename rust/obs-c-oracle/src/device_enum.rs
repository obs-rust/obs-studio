//! `oracle_*` build of `libobs/util/windows/device-enum.c.h` (#7145)
//! (oracle/device_enum_windows.c).
//!
//! The unmodified file runs over a fake DXGI factory and its fake adapters:
//! `CreateDXGIFactory1()`, `EnumAdapters1()`, `GetDesc()` and `Release()`
//! answer from a per-scenario table and land in one ordered trace. The
//! adapter the hybrid keeps is compiled from
//! oracle/device_enum_adapter_windows.c, so its three `device_enum_*` steps
//! run against the same fakes and land in the same trace.
//!
//! One driver, [`oracle_device_enum_run`], runs one scenario from a clean
//! host and leaves the trace and its result behind for the parity test.

use core::ffi::{c_char, c_int};

unsafe extern "C" {
    /// Runs one `oracle_device_enum_scenario` from a clean host and leaves
    /// the trace and its results behind.
    pub fn oracle_device_enum_run(scenario: c_int);
    /// How many events the scenario recorded.
    pub fn oracle_device_enum_trace_len() -> usize;
    /// The `index`th event; a NUL-terminated name.
    pub fn oracle_device_enum_trace_at(index: usize) -> *const c_char;
    /// 1 when the scenario's factory creation succeeded, 0 otherwise.
    pub fn oracle_device_enum_result() -> c_int;
    /// 1 when the reference released its factory, 0 otherwise.
    pub fn oracle_device_enum_factory_released() -> c_int;
}

/// `ORACLE_DEVICE_ENUM_SCENARIO_COUNT` of oracle/device_enum_host.h: one per
/// scenario below.
pub const SCENARIO_COUNT: c_int = 8;

/// `ORACLE_DEVICE_ENUM_FACTORY_FAILS`: `CreateDXGIFactory1()` fails.
pub const FACTORY_FAILS: c_int = 0;
/// `ORACLE_DEVICE_ENUM_NO_ADAPTERS`: the factory has no adapters.
pub const NO_ADAPTERS: c_int = 1;
/// `ORACLE_DEVICE_ENUM_ONE_ADAPTER`: one adapter, offered.
pub const ONE_ADAPTER: c_int = 2;
/// `ORACLE_DEVICE_ENUM_STOPS_AT_SECOND`: three adapters, the callback
/// refuses the second.
pub const STOPS_AT_SECOND: c_int = 3;
/// `ORACLE_DEVICE_ENUM_SKIPS_FAILED_DESC`: an adapter whose `GetDesc()`
/// fails, then one that is offered.
pub const SKIPS_FAILED_DESC: c_int = 4;
/// `ORACLE_DEVICE_ENUM_SKIPS_THEN_STOPS`: an undescribed adapter between
/// two offered ones, the last refused.
pub const SKIPS_THEN_STOPS: c_int = 5;
/// `ORACLE_DEVICE_ENUM_EVERY_ADAPTER`: three adapters, every one offered.
pub const EVERY_ADAPTER: c_int = 6;
/// `ORACLE_DEVICE_ENUM_ALL_DESCS_FAIL`: every adapter's `GetDesc()` fails.
pub const ALL_DESCS_FAIL: c_int = 7;
