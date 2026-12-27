//! Tier 1 tests for `obs_audio_monitoring::wasapi_period` (#6353 Stage B2).

use obs_audio_monitoring::wasapi_period::{
    LEGACY_SHARED_BUFFER_HNS, SharedPeriodRange, WasapiMode, negotiate_shared_period,
    negotiate_wasapi_mode, period_frames_to_ms,
};

#[test]
fn shared_period_picks_minimum_by_default() {
    let range = SharedPeriodRange {
        default_frames: 480,
        fundamental_frames: 48,
        min_frames: 96,
        max_frames: 960,
    };
    assert_eq!(negotiate_shared_period(range, None), Some(96));
    assert!((period_frames_to_ms(96, 48_000) - 2.0).abs() < 1e-6);
}

#[test]
fn shared_period_rounds_target_to_fundamental_and_clamps() {
    let range = SharedPeriodRange {
        default_frames: 480,
        fundamental_frames: 48,
        min_frames: 96,
        max_frames: 480,
    };
    assert_eq!(negotiate_shared_period(range, Some(32)), Some(96));
    assert_eq!(negotiate_shared_period(range, Some(100)), Some(144));
    assert_eq!(negotiate_shared_period(range, Some(1000)), Some(480));
}

#[test]
fn shared_period_rejects_invalid_ranges() {
    assert_eq!(
        negotiate_shared_period(
            SharedPeriodRange {
                default_frames: 480,
                fundamental_frames: 0,
                min_frames: 96,
                max_frames: 480,
            },
            None
        ),
        None
    );
    assert_eq!(
        negotiate_shared_period(
            SharedPeriodRange {
                default_frames: 480,
                fundamental_frames: 48,
                min_frames: 512,
                max_frames: 480,
            },
            None
        ),
        None
    );
}

#[test]
fn wasapi_mode_respects_exclusive_loopback_and_fallbacks() {
    let range = SharedPeriodRange {
        default_frames: 480,
        fundamental_frames: 48,
        min_frames: 128,
        max_frames: 480,
    };

    // Opt-in Exclusive mode on non-loopback capture with valid device period.
    assert_eq!(
        negotiate_wasapi_mode(true, false, 30_000, Some(range)),
        WasapiMode::Exclusive { period_hns: 30_000 }
    );

    // Loopback capture cannot use exclusive mode and must use standard shared
    // buffering rather than forcing IAudioClient3 minPeriod (#8110).
    assert_eq!(
        negotiate_wasapi_mode(true, true, 30_000, Some(range)),
        WasapiMode::SharedLegacy {
            buffer_hns: LEGACY_SHARED_BUFFER_HNS
        }
    );

    // Default shared mode (without explicit low-latency opt-in) must use standard
    // IAudioClient::Initialize buffering instead of forcing IAudioClient3 minPeriod (#8110).
    assert_eq!(
        negotiate_wasapi_mode(false, false, 0, Some(range)),
        WasapiMode::SharedLegacy {
            buffer_hns: LEGACY_SHARED_BUFFER_HNS
        }
    );

    // Without IAudioClient3, falls back cleanly to standard shared IAudioClient.
    assert_eq!(
        negotiate_wasapi_mode(false, false, 0, None),
        WasapiMode::SharedLegacy {
            buffer_hns: LEGACY_SHARED_BUFFER_HNS
        }
    );
}
