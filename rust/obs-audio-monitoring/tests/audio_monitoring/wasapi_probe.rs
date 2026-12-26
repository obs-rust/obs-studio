//! Tier 1 tests for `obs_audio_monitoring::wasapi_probe`: how the Windows
//! monitor's shared stream is initialised
//! (`libobs/audio-monitoring/win32/wasapi-output-probe.c.h`, #6800, unit B).
//!
//! Each test drives the fake host (`wasapi_probe_fake.rs`) and asserts the
//! steps, the line it logs and the arguments the two `Initialize()` calls were
//! given. The Tier 3 parity test compares the same scenarios against the C
//! reference.

use obs_audio_monitoring::wasapi_period::LEGACY_SHARED_BUFFER_HNS;
use obs_audio_monitoring::wasapi_probe::{self, Log};

use super::wasapi_probe_fake::{E_FAIL, Fake};

/// The buffer of an `IAudioClient3` stream follows its period and can be
/// smaller than one block of the source, so the monitor never asks for one
/// (#8000).
#[test]
fn an_endpoint_with_a_short_period_still_gets_the_one_second_buffer() {
    for min_frames in [0, 48, 128, 240, 480] {
        let mut fake = Fake::new();
        fake.engine_min_period(min_frames);
        fake.shared_hr = 0;

        assert!(wasapi_probe::initialize_stream(&mut fake));

        assert_eq!(fake.trace, vec!["initialize_stream"], "{min_frames}");
        assert!(fake.logs.is_empty());
        assert_eq!(fake.shared_period, 0);
        assert_eq!(fake.legacy_duration, LEGACY_SHARED_BUFFER_HNS);
    }
}

#[test]
fn an_endpoint_without_client3_gets_the_one_second_buffer() {
    let mut fake = Fake::new();
    fake.has_client3 = false;

    assert!(wasapi_probe::initialize_stream(&mut fake));

    assert_eq!(fake.trace, vec!["initialize_stream"]);
    assert!(fake.logs.is_empty());
    assert_eq!(fake.legacy_duration, LEGACY_SHARED_BUFFER_HNS);
}

#[test]
fn a_failed_initialize_is_reported() {
    let mut fake = Fake::new();
    fake.engine_min_period(240);
    fake.shared_hr = 0;
    fake.legacy_hr = E_FAIL;

    assert!(!wasapi_probe::initialize_stream(&mut fake));

    assert_eq!(fake.trace, vec!["initialize_stream", "log"]);
    assert_eq!(fake.logs, vec![Log::InitializeFailed { hr: E_FAIL }]);
    assert_eq!(fake.legacy_duration, LEGACY_SHARED_BUFFER_HNS);
}
