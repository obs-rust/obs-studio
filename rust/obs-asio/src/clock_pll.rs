//! Second-order software phase-locked loop (PLL/DLL) for ASIO
//! `bufferSwitchTimeInfo` hardware crystal drift compensation (`#6353`).
//!
//! Tracks hardware sample-position increments against OBS's monotonic host
//! clock (`os_gettime_ns`) using a critically damped second-order delay-locked
//! loop (Fons Adriaensen / JACK2 DLL formulation):
//! - Rejects OS callback scheduling jitter (sub-microsecond residual).
//! - Tracks hardware crystal clock skew (`±100 ppm` to `±5000 ppm`) so
//!   multi-hour capture and monitoring stay sample-accurate.
//! - Guarantees strictly monotonic output timestamps and auto-relocks after
//!   driver resets or host suspend/resume jumps.

#![deny(unsafe_code)]

use core::f64::consts::{PI, SQRT_2};

/// Loop bandwidth in Hz (~0.5 Hz locks within ~4 s while strongly filtering jitter).
const PLL_BANDWIDTH_HZ: f64 = 0.5;

/// Maximum phase error (50 ms) before assuming a clock discontinuity / reset and relocking.
const MAX_PHASE_ERROR_NS: f64 = 50_000_000.0;

/// Maximum tolerated crystal skew (±5000 ppm = ±0.5%) to guard against outlier divergence.
const MAX_SKEW_RATIO: f64 = 0.005;

/// Minimum callback count before reporting [`AsioClockPll::is_locked`].
const LOCK_MIN_CALLBACKS: u64 = 64;

/// Second-order software PLL tracking hardware sample position against a
/// monotonic nanosecond host clock.
#[derive(Debug, Clone)]
pub struct AsioClockPll {
    sample_rate: f64,
    nominal_dt_ns: f64,
    dt_per_sample_ns: f64,
    predicted_ns: f64,
    last_sample_pos: u64,
    last_output_ns: u64,
    callbacks: u64,
}

impl AsioClockPll {
    /// Creates a new PLL for `sample_rate` Hz (clamped to `>= 1.0`).
    #[must_use]
    pub fn new(sample_rate: f64) -> Self {
        let rate = if sample_rate.is_finite() && sample_rate >= 1.0 {
            sample_rate
        } else {
            48_000.0
        };
        let nominal_dt_ns = 1_000_000_000.0 / rate;
        Self {
            sample_rate: rate,
            nominal_dt_ns,
            dt_per_sample_ns: nominal_dt_ns,
            predicted_ns: 0.0,
            last_sample_pos: 0,
            last_output_ns: 0,
            callbacks: 0,
        }
    }

    /// Resets the PLL for a new sample rate or after a driver reset.
    pub fn reset(&mut self, sample_rate: f64) {
        *self = Self::new(sample_rate);
    }

    /// Updates the PLL with one hardware callback observation and returns the
    /// smoothed, drift-compensated nanosecond timestamp aligned to the host clock.
    ///
    /// `driver_sys_ns` may carry the ASIO driver's optional `ASIOTimeInfo::systemTime`
    /// when valid; `host_now_ns` anchors the timeline to OBS's monotonic clock.
    pub fn update(
        &mut self,
        sample_pos: u64,
        host_now_ns: u64,
        _driver_sys_ns: Option<u64>,
    ) -> u64 {
        if self.callbacks == 0 {
            return self.init_lock(sample_pos, host_now_ns);
        }

        let ds = sample_pos.wrapping_sub(self.last_sample_pos);
        let max_reasonable_ds = (self.sample_rate * 2.0) as u64;
        if ds == 0 || ds > max_reasonable_ds {
            return self.init_lock(sample_pos, host_now_ns);
        }

        let ds_f = ds as f64;
        let pred = self.predicted_ns + ds_f * self.dt_per_sample_ns;
        let err = (host_now_ns as f64) - pred;

        if !err.is_finite() || err.abs() > MAX_PHASE_ERROR_NS {
            return self.init_lock(sample_pos, host_now_ns);
        }

        // Critically damped 2nd-order DLL coefficients for step duration `dt_sec`.
        let dt_sec = ds_f / self.sample_rate;
        let omega = (2.0 * PI * PLL_BANDWIDTH_HZ * dt_sec).min(0.5);
        let b = SQRT_2 * omega;
        let c = omega * omega;

        self.predicted_ns = pred + b * err;
        let min_dt = self.nominal_dt_ns * (1.0 - MAX_SKEW_RATIO);
        let max_dt = self.nominal_dt_ns * (1.0 + MAX_SKEW_RATIO);
        self.dt_per_sample_ns = (self.dt_per_sample_ns + (c * err) / ds_f).clamp(min_dt, max_dt);

        self.last_sample_pos = sample_pos;
        self.callbacks = self.callbacks.saturating_add(1);

        let rounded = self.predicted_ns.max(0.0).round() as u64;
        let monotonic = rounded.max(self.last_output_ns.saturating_add(1));
        self.last_output_ns = monotonic;
        monotonic
    }

    fn init_lock(&mut self, sample_pos: u64, host_now_ns: u64) -> u64 {
        self.dt_per_sample_ns = self.nominal_dt_ns;
        self.predicted_ns = host_now_ns as f64;
        self.last_sample_pos = sample_pos;
        self.callbacks = 1;
        let monotonic = host_now_ns.max(self.last_output_ns.saturating_add(1));
        self.last_output_ns = monotonic;
        monotonic
    }

    /// Estimated hardware clock skew relative to the host clock, in parts per million.
    /// Positive means the hardware crystal runs faster than nominal.
    #[must_use]
    pub fn estimated_ppm(&self) -> f64 {
        if self.dt_per_sample_ns <= 0.0 {
            return 0.0;
        }
        ((self.nominal_dt_ns / self.dt_per_sample_ns) - 1.0) * 1_000_000.0
    }

    /// Returns true once the PLL has observed enough callbacks to lock.
    #[must_use]
    pub const fn is_locked(&self) -> bool {
        self.callbacks >= LOCK_MIN_CALLBACKS
    }
}
