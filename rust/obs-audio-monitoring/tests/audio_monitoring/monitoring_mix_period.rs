//! Tier 1 and Tier 3 tests for the monitoring mix's period and
//! hardware-clock refcount (`libobs/audio-monitoring/monitoring-mix-period`,
//! #6803).
//!
//! The C characterization is `test/cmocka/test_monitoring_mix_period_steps.c`;
//! its eight behavioral cases are ported 1:1, then every operation is compared
//! with the original C compiled as `oracle_monitoring_mix_period_*`. Its
//! `steps_create_allocation_failure` stays C-only: Rust allocation aborts
//! instead of returning a null handle.

use core::ffi::{c_long, c_void};
use core::ptr;

use obs_audio_monitoring::ffi::monitoring_mix::{
    MonitoringMixPeriodHandle, obs_monitoring_mix_period_acquire, obs_monitoring_mix_period_create,
    obs_monitoring_mix_period_destroy, obs_monitoring_mix_period_get,
    obs_monitoring_mix_period_hw_clocks, obs_monitoring_mix_period_release,
    obs_monitoring_mix_period_set,
};
use obs_c_oracle::monitoring_mix_period::{
    oracle_monitoring_mix_period_acquire, oracle_monitoring_mix_period_create,
    oracle_monitoring_mix_period_destroy, oracle_monitoring_mix_period_get,
    oracle_monitoring_mix_period_hw_clocks, oracle_monitoring_mix_period_release,
    oracle_monitoring_mix_period_set,
};

struct Period(*mut MonitoringMixPeriodHandle);

impl Period {
    fn new() -> Self {
        let handle = obs_monitoring_mix_period_create();
        assert!(!handle.is_null());
        Self(handle)
    }

    fn get(&self) -> u32 {
        unsafe { obs_monitoring_mix_period_get(self.0) }
    }

    fn hw_clocks(&self) -> c_long {
        unsafe { obs_monitoring_mix_period_hw_clocks(self.0) }
    }

    fn set(&self, frames: u32) -> bool {
        unsafe { obs_monitoring_mix_period_set(self.0, frames) }
    }

    fn acquire(&self, frames: u32) -> bool {
        unsafe { obs_monitoring_mix_period_acquire(self.0, frames) }
    }

    fn release(&self) {
        unsafe { obs_monitoring_mix_period_release(self.0) };
    }
}

impl Drop for Period {
    fn drop(&mut self) {
        unsafe { obs_monitoring_mix_period_destroy(self.0) };
    }
}

struct Oracle(*mut c_void);

impl Oracle {
    fn new() -> Self {
        let handle = unsafe { oracle_monitoring_mix_period_create() };
        assert!(!handle.is_null());
        Self(handle)
    }

    fn get(&self) -> u32 {
        unsafe { oracle_monitoring_mix_period_get(self.0) }
    }

    fn hw_clocks(&self) -> c_long {
        unsafe { oracle_monitoring_mix_period_hw_clocks(self.0) }
    }

    fn set(&self, frames: u32) -> bool {
        unsafe { oracle_monitoring_mix_period_set(self.0, frames) }
    }

    fn acquire(&self, frames: u32) -> bool {
        unsafe { oracle_monitoring_mix_period_acquire(self.0, frames) }
    }

    fn release(&self) {
        unsafe { oracle_monitoring_mix_period_release(self.0) };
    }
}

impl Drop for Oracle {
    fn drop(&mut self) {
        unsafe { oracle_monitoring_mix_period_destroy(self.0) };
    }
}

fn expect_period(period: &Period, want: u32) {
    assert_eq!(period.get(), want);
}

fn expect_hw_clocks(period: &Period, want: c_long) {
    assert_eq!(period.hw_clocks(), want);
}

#[test]
fn steps_create_destroy_defaults() {
    let period = Period::new();
    expect_period(&period, 256);
    expect_hw_clocks(&period, 0);
}

#[test]
fn steps_set_accepts_valid_periods() {
    let period = Period::new();
    for frames in [16, 32, 256, 512, 1024] {
        assert!(period.set(frames));
        expect_period(&period, frames);
    }
}

#[test]
fn steps_set_rejects_invalid_periods() {
    let period = Period::new();
    assert!(period.set(512));
    for frames in [0, 1, 8, 24, 48, 2048, u32::MAX] {
        assert!(!period.set(frames));
        expect_period(&period, 512);
    }
}

#[test]
fn steps_acquire_release_refcount() {
    let period = Period::new();
    assert!(period.acquire(512));
    expect_period(&period, 512);
    expect_hw_clocks(&period, 1);
    assert!(period.acquire(256));
    expect_period(&period, 256);
    expect_hw_clocks(&period, 2);
    period.release();
    expect_period(&period, 256);
    expect_hw_clocks(&period, 1);
    period.release();
    expect_period(&period, 256);
    expect_hw_clocks(&period, 0);
    period.release();
    expect_period(&period, 256);
    expect_hw_clocks(&period, 0);
}

#[test]
fn steps_acquire_larger_keeps_smaller() {
    let period = Period::new();
    assert!(period.acquire(512));
    assert!(period.acquire(1024));
    expect_period(&period, 512);
    expect_hw_clocks(&period, 2);
    period.release();
    period.release();
    expect_period(&period, 256);
}

#[test]
fn steps_acquire_rejects_invalid_period() {
    let period = Period::new();
    for frames in [8, 2048, 0] {
        assert!(!period.acquire(frames));
    }
    expect_period(&period, 256);
    expect_hw_clocks(&period, 0);
}

#[test]
fn steps_set_while_acquired_is_kept_until_release() {
    let period = Period::new();
    assert!(period.set(512));
    assert!(period.acquire(256));
    expect_period(&period, 256);
    assert!(period.set(1024));
    expect_period(&period, 1024);
    period.release();
    expect_period(&period, 256);
    expect_hw_clocks(&period, 0);
}

#[test]
fn steps_null_handles() {
    assert!(!unsafe { obs_monitoring_mix_period_set(ptr::null_mut(), 256) });
    assert!(!unsafe { obs_monitoring_mix_period_acquire(ptr::null_mut(), 256) });
    assert_eq!(unsafe { obs_monitoring_mix_period_get(ptr::null()) }, 0);
    assert_eq!(
        unsafe { obs_monitoring_mix_period_hw_clocks(ptr::null()) },
        0
    );
    unsafe {
        obs_monitoring_mix_period_release(ptr::null_mut());
        obs_monitoring_mix_period_destroy(ptr::null_mut());
    }
}

#[test]
fn oracle_agrees_with_the_rust_handle() {
    let rust = Period::new();
    let oracle = Oracle::new();

    // A fixed operation sequence covers adoption, the minimum, release
    // reset, a release without an acquire, and invalid values.
    let operations = [
        (0, 256),
        (0, 8),
        (0, 512),
        (1, 256),
        (0, 1024),
        (1, 16),
        (2, 0),
        (2, 0),
        (2, 0),
        (0, 24),
        (1, 512),
        (0, 2048),
        (2, 0),
        (2, 0),
        (0, 1024),
        (1, 1024),
    ];

    for (op, frames) in operations {
        let rust_result = match op {
            0 => rust.set(frames),
            1 => rust.acquire(frames),
            _ => {
                rust.release();
                true
            }
        };
        let oracle_result = match op {
            0 => oracle.set(frames),
            1 => oracle.acquire(frames),
            _ => {
                oracle.release();
                true
            }
        };
        assert_eq!(rust_result, oracle_result, "op {op} frames {frames}");
        assert_eq!(
            rust.get(),
            oracle.get(),
            "period after op {op} frames {frames}"
        );
        assert_eq!(
            rust.hw_clocks(),
            oracle.hw_clocks(),
            "refs after op {op} frames {frames}"
        );
    }
}
