//! The fake host the `wasapi_probe` Tier 1 and Tier 3 tests drive: the step the
//! core asks for lands in [`Fake::trace`], a logged failure in [`Fake::logs`]
//! and the buffer it chose in [`Fake::legacy_duration`].
//!
//! The trace names are the vocabulary the C oracle
//! (`rust/obs-c-oracle/oracle/wasapi_output_windows.c`) records too, so the
//! parity test compares the two traces as they are.

use obs_audio_monitoring::wasapi_probe::Host;

/// The fake host.
#[derive(Debug, Default)]
pub struct Fake {
    /// The calls the core made, in order.
    pub trace: Vec<&'static str>,
    /// The HRESULTs of the failures the core logged, in order.
    pub logs: Vec<i32>,
    /// `Initialize()`'s HRESULT.
    pub legacy_hr: i32,
    /// `monitor->retry_wait != 0`.
    pub retrying: bool,
    /// The buffer duration `Initialize()` was given, 0 before that call.
    pub legacy_duration: i64,
}

/// `E_FAIL` (`0x80004005`).
pub const E_FAIL: i32 = -2_147_467_259;

impl Fake {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Host for Fake {
    fn initialize_legacy(&mut self, buffer_hns: i64) -> i32 {
        self.trace.push("initialize_stream");
        self.legacy_duration = buffer_hns;
        self.legacy_hr
    }

    fn is_retrying(&mut self) -> bool {
        self.retrying
    }

    fn log_failed(&mut self, hr: i32) {
        self.trace.push("log");
        self.logs.push(hr);
    }
}
