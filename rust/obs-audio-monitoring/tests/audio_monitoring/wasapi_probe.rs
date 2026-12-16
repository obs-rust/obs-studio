//! Tier 1 tests for `obs_audio_monitoring::wasapi_probe`: the `IAudioClient3`
//! low-latency probe of
//! `libobs/audio-monitoring/win32/wasapi-output-probe.c.h` (#6800, unit B).
//!
//! Each test drives the fake host (`wasapi_probe_fake.rs`) and asserts the C's
//! branch order, the line it logs and the arguments the two `Initialize()`
//! calls were given. The Tier 3 parity test compares the same scenarios against
//! the unchanged C original.

use obs_audio_monitoring::wasapi_period::LEGACY_SHARED_BUFFER_HNS;
use obs_audio_monitoring::wasapi_probe::{self, Log};

use super::wasapi_probe_fake::{E_FAIL, Fake};

#[test]
fn without_client3_the_legacy_initialize_is_the_only_one() {
    let mut fake = Fake::new();
    fake.has_client3 = false;

    assert!(wasapi_probe::initialize_stream(&mut fake));

    // The whole block is skipped: no period query, no shared stream, and the
    // legacy Initialize() is the only stream initialisation.
    assert_eq!(fake.trace, vec!["query_client3", "initialize_stream"]);
    assert!(fake.logs.is_empty());
    assert_eq!(fake.shared_period, 0);
    assert_eq!(fake.legacy_duration, LEGACY_SHARED_BUFFER_HNS);
}

#[test]
fn the_minimum_period_opens_the_shared_stream() {
    let mut fake = Fake::new();
    fake.engine_min_period(240);
    fake.shared_hr = 0;

    assert!(wasapi_probe::initialize_stream(&mut fake));

    // The line is logged before the release, and the legacy Initialize() is
    // skipped: the stream is already open.
    assert_eq!(
        fake.trace,
        vec![
            "query_client3",
            "get_shared_mode_engine_period",
            "initialize_shared_audio_stream",
            "log",
            "release_client3",
        ]
    );
    assert_eq!(
        fake.logs,
        vec![Log::LowLatency {
            period_frames: 240,
            sample_rate: 48_000,
        }]
    );
    assert_eq!(fake.shared_period, 240);
    assert_eq!(fake.legacy_duration, 0);
}

#[test]
fn the_success_line_reads_the_device_rate() {
    let mut fake = Fake::new();
    fake.engine_min_period(240);
    fake.shared_hr = 0;
    fake.sample_rate = 44_100;

    assert!(wasapi_probe::initialize_stream(&mut fake));

    assert_eq!(
        fake.logs,
        vec![Log::LowLatency {
            period_frames: 240,
            sample_rate: 44_100,
        }]
    );
}

#[test]
fn a_failed_engine_period_query_falls_back() {
    let mut fake = Fake::new();
    fake.engine_min_period(240);
    fake.engine_period.0 = E_FAIL;

    assert!(wasapi_probe::initialize_stream(&mut fake));

    // The minimum period arrived as 240, but the failed call makes the range
    // unusable. The interface is still released before the fallback.
    assert_eq!(
        fake.trace,
        vec![
            "query_client3",
            "get_shared_mode_engine_period",
            "release_client3",
            "initialize_stream",
        ]
    );
    assert!(fake.logs.is_empty());
    assert_eq!(fake.shared_period, 0);
    assert_eq!(fake.legacy_duration, LEGACY_SHARED_BUFFER_HNS);
}

#[test]
fn a_zero_minimum_period_is_not_usable() {
    let mut fake = Fake::new();
    fake.engine_min_period(0);

    assert!(wasapi_probe::initialize_stream(&mut fake));

    // Same path as a failed query: the engine reported no minimum, so there is
    // no period to open the shared stream at.
    assert_eq!(
        fake.trace,
        vec![
            "query_client3",
            "get_shared_mode_engine_period",
            "release_client3",
            "initialize_stream",
        ]
    );
    assert!(fake.logs.is_empty());
    assert_eq!(fake.shared_period, 0);
    assert_eq!(fake.legacy_duration, LEGACY_SHARED_BUFFER_HNS);
}

#[test]
fn a_failed_shared_stream_falls_back() {
    let mut fake = Fake::new();
    fake.engine_min_period(240);
    fake.shared_hr = E_FAIL;

    assert!(wasapi_probe::initialize_stream(&mut fake));

    // The shared stream refused the minimum period, so the probe falls back
    // rather than failing, and the release still happens first.
    assert_eq!(
        fake.trace,
        vec![
            "query_client3",
            "get_shared_mode_engine_period",
            "initialize_shared_audio_stream",
            "release_client3",
            "initialize_stream",
        ]
    );
    assert!(fake.logs.is_empty());
    assert_eq!(fake.shared_period, 240);
    assert_eq!(fake.legacy_duration, LEGACY_SHARED_BUFFER_HNS);
}

#[test]
fn a_failed_legacy_initialize_is_reported() {
    let mut fake = Fake::new();
    fake.has_client3 = false;
    fake.legacy_hr = E_FAIL;

    assert!(!wasapi_probe::initialize_stream(&mut fake));

    // The fallback's failure is the only line this path logs, and it is the
    // last step: the interface was never handed out.
    assert_eq!(
        fake.trace,
        vec!["query_client3", "initialize_stream", "log"]
    );
    assert_eq!(fake.logs, vec![Log::InitializeFailed { hr: E_FAIL }]);
    assert_eq!(fake.legacy_duration, LEGACY_SHARED_BUFFER_HNS);
}

#[test]
fn a_failed_legacy_initialize_after_a_release_is_reported() {
    let mut fake = Fake::new();
    fake.engine_min_period(240);
    fake.legacy_hr = E_FAIL;

    assert!(!wasapi_probe::initialize_stream(&mut fake));

    // Every path that got the interface gives it back before the fallback, and
    // the failed fallback logs `Failed to initialize:` last. The minimum period
    // is usable, so the shared stream is attempted first and refused.
    assert_eq!(
        fake.trace,
        vec![
            "query_client3",
            "get_shared_mode_engine_period",
            "initialize_shared_audio_stream",
            "release_client3",
            "initialize_stream",
            "log",
        ]
    );
    assert_eq!(fake.logs, vec![Log::InitializeFailed { hr: E_FAIL }]);
    assert_eq!(fake.legacy_duration, LEGACY_SHARED_BUFFER_HNS);
}
