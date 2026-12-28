//! Tier 3 parity for the `wasapi_monitor` lifecycle core (#6800): the safe Rust
//! core against the unchanged `libobs/audio-monitoring/win32/wasapi-output.c.h`
//! over the same fake COM host (oracle/wasapi_output_windows.c).
//!
//! Both hosts record the same step vocabulary, so the two traces must be
//! identical call for call, and the monitor the scenario leaves behind must
//! have the same fields on both sides. One test runs every scenario in order:
//! the oracle keeps its state in file-scope statics, so no two scenarios may
//! run at once — and neither may this test and the probe's, which drives the
//! same statics through [`lock_oracle()`].

#![cfg(windows)]

use std::ffi::CStr;
use std::sync::{Mutex, MutexGuard};

use obs_audio_monitoring::pulse_monitor::DO_NOT_SELF_MONITOR;
use obs_audio_monitoring::wasapi_monitor;
use obs_audio_monitoring::wasapi_retry::Retry;
use obs_c_oracle::wasapi_output as oracle;

use super::wasapi_fake::{Fake, MonitorId, Source, SourceId};

/// `enum oracle_wasapi_scenario` in oracle/wasapi_output_host.h.
const CREATE_AND_DESTROY: i32 = 0;
const INIT_FAILS_AT_BUFFER_SIZE: i32 = 1;
const IGNORED_SELF_MONITOR: i32 = 2;
const NO_DEVICE_ID: i32 = 3;
const EXPLICIT_ENDPOINT_FAILS: i32 = 4;
const CREATE_RETRIES_ON_DEVICE_CHANGE: i32 = 5;
const RESET_RETRIES_ON_DEVICE_CHANGE: i32 = 6;
const CREATE_OPEN_FAILS_THEN_DEVICE_CHANGES: i32 = 7;

/// The oracle's trace, its knobs and its fake objects are file-scope statics in
/// `oracle/wasapi_output_windows.c`, shared by every gate that drives it. The
/// probe's parity test drives the same ones (`oracle_wasapi_trace()` is the one
/// sink both fill), so a test that keeps this lock for its whole length cannot
/// record into the other's trace.
pub(crate) static ORACLE_LOCK: Mutex<()> = Mutex::new(());

/// [`ORACLE_LOCK`], held for the length of a parity test. A failed assertion
/// poisons it; the next test then takes the guard through the poison rather
/// than failing on it, so it still reports its own result.
pub(crate) fn lock_oracle() -> MutexGuard<'static, ()> {
    ORACLE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The C's `FAILED(hr)` side.
const E_FAIL: i32 = -1;

/// The monitor a scenario leaves behind, as either side sees it.
#[derive(Debug, PartialEq, Eq)]
struct State {
    created: bool,
    sample_rate: u32,
    channels: u32,
    client: bool,
    render: bool,
    resampler: bool,
    ignored: bool,
    source_has_video: bool,
    callback: bool,
    registered: usize,
    stream_lost: bool,
    retry: Retry,
}

impl State {
    /// The state of a scenario that never built a monitor.
    const NONE: Self = Self {
        created: false,
        sample_rate: 0,
        channels: 0,
        client: false,
        render: false,
        resampler: false,
        ignored: false,
        source_has_video: false,
        callback: false,
        registered: 0,
        stream_lost: false,
        retry: Retry::NONE,
    };
}

/// The trace the oracle recorded, as owned strings.
pub(crate) fn c_trace() -> Vec<String> {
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

/// The fields of the monitor the oracle recorded.
fn c_state() -> State {
    let flag = |value: i32| value != 0;
    State {
        created: flag(unsafe { oracle::oracle_wasapi_created() }),
        sample_rate: u32::try_from(unsafe { oracle::oracle_wasapi_sample_rate() }).unwrap_or(0),
        channels: u32::try_from(unsafe { oracle::oracle_wasapi_channels() }).unwrap_or(0),
        client: flag(unsafe { oracle::oracle_wasapi_has_client() }),
        render: flag(unsafe { oracle::oracle_wasapi_has_render() }),
        resampler: flag(unsafe { oracle::oracle_wasapi_has_resampler() }),
        ignored: flag(unsafe { oracle::oracle_wasapi_ignored() }),
        source_has_video: flag(unsafe { oracle::oracle_wasapi_source_has_video() }),
        callback: flag(unsafe { oracle::oracle_wasapi_callback_added() }),
        registered: usize::try_from(unsafe { oracle::oracle_wasapi_registered() }).unwrap_or(0),
        stream_lost: flag(unsafe { oracle::oracle_wasapi_stream_lost() }),
        retry: Retry {
            wait_ns: u64::try_from(unsafe { oracle::oracle_wasapi_retry_wait() }).unwrap_or(0),
            at_ns: u64::try_from(unsafe { oracle::oracle_wasapi_retry_at() }).unwrap_or(0),
        },
    }
}

/// The fields of the fake host's monitor, as [`State`].
fn fake_state(fake: &Fake, monitor: MonitorId, source: SourceId) -> State {
    let m = fake.monitor(monitor);
    State {
        created: true,
        sample_rate: m.sample_rate,
        channels: m.channels,
        client: m.client,
        render: m.render,
        resampler: m.resampler,
        ignored: m.ignore,
        source_has_video: m.source_has_video,
        callback: fake.source(source).callback,
        registered: fake.registered.len(),
        stream_lost: m.stream_lost,
        retry: m.retry,
    }
}

/// Runs a scenario on the C and on the core and asserts they agree.
fn agree(scenario: i32, trace: &[&str], state: State) {
    unsafe { oracle::oracle_wasapi_run(scenario) };
    let c = c_trace();
    let c_owned: Vec<String> = trace.iter().map(|event| (*event).to_owned()).collect();
    assert_eq!(c, c_owned, "scenario {scenario}: the call order differs");
    assert_eq!(c_state(), state, "scenario {scenario}: the state differs");
}

/// The monitoring device id the oracle's last endpoint open was given.
fn c_opened_device_id() -> Vec<u8> {
    // SAFETY: the oracle returns its static, NUL-terminated record.
    unsafe { CStr::from_ptr(oracle::oracle_wasapi_opened_device_id()) }
        .to_bytes()
        .to_vec()
}

#[test]
fn the_c_and_the_core_agree_on_every_lifecycle_scenario() {
    let _oracle = lock_oracle();

    // 0: a monitor is created, reset (a second init, then the old state freed)
    // and destroyed, in one trace on both sides.
    let mut fake = Fake::new();
    let source = fake.add_source(Source::default());
    let monitor = wasapi_monitor::create(&mut fake, source).expect("init succeeds");
    wasapi_monitor::reset(&mut fake, monitor);
    let state = fake_state(&fake, monitor, source);
    wasapi_monitor::destroy(&mut fake, Some(monitor));
    let trace: Vec<&str> = fake.trace.clone();
    agree(CREATE_AND_DESTROY, &trace, state);

    // 1: the resampler is built and `GetBufferSize()` fails; the monitor is
    // kept without a client, waiting one second for the playback path.
    let mut fake = Fake::new();
    fake.buffer_size = E_FAIL;
    let source = fake.add_source(Source::default());
    let monitor = wasapi_monitor::create(&mut fake, source).expect("the monitor waits");
    let state = fake_state(&fake, monitor, source);
    wasapi_monitor::destroy(&mut fake, Some(monitor));
    let trace: Vec<&str> = fake.trace.clone();
    agree(INIT_FAILS_AT_BUFFER_SIZE, &trace, state);

    // 2: a self-monitoring source on the monitored device: the monitor is
    // registered and ignored, and nothing opens WASAPI.
    let mut fake = Fake::new();
    let source = fake.add_source(Source {
        output_flags: DO_NOT_SELF_MONITOR,
        settings_device_id: Some(b"default"),
        ..Source::default()
    });
    let monitor = wasapi_monitor::create(&mut fake, source).expect("init succeeds");
    let state = fake_state(&fake, monitor, source);
    wasapi_monitor::destroy(&mut fake, Some(monitor));
    let trace: Vec<&str> = fake.trace.clone();
    agree(IGNORED_SELF_MONITOR, &trace, state);

    // 3: no monitoring device id: the init refuses, the C frees the stack
    // monitor and returns NULL.
    let mut fake = Fake::new();
    fake.device_id = None;
    let source = fake.add_source(Source::default());
    assert_eq!(wasapi_monitor::create(&mut fake, source), None);
    let trace: Vec<&str> = fake.trace.clone();
    agree(NO_DEVICE_ID, &trace, State::NONE);

    // 4: an explicit endpoint cannot be opened at create: the monitor waits
    // for that endpoint, with no fallback to the default, and is registered.
    let mut fake = Fake::new();
    fake.device_id = Some(b"speaker-id");
    fake.device = E_FAIL;
    let source = fake.add_source(Source::default());
    let monitor = wasapi_monitor::create(&mut fake, source).expect("the monitor waits");
    let state = fake_state(&fake, monitor, source);
    wasapi_monitor::destroy(&mut fake, Some(monitor));
    let trace: Vec<&str> = fake.trace.clone();
    agree(EXPLICIT_ENDPOINT_FAILS, &trace, state);

    // 5: Start() changes the monitoring device while the first monitor is
    // opening; its stale registration is rejected, the candidate is freed and
    // the retry opens and registers the new device.
    let mut fake = Fake::new();
    fake.device_id = Some(b"speaker-id");
    fake.change_device_at("start", Some(b"new-device"));
    let source = fake.add_source(Source::default());
    let monitor = wasapi_monitor::create(&mut fake, source).expect("the retry succeeds");
    let state = fake_state(&fake, monitor, source);
    wasapi_monitor::destroy(&mut fake, Some(monitor));
    let trace: Vec<&str> = fake.trace.clone();
    agree(CREATE_RETRIES_ON_DEVICE_CHANGE, &trace, state);
    assert_eq!(c_opened_device_id(), b"new-device");
    assert_eq!(
        fake.opened_ids,
        vec![
            Some(b"speaker-id".to_vec()),
            Some(b"new-device".to_vec()),
        ]
    );

    // 6: the device changes while reset's Start() opens its replacement; the
    // stale candidate is freed after the lock is released, then the new monitor
    // is installed for the new device.
    let mut fake = Fake::new();
    fake.device_id = Some(b"speaker-id");
    let source = fake.add_source(Source::default());
    let monitor = wasapi_monitor::create(&mut fake, source).expect("init succeeds");
    fake.clear_trace();
    fake.opened_ids.clear();
    fake.change_device_at("start", Some(b"new-device"));
    wasapi_monitor::reset(&mut fake, monitor);
    let state = fake_state(&fake, monitor, source);
    wasapi_monitor::destroy(&mut fake, Some(monitor));
    let trace: Vec<&str> = fake.trace.clone();
    agree(RESET_RETRIES_ON_DEVICE_CHANGE, &trace, state);
    assert_eq!(c_opened_device_id(), b"new-device");
    assert_eq!(
        fake.opened_ids,
        vec![
            Some(b"speaker-id".to_vec()),
            Some(b"new-device".to_vec()),
        ]
    );

    // 7: the first device open fails while the device changes; the stale
    // failure is discarded without a retry wait and the new device succeeds.
    let mut fake = Fake::new();
    fake.device_id = Some(b"speaker-id");
    fake.endpoint_results.push_back(E_FAIL);
    fake.change_device_at("get_device", Some(b"new-device"));
    let source = fake.add_source(Source::default());
    let monitor = wasapi_monitor::create(&mut fake, source).expect("the retry succeeds");
    let state = fake_state(&fake, monitor, source);
    wasapi_monitor::destroy(&mut fake, Some(monitor));
    let trace: Vec<&str> = fake.trace.clone();
    agree(CREATE_OPEN_FAILS_THEN_DEVICE_CHANGES, &trace, state);
    assert_eq!(c_opened_device_id(), b"new-device");
    assert_eq!(fake.opened_ids, vec![Some(b"new-device".to_vec())]);
}
