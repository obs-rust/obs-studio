//! Tier 1 tests for `obs_audio_monitoring::wasapi_probe`: how the Windows
//! monitor's shared stream is initialised
//! (`libobs/audio-monitoring/win32/wasapi-output-probe.c.h`, #6800, unit B).
//! The Tier 3 parity test compares the same step against the C reference.

use obs_audio_monitoring::wasapi_period::LEGACY_SHARED_BUFFER_HNS;
use obs_audio_monitoring::wasapi_probe;

use super::wasapi_probe_fake::{E_FAIL, Fake};

/// A shorter buffer can be smaller than one block of the source, and then
/// nothing plays (#8000).
#[test]
fn the_stream_gets_a_one_second_buffer() {
    let mut fake = Fake::new();

    assert!(wasapi_probe::initialize_stream(&mut fake));

    assert_eq!(fake.trace, vec!["initialize_stream"]);
    assert_eq!(fake.legacy_duration, LEGACY_SHARED_BUFFER_HNS);
    assert_eq!(LEGACY_SHARED_BUFFER_HNS, 10_000_000);
}

#[test]
fn a_failure_is_logged_unless_the_monitor_is_retrying() {
    let mut fake = Fake::new();
    fake.legacy_hr = E_FAIL;

    assert!(!wasapi_probe::initialize_stream(&mut fake));
    assert_eq!(fake.trace, vec!["initialize_stream", "log"]);
    assert_eq!(fake.logs, vec![E_FAIL]);

    fake.retrying = true;
    assert!(!wasapi_probe::initialize_stream(&mut fake));
    assert_eq!(fake.logs.len(), 1);
}
