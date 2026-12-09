//! Windows WASAPI low-latency (`IAudioClient3`) and Exclusive Mode negotiation (#6353).

/// Legacy WASAPI shared-mode buffer duration in 100-ns units (1 second for monitoring).
pub const LEGACY_SHARED_BUFFER_HNS: i64 = 10_000_000;

/// Engine period range returned by `IAudioClient3::GetSharedModeEnginePeriod`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SharedPeriodRange {
    pub default_frames: u32,
    pub fundamental_frames: u32,
    pub min_frames: u32,
    pub max_frames: u32,
}

/// Selected WASAPI initialization strategy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WasapiMode {
    /// `IAudioClient3::InitializeSharedAudioStream` at the negotiated low-latency period.
    SharedLowLatency { period_frames: u32 },
    /// Fallback to legacy `IAudioClient::Initialize` in shared mode.
    SharedLegacy { buffer_hns: i64 },
    /// Opt-in `AUDCLNT_SHAREMODE_EXCLUSIVE` event-driven mode.
    Exclusive { period_hns: i64 },
}

/// Negotiate the lowest valid `IAudioClient3` shared-mode period in frames.
pub fn negotiate_shared_period(
    _range: SharedPeriodRange,
    _target_frames: Option<u32>,
) -> Option<u32> {
    None
}

/// Select the WASAPI initialization mode given user settings, loopback constraints,
/// device period, and optional `IAudioClient3` shared period range.
pub fn negotiate_wasapi_mode(
    _exclusive_requested: bool,
    _is_loopback: bool,
    _device_min_period_hns: i64,
    _shared_range: Option<SharedPeriodRange>,
) -> WasapiMode {
    WasapiMode::SharedLegacy {
        buffer_hns: LEGACY_SHARED_BUFFER_HNS,
    }
}

/// Convert a frame period at `sample_rate` Hz to milliseconds.
pub fn period_frames_to_ms(_frames: u32, _sample_rate: u32) -> f64 {
    0.0
}
