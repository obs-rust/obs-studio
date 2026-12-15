//! Tier 3 parity for the Windows WASAPI audio monitor's `IAudioClient3`
//! low-latency probe (#6800, unit B): the safe Rust core against the unchanged
//! `libobs/audio-monitoring/win32/wasapi-output.c.h` over the same fake COM
//! host (oracle/wasapi_output_windows.c).
//!
//! The extraction's test pins the C's own branches, scenario by scenario: what
//! `audio_monitor_init_wasapi()` returns, the probe's steps in the order it
//! takes them, the one line it logs and the two `Initialize()` arguments. The
//! port's test then runs the same scenarios through the core and requires the
//! same trace and the same line.
//!
//! One test runs every scenario in order: the oracle keeps its state in
//! file-scope statics, so no two scenarios may run at once.

#![cfg(windows)]

use std::ffi::CStr;

use obs_c_oracle::wasapi_output as oracle;

/// What one probe run did, as either side sees it.
#[derive(Debug, PartialEq, Eq)]
struct Probe {
    /// What `audio_monitor_init_wasapi()` returned.
    initialized: bool,
    /// The probe's steps, in the order they were taken.
    trace: Vec<String>,
    /// The formatted line the probe logged, `""` when it logged none.
    log: String,
    /// The frames `InitializeSharedAudioStream()` was given, 0 when the probe
    /// never made that call.
    shared_period: u32,
    /// The duration the legacy `Initialize()` was given, 0 when the probe never
    /// made that call.
    legacy_duration: i64,
}

/// The trace the oracle recorded, as owned strings.
fn c_trace() -> Vec<String> {
    let len = unsafe { oracle::oracle_wasapi_trace_len() };
    (0..len)
        .map(|index| {
            // SAFETY: the oracle returns a NUL-terminated literal for every
            // index below the length it just reported.
            unsafe { CStr::from_ptr(oracle::oracle_wasapi_trace_at(index)) }
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

/// One probe scenario, run on the unchanged C.
fn c_probe(scenario: i32) -> Probe {
    unsafe { oracle::oracle_wasapi_probe_run(scenario) };
    // SAFETY: the oracle's log buffer is NUL-terminated.
    let log = unsafe { CStr::from_ptr(oracle::oracle_wasapi_probe_log()) }
        .to_string_lossy()
        .into_owned();
    Probe {
        initialized: unsafe { oracle::oracle_wasapi_probe_initialized() } != 0,
        trace: c_trace(),
        log: shipped(&log),
        shared_period: unsafe { oracle::oracle_wasapi_probe_shared_period() },
        legacy_duration: unsafe { oracle::oracle_wasapi_probe_legacy_duration() },
    }
}

/// The oracle renames `audio_monitor_init_wasapi()` away so the C reference
/// can link next to the Rust shims, and the C logs with `__FUNCTION__`, so the
/// text it formats carries the oracle's name. The shipped file logs the same
/// line under the real name; undoing the rename is the whole difference.
fn shipped(text: &str) -> String {
    text.replace(
        "oracle_wasapi_audio_monitor_init_wasapi",
        "audio_monitor_init_wasapi",
    )
}

/// The 1 s the C's legacy `Initialize()` asks for, in 100-ns units.
const LEGACY_HNS: i64 = 10_000_000;

/// One scenario's pinned answer, named for the failure message: what the C's
/// `audio_monitor_init_wasapi()` returned, the steps in the order it takes
/// them, the line it logged and the two `Initialize()` arguments.
fn pinned(scenario: i32, name: &str, expected: Probe) {
    assert_eq!(c_probe(scenario), expected, "{name}");
}

/// 0: the engine's minimum period is 240 frames and the shared stream opens at
/// it. The log comes before the release, and the legacy Initialize() is
/// skipped.
fn low_latency() {
    pinned(
        oracle::PROBE_LOW_LATENCY,
        "LOW_LATENCY",
        Probe {
            initialized: true,
            trace: vec![
                "query_client3",
                "get_shared_mode_engine_period",
                "initialize_shared_audio_stream",
                "log",
                "release_client3",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            log: String::from(
                "[audio monitoring: 'source'] audio_monitor_init_wasapi: initialized \
                 low-latency WASAPI shared stream (240 frames @ 48000 Hz)",
            ),
            shared_period: 240,
            legacy_duration: 0,
        },
    );
}

/// 1: QueryInterface() has no IAudioClient3, so the probe skips the whole
/// block: no period query, no shared stream, and the legacy Initialize() is the
/// only stream initialisation.
fn no_client3() {
    pinned(
        oracle::PROBE_NO_CLIENT3,
        "NO_CLIENT3",
        Probe {
            initialized: true,
            trace: vec!["query_client3", "initialize_stream"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
            log: String::new(),
            shared_period: 0,
            legacy_duration: LEGACY_HNS,
        },
    );
}

/// 2: GetSharedModeEnginePeriod() fails, so the minimum period is not usable
/// even though it arrived as 240. The interface is still released before the
/// fallback.
fn engine_period_fails() {
    pinned(
        oracle::PROBE_ENGINE_PERIOD_FAILS,
        "ENGINE_PERIOD_FAILS",
        Probe {
            initialized: true,
            trace: vec![
                "query_client3",
                "get_shared_mode_engine_period",
                "release_client3",
                "initialize_stream",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            log: String::new(),
            shared_period: 0,
            legacy_duration: LEGACY_HNS,
        },
    );
}

/// 3: the engine reports a minimum period of 0, which the C refuses as
/// unusable: the same path as a failed query.
fn no_min_period() {
    pinned(
        oracle::PROBE_NO_MIN_PERIOD,
        "NO_MIN_PERIOD",
        Probe {
            initialized: true,
            trace: vec![
                "query_client3",
                "get_shared_mode_engine_period",
                "release_client3",
                "initialize_stream",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            log: String::new(),
            shared_period: 0,
            legacy_duration: LEGACY_HNS,
        },
    );
}

/// 4: the shared stream refuses the minimum period. The probe falls back rather
/// than failing, and the release still happens before the fallback.
fn shared_stream_fails() {
    pinned(
        oracle::PROBE_SHARED_STREAM_FAILS,
        "SHARED_STREAM_FAILS",
        Probe {
            initialized: true,
            trace: vec![
                "query_client3",
                "get_shared_mode_engine_period",
                "initialize_shared_audio_stream",
                "release_client3",
                "initialize_stream",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            log: String::new(),
            shared_period: 240,
            legacy_duration: LEGACY_HNS,
        },
    );
}

/// 5: the legacy Initialize() fails last, so the probe logs
/// `Failed to initialize:` with its HRESULT and the init reports failure.
fn legacy_fails() {
    pinned(
        oracle::PROBE_LEGACY_FAILS,
        "LEGACY_FAILS",
        Probe {
            initialized: false,
            trace: vec![
                "query_client3",
                "get_shared_mode_engine_period",
                "release_client3",
                "initialize_stream",
                "log",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            log: String::from(
                "[audio monitoring: 'source'] audio_monitor_init_wasapi: \
                 Failed to initialize: 80004005",
            ),
            shared_period: 0,
            legacy_duration: LEGACY_HNS,
        },
    );
}

#[test]
fn the_probe_takes_every_branch_in_c_order() {
    // One test, the six scenarios one after another: the oracle keeps its state
    // in file-scope statics, so no two scenarios may run at once.
    low_latency();
    no_client3();
    engine_period_fails();
    no_min_period();
    shared_stream_fails();
    legacy_fails();
}
