//! Tier 3 parity: the Rust port of
//! `libobs/audio-monitoring/pulse/pulseaudio-output.c.h` against the original
//! C (oracle/pulse_output_posix.c), both over one fake libobs
//! (oracle/pulse_output_adapter_posix.c) and one fake libpulse server
//! (oracle/pulse_wrapper_shim.c). The C reaches them through its adapter, the
//! Rust host (`ffi::pulse_output::Adapter`) directly, with
//! `pulse_output_oracle_libobs` as its libobs.
//!
//! A scenario resets the fake libobs core, the queue and wrapper statics and
//! the fake server, builds a source with fixed flags,
//! name and device setting, runs one side, takes the trace of every libpulse
//! call it made, then repeats the same fixture for the other side and
//! compares the traces and return values. Both sides therefore have to make
//! the same server calls, in the same order, with the same arguments:
//! server and sink queries, stream creation, flags, buffer attributes,
//! subscriptions, resampling setup and teardown, and the reconnect path a
//! sink event queues. They also have to log the same lines, with the same
//! level and the same format, which a log handler gets.
//!
//! The Tier 3 oracle compiles the C reference (oracle/pulse_output_posix.c)
//! into itself through the shared adapter translation unit; this file is what
//! compares the two implementations over one fake server.
//!
//! Intentional difference from the original C, made in the C reference too:
//! `audio_monitor_destroy()` takes the monitor off the list before it frees
//! it, so no sink event opens it again in between (#7866).
//! `test_pulse_monitor_teardown` covers it.
//!
//! And a second one, in both too: a new monitor looks once, when it is listed,
//! whether its sink changed since the stream was opened (#7931). The same test
//! covers it.
//!
//! And a third: the operations `pa_stream_cork()` and
//! `pa_stream_set_buffer_attr()` return are released at once, where the
//! original C leaked them (#7888). `cork_and_buffer_attr_operations_are_released`
//! covers it.

use std::ffi::{CStr, CString, c_int};
use std::ptr;

use obs_audio_monitoring::pulse_monitor::DO_NOT_SELF_MONITOR;
use obs_audio_monitoring::pulse_output::Host;
use obs_audio_monitoring::pulse_stream_flags::SUBSCRIPTION_EVENT_REMOVE;
use obs_c_oracle::pulse_output as c;
use obs_c_oracle::pulse_output::{
    oracle_audio_monitor_create, oracle_audio_monitor_destroy, oracle_audio_monitor_reset,
    oracle_audio_monitor_reset_finish, oracle_pulse_output_adapter_reset,
    oracle_pulse_output_fire_audio, oracle_pulse_output_host_reset, oracle_pulse_output_run_queue,
    oracle_pulse_output_set_monitoring_device, oracle_pulse_output_set_time,
    oracle_pulse_output_source_free, oracle_pulse_output_source_new,
    oracle_pulse_output_source_set, oracle_pulse_shim_fire_sink_event,
    oracle_pulse_shim_fire_stream_state, oracle_pulse_shim_set_timing,
    oracle_pulse_shim_set_write_limit, take_log,
};
use obs_c_oracle::pulse_wrapper::{Knob, oracle_pulse_reset, oracle_pulse_shim_reset, take_trace};

use proptest::prelude::*;

use super::pulse_output_oracle_libobs as rust;

/// Both sides drive the shared fake libpulse and the adapter's file-scope
/// queue, so one scenario runs at a time. On Linux and FreeBSD,
/// `pulse_context_parity` drives the same fake libpulse and oracle statics
/// under its own lock, so this takes that one too (as
/// `pulse_enum_devices_parity` does).
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn serial() -> (
    std::sync::MutexGuard<'static, ()>,
    std::sync::MutexGuard<'static, ()>,
) {
    let own = SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    (own, super::pulse_context_parity::serial())
}

#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Puts the fake host, the adapter's queue and the fake server back to a
/// clean fixture with the given knobs.
fn start_fixture(monitoring_device: &CStr, knobs: &[(Knob, c_int)]) {
    // SAFETY: single-threaded test; no live monitor, queue or context.
    unsafe {
        oracle_pulse_output_adapter_reset();
        oracle_pulse_output_host_reset();
        oracle_pulse_reset();
        oracle_pulse_shim_reset();
        oracle_pulse_output_set_monitoring_device(monitoring_device.as_ptr());
        for &(knob, value) in knobs {
            obs_c_oracle::pulse_wrapper::oracle_pulse_shim_set(knob.index(), value);
        }
    }
}

/// Runs one source fixture on both sides and asserts that they made the same
/// libpulse calls and returned the same value.
fn compare<T>(
    flags: u32,
    name: &CStr,
    device_id: &CStr,
    monitoring_device: &CStr,
    knobs: &[(Knob, c_int)],
    reference: impl FnOnce(*mut core::ffi::c_void) -> T,
    port: impl FnOnce(*mut core::ffi::c_void) -> T,
) -> T
where
    T: PartialEq + std::fmt::Debug,
{
    compare_with_hook(
        flags,
        name,
        device_id,
        monitoring_device,
        knobs,
        None,
        reference,
        port,
    )
}

/// `compare`, optionally installing a one-shot hook at the first stream
/// connection on each side after the fixture is reset.
#[allow(clippy::too_many_arguments)] // `compare` plus the optional connect hook
fn compare_with_hook<T>(
    flags: u32,
    name: &CStr,
    device_id: &CStr,
    monitoring_device: &CStr,
    knobs: &[(Knob, c_int)],
    connect_hook: Option<unsafe extern "C" fn()>,
    reference: impl FnOnce(*mut core::ffi::c_void) -> T,
    port: impl FnOnce(*mut core::ffi::c_void) -> T,
) -> T
where
    T: PartialEq + std::fmt::Debug,
{
    let _serial = serial();

    // SAFETY: single-threaded test; the source is freed after each trace.
    unsafe {
        start_fixture(monitoring_device, knobs);
        obs_c_oracle::pulse_wrapper::oracle_pulse_shim_set_connect_hook(connect_hook);
        let source = oracle_pulse_output_source_new(flags, name.as_ptr(), device_id.as_ptr());
        assert!(!source.is_null(), "fixture source");
        let c = reference(source);
        let c_trace = take_trace();
        let c_log = take_log();
        oracle_pulse_output_source_free(source);

        start_fixture(monitoring_device, knobs);
        obs_c_oracle::pulse_wrapper::oracle_pulse_shim_set_connect_hook(connect_hook);
        let source = oracle_pulse_output_source_new(flags, name.as_ptr(), device_id.as_ptr());
        assert!(!source.is_null(), "fixture source");
        let r = port(source);
        let r_trace = take_trace();
        let r_log = take_log();
        oracle_pulse_output_source_free(source);

        assert_eq!(c_trace, r_trace, "the libpulse calls of the two sides");
        assert_eq!(c_log, r_log, "the log lines of the two sides");
        assert_eq!(c, r, "the value the two sides returned");
        r
    }
}

/// One log line of the original C, and the same one of the Rust host.
type LogLine = (unsafe fn(), fn(&mut rust::OracleHost));

/// Every log line, with and without its strings.
const LOG_LINES: &[LogLine] = &[
    (
        || unsafe { c::pulse_out_log_server(c"sink é".as_ptr(), c"50%s".as_ptr()) },
        |host| host.log_server(Some("sink é".as_bytes()), Some("50%s".as_bytes())),
    ),
    (
        || unsafe { c::pulse_out_log_server(ptr::null(), ptr::null()) },
        |host| host.log_server(None, None),
    ),
    (
        || unsafe { c::pulse_out_log_sink_format(c"sink é".as_ptr(), 48000, 2) },
        |host| host.log_sink_format(Some("sink é".as_bytes()), 48000, 2),
    ),
    (
        || unsafe { c::pulse_out_log_sink_format(ptr::null(), 48000, 2) },
        |host| host.log_sink_format(None, 48000, 2),
    ),
    (
        || unsafe { c::pulse_out_log_format_unsupported(c"sink é".as_ptr(), c"50%s".as_ptr()) },
        |host| host.log_format_unsupported(Some("sink é".as_bytes()), Some("50%s".as_bytes())),
    ),
    (
        || unsafe { c::pulse_out_log_format_unsupported(ptr::null(), ptr::null()) },
        |host| host.log_format_unsupported(None, None),
    ),
    (
        || unsafe { c::pulse_out_log_channels_unsupported(9, 2) },
        |host| host.log_channels_unsupported(9, 2),
    ),
    (
        || unsafe {
            c::pulse_out_log_dropped(c"sink é".as_ptr(), 9223372036854775813, 1099511627776)
        },
        |host| {
            host.log_dropped(
                Some("sink é".as_bytes()),
                9223372036854775813,
                1099511627776,
            )
        },
    ),
    (
        || unsafe { c::pulse_out_log_dropped(ptr::null(), 9223372036854775813, 1099511627776) },
        |host| host.log_dropped(None, 9223372036854775813, 1099511627776),
    ),
    (
        || unsafe { c::pulse_out_log_stopped(c"sink é".as_ptr()) },
        |host| host.log_stopped(Some("sink é".as_bytes())),
    ),
    (
        || unsafe { c::pulse_out_log_stopped(ptr::null()) },
        |host| host.log_stopped(None),
    ),
    (
        || unsafe { c::pulse_out_log_counts(18446744073709551615, 8589934592) },
        |host| host.log_counts(18446744073709551615, 8589934592),
    ),
    (
        || unsafe { c::pulse_out_log_feedback(c"sink é".as_ptr()) },
        |host| host.log_feedback(Some("sink é".as_bytes())),
    ),
    (
        || unsafe { c::pulse_out_log_feedback(ptr::null()) },
        |host| host.log_feedback(None),
    ),
    (
        || unsafe { c::pulse_out_log_no_server_info() },
        |host| host.log_no_server_info(),
    ),
    (
        || unsafe { c::pulse_out_log_no_sink_info() },
        |host| host.log_no_sink_info(),
    ),
    (
        || unsafe { c::pulse_out_log_fallback(c"sink é".as_ptr()) },
        |host| host.log_fallback(Some("sink é".as_bytes())),
    ),
    (
        || unsafe { c::pulse_out_log_fallback(ptr::null()) },
        |host| host.log_fallback(None),
    ),
    (
        || unsafe { c::pulse_out_log_invalid_source_info() },
        |host| host.log_invalid_source_info(),
    ),
    (
        || unsafe { c::pulse_out_log_invalid_spec() },
        |host| host.log_invalid_spec(),
    ),
    (
        || unsafe { c::pulse_out_log_resampler_failed(c"audio_monitor_init".as_ptr()) },
        |host| host.log_resampler_failed(b"audio_monitor_init"),
    ),
    (
        || unsafe { c::pulse_out_log_no_stream() },
        |host| host.log_no_stream(),
    ),
    (
        || unsafe { c::pulse_out_log_no_connect() },
        |host| host.log_no_connect(),
    ),
    (
        || unsafe { c::pulse_out_log_started(c"sink é".as_ptr(), false) },
        |host| host.log_started(Some("sink é".as_bytes()), false),
    ),
    (
        || unsafe { c::pulse_out_log_started(ptr::null(), true) },
        |host| host.log_started(None, true),
    ),
    (
        || unsafe { c::pulse_out_log_server_lost() },
        |host| host.log_server_lost(),
    ),
    (
        || unsafe { c::pulse_out_log_stream_lost(c"sink é".as_ptr()) },
        |host| host.log_stream_lost(Some("sink é".as_bytes())),
    ),
    (
        || unsafe { c::pulse_out_log_stream_lost(ptr::null()) },
        |host| host.log_stream_lost(None),
    ),
];

#[test]
fn log_lines_match() {
    let _serial = serial();
    for (reference, port) in LOG_LINES {
        // SAFETY: single-threaded test; literal or null strings.
        unsafe { reference() };
        let c = take_log();
        port(&mut rust::OracleHost::default());
        assert_eq!(c.len(), 1, "one line: {c:?}");
        assert_eq!(c, take_log());
    }
}

fn source_name() -> CString {
    CString::new("OBS Monitor").unwrap()
}

fn default_device() -> CString {
    CString::new("default").unwrap()
}

#[test]
fn create_reset_destroy_match() {
    let name = source_name();
    let device = default_device();
    let monitoring = default_device();
    compare(
        0,
        &name,
        &device,
        &monitoring,
        &[],
        |source| {
            // SAFETY: single-threaded test; the fixture lives for the call.
            unsafe {
                let monitor = oracle_audio_monitor_create(source);
                let created = !monitor.is_null();
                if created {
                    oracle_audio_monitor_reset(monitor);
                    oracle_audio_monitor_reset_finish();
                    oracle_audio_monitor_destroy(monitor);
                }
                created
            }
        },
        |source| {
            // SAFETY: single-threaded test; the fixture lives for the call.
            unsafe {
                let monitor = rust::audio_monitor_create(source);
                let created = !monitor.is_null();
                if created {
                    rust::audio_monitor_reset(monitor);
                    rust::audio_monitor_reset_finish();
                    rust::audio_monitor_destroy(monitor);
                }
                created
            }
        },
    );
}

#[test]
fn self_monitor_ignore_matches() {
    let name = source_name();
    let settings_device = CString::new("shim_default_sink.monitor").unwrap();
    let monitoring = default_device();
    compare(
        DO_NOT_SELF_MONITOR,
        &name,
        &settings_device,
        &monitoring,
        &[],
        |source| {
            // SAFETY: single-threaded test; the fixture lives for the call.
            unsafe {
                let monitor = oracle_audio_monitor_create(source);
                let created = !monitor.is_null();
                if created {
                    oracle_audio_monitor_destroy(monitor);
                }
                created
            }
        },
        |source| {
            // SAFETY: single-threaded test; the fixture lives for the call.
            unsafe {
                let monitor = rust::audio_monitor_create(source);
                let created = !monitor.is_null();
                if created {
                    rust::audio_monitor_destroy(monitor);
                }
                created
            }
        },
    );
}

#[test]
fn sink_event_reset_matches() {
    let name = source_name();
    let device = default_device();
    let monitoring = default_device();
    compare(
        0,
        &name,
        &device,
        &monitoring,
        &[],
        |source| {
            // SAFETY: single-threaded test; the fixture lives for the call.
            unsafe {
                let monitor = oracle_audio_monitor_create(source);
                let created = !monitor.is_null();
                if created {
                    oracle_pulse_shim_fire_sink_event(SUBSCRIPTION_EVENT_REMOVE as c_int, 7);
                    oracle_pulse_output_run_queue();
                    oracle_audio_monitor_destroy(monitor);
                }
                created
            }
        },
        |source| {
            // SAFETY: single-threaded test; the fixture lives for the call.
            unsafe {
                let monitor = rust::audio_monitor_create(source);
                let created = !monitor.is_null();
                if created {
                    oracle_pulse_shim_fire_sink_event(SUBSCRIPTION_EVENT_REMOVE as c_int, 7);
                    oracle_pulse_output_run_queue();
                    rust::audio_monitor_destroy(monitor);
                }
                created
            }
        },
    );
}

#[test]
fn failed_connect_matches() {
    let name = source_name();
    let device = default_device();
    let monitoring = default_device();
    compare(
        0,
        &name,
        &device,
        &monitoring,
        &[(Knob::PlaybackRet, -1)],
        |source| {
            // SAFETY: single-threaded test; the fixture lives for the call.
            unsafe {
                let monitor = oracle_audio_monitor_create(source);
                let created = !monitor.is_null();
                if created {
                    oracle_audio_monitor_destroy(monitor);
                }
                created
            }
        },
        |source| {
            // SAFETY: single-threaded test; the fixture lives for the call.
            unsafe {
                let monitor = rust::audio_monitor_create(source);
                let created = !monitor.is_null();
                if created {
                    rust::audio_monitor_destroy(monitor);
                }
                created
            }
        },
    );
}

#[test]
fn subscribe_failure_matches() {
    let name = source_name();
    let device = default_device();
    let monitoring = default_device();
    compare(
        0,
        &name,
        &device,
        &monitoring,
        &[(Knob::SubscribeOk, 0)],
        |source| {
            // SAFETY: single-threaded test; the fixture lives for the call.
            unsafe {
                let monitor = oracle_audio_monitor_create(source);
                let created = !monitor.is_null();
                if created {
                    oracle_audio_monitor_destroy(monitor);
                }
                created
            }
        },
        |source| {
            // SAFETY: single-threaded test; the fixture lives for the call.
            unsafe {
                let monitor = rust::audio_monitor_create(source);
                let created = !monitor.is_null();
                if created {
                    rust::audio_monitor_destroy(monitor);
                }
                created
            }
        },
    );
}

/// `PA_STREAM_CREATING`, `PA_STREAM_READY`, `PA_STREAM_FAILED` and
/// `PA_STREAM_TERMINATED`.
const STREAM_CREATING: c_int = 1;
const STREAM_READY: c_int = 2;
const STREAM_FAILED: c_int = 3;
const STREAM_TERMINATED: c_int = 4;

/// One audio packet: the state the server left the stream in, and the time.
#[derive(Clone, Copy, Debug)]
struct Packet {
    state: c_int,
    playback_ret: c_int,
    now_ns: u64,
    audio: Sound,
}

/// The source's side of a packet, and what the server says of its buffer.
#[derive(Clone, Copy, Debug)]
struct Sound {
    frames: u32,
    volume: f32,
    activate_refs: std::ffi::c_long,
    queued: i64,
    playing: bool,
    corrupt: c_int,
    server_tlength: u32,
    write_limit: usize,
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            frames: 480,
            volume: 1.0,
            activate_refs: 1,
            queued: 0,
            playing: false,
            corrupt: 0,
            server_tlength: 0,
            write_limit: usize::MAX,
        }
    }
}

/// Creates a monitor, feeds it the packets, running the queue after each one,
/// and destroys it. Returns how many streams the packets opened.
fn feed(
    source: *mut core::ffi::c_void,
    packets: &[Packet],
    create: unsafe extern "C" fn(*mut core::ffi::c_void) -> *mut core::ffi::c_void,
    destroy: unsafe extern "C" fn(*mut core::ffi::c_void),
) -> Vec<bool> {
    // SAFETY: single-threaded test; the fixture lives for the call, and both
    // sides take the source of the fixture and the monitor they returned.
    unsafe {
        let monitor = create(source);
        assert!(!monitor.is_null(), "fixture monitor");
        let mut fired = Vec::new();
        for packet in packets {
            for (knob, value) in [
                (Knob::StreamState, packet.state),
                (Knob::PlaybackRet, packet.playback_ret),
            ] {
                obs_c_oracle::pulse_wrapper::oracle_pulse_shim_set(knob.index(), value);
            }
            oracle_pulse_output_set_time(packet.now_ns);
            let sound = packet.audio;
            oracle_pulse_output_source_set(source, sound.volume, sound.activate_refs);
            oracle_pulse_shim_set_timing(
                sound.queued + 1000,
                1000,
                sound.playing.into(),
                sound.corrupt,
                sound.server_tlength,
            );
            oracle_pulse_shim_set_write_limit(sound.write_limit);
            fired.push(oracle_pulse_output_fire_audio(source, sound.frames));
            oracle_pulse_output_run_queue();
        }
        destroy(monitor);
        fired
    }
}

fn compare_packets(packets: &[Packet]) {
    let fired = compare(
        0,
        &source_name(),
        &default_device(),
        &default_device(),
        &[],
        |source| {
            feed(
                source,
                packets,
                oracle_audio_monitor_create,
                oracle_audio_monitor_destroy,
            )
        },
        |source| {
            feed(
                source,
                packets,
                rust::audio_monitor_create,
                rust::audio_monitor_destroy,
            )
        },
    );
    assert!(
        fired.iter().all(|fired| *fired),
        "the monitor lost its audio"
    );
}

#[test]
fn failed_stream_matches() {
    let at = |state, playback_ret, now_ns| Packet {
        state,
        playback_ret,
        now_ns,
        audio: Sound::default(),
    };
    compare_packets(&[
        at(STREAM_CREATING, 0, 1),
        at(STREAM_READY, 0, 2),
        // Fails, is opened again, fails at once, and waits its turn.
        at(STREAM_FAILED, 0, 3),
        at(STREAM_FAILED, 0, 4),
        // The replacement cannot be opened, then can.
        at(STREAM_TERMINATED, -1, 1_000_000_003),
        at(STREAM_FAILED, 0, 2_000_000_003),
        at(STREAM_READY, 0, 2_000_000_004),
    ]);
}

/// The server holds more than it should for longer than the window: the
/// monitor drops the excess from its own queue and rewinds for the rest. The
/// written audio has to be the same too.
#[test]
fn backlog_drop_matches() {
    let at = |ms: u64, queued: i64, write_limit| Packet {
        state: STREAM_READY,
        playback_ret: 0,
        now_ns: 1 + ms * 1_000_000,
        audio: Sound {
            volume: 0.5,
            queued,
            playing: true,
            write_limit,
            ..Sound::default()
        },
    };
    compare_packets(&[
        at(0, 200_000, usize::MAX),
        // The server refuses the writes, so the monitor queues the audio.
        at(500, 200_000, 0),
        at(1000, 190_000, 0),
        at(2100, 190_000, usize::MAX),
        at(2110, 0, usize::MAX),
    ]);
}

/// Resets a monitor whose stream is in `state`, then reports the replaced
/// stream as ready. Returns whether something still waited for that.
fn reset_in_state(state: c_int) -> bool {
    fn run(
        state: c_int,
        monitor: *mut core::ffi::c_void,
        reset: unsafe extern "C" fn(*mut core::ffi::c_void),
        finish: unsafe extern "C" fn(),
        destroy: unsafe extern "C" fn(*mut core::ffi::c_void),
    ) -> bool {
        assert!(!monitor.is_null(), "fixture monitor");
        // SAFETY: single-threaded test; both sides take the monitor they made.
        unsafe {
            let knob = Knob::StreamState.index();
            obs_c_oracle::pulse_wrapper::oracle_pulse_shim_set(knob, state);
            reset(monitor);
            finish();
            let waited = oracle_pulse_shim_fire_stream_state(STREAM_READY);
            destroy(monitor);
            waited
        }
    }
    compare(
        0,
        &source_name(),
        &default_device(),
        &default_device(),
        &[],
        |source| {
            // SAFETY: single-threaded test; the fixture lives for the call.
            let monitor = unsafe { oracle_audio_monitor_create(source) };
            run(
                state,
                monitor,
                oracle_audio_monitor_reset,
                oracle_audio_monitor_reset_finish,
                oracle_audio_monitor_destroy,
            )
        },
        |source| {
            // SAFETY: single-threaded test; the fixture lives for the call.
            let monitor = unsafe { rust::audio_monitor_create(source) };
            run(
                state,
                monitor,
                rust::audio_monitor_reset,
                rust::audio_monitor_reset_finish,
                rust::audio_monitor_destroy,
            )
        },
    )
}

#[test]
fn replaced_stream_ends_when_ready() {
    assert!(
        reset_in_state(STREAM_CREATING),
        "nothing ends the stream the server was still creating"
    );
    assert!(
        !reset_in_state(STREAM_READY),
        "a disconnected stream needs no callback"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(64)))]

    /// Random stream states and times over the write path and its queue.
    #[test]
    fn random_stream_states_match(
        packets in proptest::collection::vec(
            (1..=4i32, -1..=0i32, 0u64..=3_000_000_000),
            1..8,
        ),
    ) {
        let packets: Vec<Packet> = packets
            .into_iter()
            .map(|(state, playback_ret, now_ns)| Packet {
                state,
                playback_ret,
                now_ns,
                audio: Sound::default(),
            })
            .collect();
        compare_packets(&packets);
    }

    /// Random audio over a stream that plays: sizes, volumes, an inactive
    /// source, what the server holds and how much it takes.
    #[test]
    fn random_audio_matches(
        packets in proptest::collection::vec(
            (
                (0u32..=1024, prop_oneof![Just(1.0f32), 0.0f32..4.0], 0..=1i64),
                (0i64..=400_000, any::<bool>(), prop_oneof![8 => Just(0i32), 1 => 1..=3i32]),
                (0u32..=100_000, prop_oneof![Just(usize::MAX), Just(0), 64usize..=5000], 0u64..=900),
            ),
            1..12,
        ),
    ) {
        let mut ms = 0;
        let packets: Vec<Packet> = packets
            .into_iter()
            .map(|((frames, volume, refs), (queued, playing, corrupt), (tlength, limit, step))| {
                ms += step;
                Packet {
                    state: STREAM_READY,
                    playback_ret: 0,
                    now_ns: 1 + ms * 1_000_000,
                    audio: Sound {
                        frames,
                        volume,
                        activate_refs: refs as std::ffi::c_long,
                        queued,
                        playing,
                        corrupt,
                        server_tlength: tlength,
                        write_limit: limit,
                    },
                }
            })
            .collect();
        compare_packets(&packets);
    }

    /// Random server knobs and sink-event values over the create, optional
    /// queue drain and destroy path.
    #[test]
    fn random_fixture_matches(
        playback in prop_oneof![Just(-1i32), Just(0), Just(1)],
        default_sink in 1..=2i32,
        subscribe_ok in 0..=1i32,
        event in 0u32..=0x40,
        index in 0u32..=8,
    ) {
        let name = source_name();
        let device = default_device();
        let monitoring = default_device();
        let knobs = [
            (Knob::PlaybackRet, playback),
            (Knob::DefaultSink, default_sink),
            (Knob::SubscribeOk, subscribe_ok),
        ];
        compare(
            0,
            &name,
            &device,
            &monitoring,
            &knobs,
            |source| {
                // SAFETY: single-threaded test; the fixture lives for the call.
                unsafe {
                    let monitor = oracle_audio_monitor_create(source);
                    let created = !monitor.is_null();
                    if created {
                        oracle_pulse_shim_fire_sink_event(event as c_int, index);
                        oracle_pulse_output_run_queue();
                        oracle_audio_monitor_destroy(monitor);
                    }
                    created
                }
            },
            |source| {
                // SAFETY: single-threaded test; the fixture lives for the call.
                unsafe {
                    let monitor = rust::audio_monitor_create(source);
                    let created = !monitor.is_null();
                    if created {
                        oracle_pulse_shim_fire_sink_event(event as c_int, index);
                        oracle_pulse_output_run_queue();
                        rust::audio_monitor_destroy(monitor);
                    }
                    created
                }
            },
        );
    }
}

#[test]
fn device_change_during_create_retries_and_matches() {
    unsafe extern "C" fn change_device() {
        // SAFETY: points at a static C string that outlives the call.
        unsafe { oracle_pulse_output_set_monitoring_device(c"new-device".as_ptr()) };
    }
    let created = compare_with_hook(
        0,
        &source_name(),
        &default_device(),
        &default_device(),
        &[],
        Some(change_device),
        |source| {
            // SAFETY: single-threaded test; the fixture lives for the call.
            unsafe {
                let monitor = oracle_audio_monitor_create(source);
                let created = !monitor.is_null();
                if created {
                    oracle_audio_monitor_destroy(monitor);
                }
                created
            }
        },
        |source| {
            // SAFETY: single-threaded test; the fixture lives for the call.
            unsafe {
                let monitor = rust::audio_monitor_create(source);
                let created = !monitor.is_null();
                if created {
                    rust::audio_monitor_destroy(monitor);
                }
                created
            }
        },
    );
    assert!(created, "the retry registers the monitor");
}

/// Runs the packets on one side and returns its libpulse calls.
fn trace_of(
    packets: &[Packet],
    create: unsafe extern "C" fn(*mut core::ffi::c_void) -> *mut core::ffi::c_void,
    destroy: unsafe extern "C" fn(*mut core::ffi::c_void),
) -> Vec<String> {
    // SAFETY: single-threaded test (under `serial()`); the source is freed
    // after the trace.
    unsafe {
        let name = source_name();
        let device = default_device();
        start_fixture(&device, &[]);
        let source = oracle_pulse_output_source_new(0, name.as_ptr(), device.as_ptr());
        assert!(!source.is_null(), "fixture source");
        feed(source, packets, create, destroy);
        let trace = take_trace();
        take_log();
        oracle_pulse_output_source_free(source);
        trace
    }
}

/// Every call in `calls` that returns an operation is followed at once by
/// exactly one release of that operation (#7888). libpulse hands the caller a
/// reference to each `pa_operation`, so `pa_stream_cork()` and
/// `pa_stream_set_buffer_attr()` leak one each unless it is released.
fn assert_operations_released(side: &str, trace: &[String], calls: &[&str]) {
    for call in calls {
        let at: Vec<usize> = trace
            .iter()
            .enumerate()
            .filter(|(_, line)| line.starts_with(call))
            .map(|(i, _)| i)
            .collect();
        assert!(!at.is_empty(), "{side}: the fixture reaches {call}");
        for i in at {
            assert_eq!(
                trace.get(i + 1).map(String::as_str),
                Some("operation.unref:1"),
                "{side}: the operation of {} is released (#7888)",
                trace[i],
            );
            assert!(
                !trace
                    .get(i + 2)
                    .is_some_and(|line| line.starts_with("operation.unref")),
                "{side}: the operation of {} is released only once",
                trace[i],
            );
        }
    }
}

/// The stream starts corked, is uncorked once a whole tlength is queued, and
/// the server buffer grows when more is queued than it holds: each of those
/// calls returns an operation the monitor has to release, on both sides.
#[test]
fn cork_and_buffer_attr_operations_are_released() {
    let _serial = serial();
    let at = |state, ms: u64, write_limit, server_tlength| Packet {
        state,
        playback_ret: 0,
        now_ns: 1 + ms * 1_000_000,
        audio: Sound {
            write_limit,
            server_tlength,
            ..Sound::default()
        },
    };
    // 1920 bytes a packet against the 4800-byte tlength the stream opens
    // with: the third packet uncorks the stream (pa_stream_cork), and the
    // server takes nothing until more than twice the tlength is queued
    // (pa_stream_set_buffer_attr).
    let packets = [
        at(STREAM_CREATING, 0, 0, 64),
        at(STREAM_CREATING, 10, 0, 64),
        at(STREAM_CREATING, 20, 0, 64),
        at(STREAM_READY, 30, 0, 64),
        at(STREAM_READY, 40, 0, 64),
        at(STREAM_READY, 50, 0, 64),
        at(STREAM_READY, 60, usize::MAX, 64),
    ];
    let calls = ["stream.cork:", "stream.set_buffer_attr:"];
    let c_trace = trace_of(
        &packets,
        oracle_audio_monitor_create,
        oracle_audio_monitor_destroy,
    );
    assert_operations_released("C reference", &c_trace, &calls);
    let r_trace = trace_of(
        &packets,
        rust::audio_monitor_create,
        rust::audio_monitor_destroy,
    );
    assert_operations_released("Rust", &r_trace, &calls);
    assert_eq!(c_trace, r_trace, "the libpulse calls of the two sides");
}
