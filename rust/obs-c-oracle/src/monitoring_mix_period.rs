//! `oracle_*` build of
//! `libobs/audio-monitoring/monitoring-mix-period.c.h`
//! (oracle/monitoring_mix_period.c).
//!
//! The handle is the C's opaque `struct obs_monitoring_mix_period`.

use core::ffi::{c_long, c_void};

unsafe extern "C" {
    pub fn oracle_monitoring_mix_period_create() -> *mut c_void;
    pub fn oracle_monitoring_mix_period_destroy(period: *mut c_void);
    pub fn oracle_monitoring_mix_period_set(period: *mut c_void, period_frames: u32) -> bool;
    pub fn oracle_monitoring_mix_period_get(period: *const c_void) -> u32;
    pub fn oracle_monitoring_mix_period_acquire(period: *mut c_void, period_frames: u32) -> bool;
    pub fn oracle_monitoring_mix_period_release(period: *mut c_void);
    pub fn oracle_monitoring_mix_period_hw_clocks(period: *const c_void) -> c_long;
}
