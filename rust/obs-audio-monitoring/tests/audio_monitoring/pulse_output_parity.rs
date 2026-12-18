//! Tier 3 parity: the Rust port of
//! `libobs/audio-monitoring/pulse/pulseaudio-output.c.h` against the original
//! C (oracle/pulse_output_posix.c), both over the shared adapter translation
//! unit (oracle/pulse_output_adapter_posix.c) and the fake libpulse server of
//! oracle/pulse_wrapper_shim.c.
//!
//! A scenario resets the fake libobs core, the shared adapter's queue and
//! wrapper statics and the fake server, builds a source with fixed flags,
//! name and device setting, runs one side, takes the trace of every libpulse
//! call it made, then repeats the same fixture for the other side and
//! compares the traces and return values. Both sides therefore have to make
//! the same server calls, in the same order, with the same arguments:
//! server and sink queries, stream creation, flags, buffer attributes,
//! subscriptions, resampling setup and teardown, and the reconnect path a
//! sink event queues.
//!
//! The Tier 3 oracle compiles the C reference (oracle/pulse_output_posix.c)
//! into itself through the shared adapter translation unit; this file is what
//! compares the two implementations over one fake server.

use std::ffi::{CStr, CString, c_int};

use obs_audio_monitoring::ffi::pulse_output as rust;
use obs_audio_monitoring::pulse_monitor::DO_NOT_SELF_MONITOR;
use obs_audio_monitoring::pulse_stream_flags::SUBSCRIPTION_EVENT_REMOVE;
use obs_c_oracle::pulse_output::{
    oracle_audio_monitor_create, oracle_audio_monitor_destroy, oracle_audio_monitor_reset,
    oracle_pulse_output_adapter_reset, oracle_pulse_output_host_reset,
    oracle_pulse_output_run_queue, oracle_pulse_output_set_monitoring_device,
    oracle_pulse_output_source_free, oracle_pulse_output_source_new,
    oracle_pulse_shim_fire_sink_event,
};
use obs_c_oracle::pulse_wrapper::{Knob, oracle_pulse_reset, oracle_pulse_shim_reset, take_trace};

use proptest::prelude::*;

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
    let _serial = serial();

    // SAFETY: single-threaded test; the source is freed after each trace.
    unsafe {
        start_fixture(monitoring_device, knobs);
        let source = oracle_pulse_output_source_new(flags, name.as_ptr(), device_id.as_ptr());
        assert!(!source.is_null(), "fixture source");
        let c = reference(source);
        let c_trace = take_trace();
        oracle_pulse_output_source_free(source);

        start_fixture(monitoring_device, knobs);
        let source = oracle_pulse_output_source_new(flags, name.as_ptr(), device_id.as_ptr());
        assert!(!source.is_null(), "fixture source");
        let r = port(source);
        let r_trace = take_trace();
        oracle_pulse_output_source_free(source);

        assert_eq!(c_trace, r_trace, "the libpulse calls of the two sides");
        assert_eq!(c, r, "the value the two sides returned");
        r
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(64)))]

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
