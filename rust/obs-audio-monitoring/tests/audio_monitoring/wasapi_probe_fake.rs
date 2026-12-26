//! The fake host the `wasapi_probe` Tier 1 and Tier 3 tests drive: every method
//! of [`Host`] is a field or a recording double, so a test can see the order
//! the core asks for the probe's steps in ([`Fake::trace`]), the lines it logs
//! ([`Fake::logs`]) and the arguments the two `Initialize()` calls were given
//! ([`Fake::shared_period`], [`Fake::legacy_duration`]).
//!
//! The trace names are the vocabulary the C oracle
//! (`rust/obs-c-oracle/oracle/wasapi_output_windows.c`) records too, so the
//! parity test compares the two traces as they are. Only calls go into it:
//! `wfex->nSamplesPerSec` is a field read the C cannot record, so neither side
//! records it, and the sample rate is compared as a value.

use obs_audio_monitoring::wasapi_period::SharedPeriodRange;
use obs_audio_monitoring::wasapi_probe::{Host, Log};

/// `IAudioClient3 *`: the interface one `query_client3()` handed out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Client3;

/// The fake host. Its public fields are the knobs a test turns; everything the
/// core did lands in [`Fake::trace`], [`Fake::logs`], [`Fake::shared_period`]
/// and [`Fake::legacy_duration`].
#[derive(Debug)]
pub struct Fake {
    /// The calls the core made, in order.
    pub trace: Vec<&'static str>,
    /// The lines the core logged, in order.
    pub logs: Vec<Log>,
    /// Whether `QueryInterface()` hands `IAudioClient3` out.
    pub has_client3: bool,
    /// `GetSharedModeEnginePeriod()`'s HRESULT and the range it fills.
    pub engine_period: (i32, SharedPeriodRange),
    /// `InitializeSharedAudioStream()`'s HRESULT.
    pub shared_hr: i32,
    /// The legacy `Initialize()`'s HRESULT.
    pub legacy_hr: i32,
    /// `wfex->nSamplesPerSec`.
    pub sample_rate: u32,
    /// `monitor->retry_wait != 0`.
    pub retrying: bool,
    /// The frames `InitializeSharedAudioStream()` was given.
    pub shared_period: u32,
    /// The buffer duration the legacy `Initialize()` was given; 0 when the
    /// probe never made that call.
    pub legacy_duration: i64,
}

impl Default for Fake {
    /// The world the C's lifecycle tests run in: the interface exists, the
    /// engine's minimum period is 0 (so the probe falls back) and the legacy
    /// `Initialize()` succeeds.
    fn default() -> Self {
        Self {
            trace: Vec::new(),
            logs: Vec::new(),
            has_client3: true,
            engine_period: (
                0,
                SharedPeriodRange {
                    default_frames: 0,
                    fundamental_frames: 0,
                    min_frames: 0,
                    max_frames: 0,
                },
            ),
            shared_hr: E_NOTIMPL,
            legacy_hr: 0,
            sample_rate: 48_000,
            retrying: false,
            shared_period: 0,
            legacy_duration: 0,
        }
    }
}

/// `E_FAIL` (`0x80004005`): `GetSharedModeEnginePeriod()`,
/// `InitializeSharedAudioStream()` and the legacy `Initialize()` can each be
/// made to fail with it.
pub const E_FAIL: i32 = -2_147_467_259;

/// `E_NOTIMPL` (`0x80004001`), what `InitializeSharedAudioStream()` answers
/// when the fake never opened a low-latency stream.
pub const E_NOTIMPL: i32 = -2_147_467_263;

impl Fake {
    pub fn new() -> Self {
        Self::default()
    }

    /// The engine's period range with `min_frames` set and the other three at
    /// 0: the probe only ever reads the minimum.
    pub fn engine_min_period(&mut self, min_frames: u32) {
        self.engine_period.1.min_frames = min_frames;
    }
}

impl Host for Fake {
    type Client3 = Client3;

    fn query_client3(&mut self) -> Option<Self::Client3> {
        self.trace.push("query_client3");
        self.has_client3.then_some(Client3)
    }

    fn get_shared_mode_engine_period(
        &mut self,
        _client3: Self::Client3,
    ) -> (i32, SharedPeriodRange) {
        self.trace.push("get_shared_mode_engine_period");
        self.engine_period
    }

    fn initialize_shared_audio_stream(
        &mut self,
        _client3: Self::Client3,
        period_frames: u32,
    ) -> i32 {
        self.trace.push("initialize_shared_audio_stream");
        self.shared_period = period_frames;
        self.shared_hr
    }

    fn sample_rate(&mut self) -> u32 {
        self.sample_rate
    }

    fn release_client3(&mut self, _client3: Self::Client3) {
        self.trace.push("release_client3");
    }

    fn initialize_legacy(&mut self, buffer_hns: i64) -> i32 {
        self.trace.push("initialize_stream");
        self.legacy_duration = buffer_hns;
        self.legacy_hr
    }

    fn is_retrying(&mut self) -> bool {
        self.retrying
    }

    fn log(&mut self, log: Log) {
        self.trace.push("log");
        self.logs.push(log);
    }
}
