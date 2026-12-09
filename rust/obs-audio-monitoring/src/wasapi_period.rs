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
    range: SharedPeriodRange,
    target_frames: Option<u32>,
) -> Option<u32> {
    if range.fundamental_frames == 0
        || range.min_frames == 0
        || range.min_frames > range.max_frames
    {
        return None;
    }

    let Some(target) = target_frames else {
        return Some(range.min_frames);
    };

    if target <= range.min_frames {
        return Some(range.min_frames);
    }
    if target >= range.max_frames {
        return Some(range.max_frames);
    }

    let f = range.fundamental_frames;
    let rounded = target.div_ceil(f).saturating_mul(f);
    Some(rounded.clamp(range.min_frames, range.max_frames))
}

/// Select the WASAPI initialization mode given user settings, loopback constraints,
/// device period, and optional `IAudioClient3` shared period range.
pub fn negotiate_wasapi_mode(
    exclusive_requested: bool,
    is_loopback: bool,
    device_min_period_hns: i64,
    shared_range: Option<SharedPeriodRange>,
) -> WasapiMode {
    if exclusive_requested && !is_loopback && device_min_period_hns > 0 {
        return WasapiMode::Exclusive {
            period_hns: device_min_period_hns,
        };
    }

    if let Some(range) = shared_range
        && let Some(period_frames) = negotiate_shared_period(range, None)
    {
        return WasapiMode::SharedLowLatency { period_frames };
    }

    WasapiMode::SharedLegacy {
        buffer_hns: LEGACY_SHARED_BUFFER_HNS,
    }
}

/// Convert a frame period at `sample_rate` Hz to milliseconds.
pub fn period_frames_to_ms(frames: u32, sample_rate: u32) -> f64 {
    if sample_rate == 0 {
        return 0.0;
    }
    (f64::from(frames) * 1000.0) / f64::from(sample_rate)
}
