//! Windows WASAPI low-latency (`IAudioClient3`) and Exclusive Mode negotiation (#6353, #8110).

/// Legacy WASAPI shared-mode buffer duration in 100-ns units (1 second for monitoring).
pub const LEGACY_SHARED_BUFFER_HNS: i64 = 10_000_000;

/// Standard WASAPI shared-mode capture buffer duration in 100-ns units (5 seconds,
/// matching `BUFFER_TIME_100NS` in `plugins/win-wasapi/win-wasapi.cpp.hpp`).
pub const CAPTURE_SHARED_BUFFER_HNS: i64 = 50_000_000;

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
    /// Opt-in `IAudioClient3::InitializeSharedAudioStream` at the negotiated low-latency period.
    SharedLowLatency { period_frames: u32 },
    /// Standard `IAudioClient::Initialize` in shared mode.
    SharedLegacy { buffer_hns: i64 },
    /// Opt-in `AUDCLNT_SHAREMODE_EXCLUSIVE` event-driven mode.
    Exclusive { period_hns: i64 },
}

/// Options controlling WASAPI stream initialization strategy (#8110).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WasapiModeOptions {
    pub exclusive_requested: bool,
    pub low_latency_shared_requested: bool,
    pub legacy_shared_mode: bool,
    pub is_loopback: bool,
    pub device_min_period_hns: i64,
    pub shared_range: Option<SharedPeriodRange>,
    pub legacy_buffer_hns: i64,
}

/// Negotiate the lowest valid `IAudioClient3` shared-mode period in frames.
pub fn negotiate_shared_period(
    range: SharedPeriodRange,
    target_frames: Option<u32>,
) -> Option<u32> {
    if range.fundamental_frames == 0 || range.min_frames == 0 || range.min_frames > range.max_frames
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

/// Select the WASAPI initialization mode from explicit options (#8110).
///
/// Standard shared buffering (`WasapiMode::SharedLegacy`) is the default so
/// capture drivers and APOs are not forced down to `IAudioClient3` `minPeriod`
/// unless the user explicitly opts in via `low_latency_shared_requested`.
/// Both `legacy_shared_mode` and loopback streams always use standard shared
/// buffering.
pub fn negotiate_wasapi_mode_with_options(opts: WasapiModeOptions) -> WasapiMode {
    if !opts.legacy_shared_mode && !opts.is_loopback {
        if opts.exclusive_requested && opts.device_min_period_hns > 0 {
            return WasapiMode::Exclusive {
                period_hns: opts.device_min_period_hns,
            };
        }

        if opts.low_latency_shared_requested
            && let Some(range) = opts.shared_range
            && let Some(period_frames) = negotiate_shared_period(range, None)
        {
            return WasapiMode::SharedLowLatency { period_frames };
        }
    }

    WasapiMode::SharedLegacy {
        buffer_hns: opts.legacy_buffer_hns,
    }
}

/// Select the WASAPI initialization mode given user settings, loopback constraints,
/// device period, and optional `IAudioClient3` shared period range.
///
/// Without explicit opt-in to low-latency shared mode, non-exclusive streams
/// default to standard shared buffering (`WasapiMode::SharedLegacy`) (#8110).
pub fn negotiate_wasapi_mode(
    exclusive_requested: bool,
    is_loopback: bool,
    device_min_period_hns: i64,
    shared_range: Option<SharedPeriodRange>,
) -> WasapiMode {
    negotiate_wasapi_mode_with_options(WasapiModeOptions {
        exclusive_requested,
        low_latency_shared_requested: false,
        legacy_shared_mode: false,
        is_loopback,
        device_min_period_hns,
        shared_range,
        legacy_buffer_hns: LEGACY_SHARED_BUFFER_HNS,
    })
}

/// Convert a frame period at `sample_rate` Hz to milliseconds.
pub fn period_frames_to_ms(frames: u32, sample_rate: u32) -> f64 {
    if sample_rate == 0 {
        return 0.0;
    }
    (f64::from(frames) * 1000.0) / f64::from(sample_rate)
}
