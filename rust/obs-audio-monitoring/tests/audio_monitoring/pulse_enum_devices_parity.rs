//! Tier 3 parity for the PulseAudio monitor's device enumeration (#7058): the
//! safe Rust core against the unchanged
//! `libobs/audio-monitoring/pulse/pulseaudio-enum-devices.c.h` and
//! `pulseaudio-monitoring-available.c.h` over the original wrapper
//! (oracle/pulse_wrapper.c) and the fake libpulse of
//! oracle/pulse_wrapper_shim.c.
//!
//! A scenario scripts the fake server (the context states, the sinks and the
//! callback's answer), runs one side from the same script and compares what
//! each recorded: the steps the enumeration took, with the names of
//! `tests/audio_monitoring/pulse_enum_fake.rs`, and the two strings each call
//! of the caller's callback was handed. The Rust side drives the fake host;
//! the C side drives oracle/pulse_enum_devices.c, whose adapter reads the
//! sink info the fake libpulse filled in.
//!
//! Unlike the wrapper parity next to it, this file runs on every host: the C
//! oracle needs only the fake libpulse, and the Rust side is the safe core
//! over the fake host, which calls no FFI.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr;
use std::sync::{Mutex, MutexGuard};

use obs_audio_monitoring::pulse_enum_devices;
use obs_c_oracle::pulse_enum_devices as oracle;
use obs_c_oracle::pulse_wrapper::{
    CONTEXT_FAILED, CONTEXT_READY, PulseSink, oracle_pulse_reset, oracle_pulse_shim_context_states,
    oracle_pulse_shim_reset, oracle_pulse_shim_sinks,
};

use super::pulse_enum_fake::{Fake, Sink};

/// What one scenario did, as either side recorded it.
#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    /// The steps and callbacks, in order.
    trace: Vec<String>,
    /// Every call of the caller's callback, with the two strings it was
    /// handed (`None` for the C's NULL).
    callbacks: Vec<(Option<String>, Option<String>)>,
}

/// The script the fake server follows: the states the wrapper's context
/// reports, the sinks the list returns and what the caller's callback
/// answers. Applied identically to both sides.
struct Plan {
    /// The states `pa_context_get_state()` reports, in order.
    context_states: Vec<c_int>,
    /// The sinks `pa_context_get_sink_info_list()` reports, in order, with
    /// `None` for the C's NULL.
    sinks: Vec<(Option<&'static str>, Option<&'static str>)>,
    /// What the caller's callback answers.
    callback_continue: bool,
    /// Whether the wrapper delivers the sink list events: `false` is a
    /// context that never became ready, where the request returns -1 with no
    /// libpulse call and no callback.
    delivers_events: bool,
}

/// The C caller's callback: its answer and the log of what it was handed.
struct CallbackLog {
    answer: bool,
    callbacks: Vec<(Option<String>, Option<String>)>,
}

/// The C string at `text`, or `None` for NULL.
///
/// # Safety
///
/// `text` must be NULL or point at a NUL-terminated string.
unsafe fn text_at(text: *const c_char) -> Option<String> {
    if text.is_null() {
        return None;
    }
    // SAFETY: the caller guarantees a NUL-terminated string.
    Some(
        unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned(),
    )
}

/// The `obs_enum_audio_device_cb` the C enumeration calls: records both
/// strings and answers with `log.answer`.
unsafe extern "C" fn record_callback(
    data: *mut c_void,
    description: *const c_char,
    name: *const c_char,
) -> bool {
    // SAFETY: the C hands back the CallbackLog pointer this test passed it.
    let log = unsafe { &mut *data.cast::<CallbackLog>() };
    // SAFETY: libpulse hands the callback NUL-terminated strings or NULL.
    let description = unsafe { text_at(description) };
    // SAFETY: same.
    let name = unsafe { text_at(name) };
    log.callbacks.push((description, name));
    log.answer
}

/// One scenario, run on the unchanged C.
fn c_enumeration(plan: &Plan) -> Outcome {
    let states = plan.context_states.clone();
    let descriptions: Vec<Option<CString>> = plan
        .sinks
        .iter()
        .map(|(description, _)| {
            description.map(|text| CString::new(text).expect("scenario strings have no NUL"))
        })
        .collect();
    let names: Vec<Option<CString>> = plan
        .sinks
        .iter()
        .map(|(_, name)| name.map(|text| CString::new(text).expect("scenario strings have no NUL")))
        .collect();
    let sinks: Vec<PulseSink> = descriptions
        .iter()
        .zip(&names)
        .map(|(description, name)| PulseSink {
            description: description
                .as_ref()
                .map_or(ptr::null(), |text| text.as_ptr()),
            name: name.as_ref().map_or(ptr::null(), |text| text.as_ptr()),
        })
        .collect();
    let mut log = CallbackLog {
        answer: plan.callback_continue,
        callbacks: Vec::new(),
    };

    // SAFETY: single scenario under `serial()`; no live context on either
    // side, the script pointers outlive the calls and `log` is writable.
    unsafe {
        oracle_pulse_reset();
        oracle_pulse_shim_reset();
        oracle_pulse_shim_context_states(states.as_ptr(), states.len());
        oracle_pulse_shim_sinks(sinks.as_ptr(), sinks.len());
        oracle::oracle_pulse_enum_trace_reset();
        oracle::oracle_obs_enum_audio_monitoring_devices(
            Some(record_callback),
            (&raw mut log).cast(),
        );
    }
    // The enumeration unrefs the wrapper, so no context is left behind.
    // SAFETY: single scenario under `serial()`.
    assert!(!unsafe { obs_c_oracle::pulse_wrapper::oracle_pulseaudio_context_good() });

    // SAFETY: every index below the reported length has a NUL-terminated
    // event from the oracle.
    let len = unsafe { oracle::oracle_pulse_enum_trace_len() };
    let trace = (0..len)
        .map(|index| {
            // SAFETY: the oracle returns a NUL-terminated string for every
            // index below the length it just reported.
            unsafe { CStr::from_ptr(oracle::oracle_pulse_enum_trace_at(index)) }
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    Outcome {
        trace,
        callbacks: log.callbacks,
    }
}

/// One scenario, run on the Rust core over the fake host.
fn rust_enumeration(plan: &Plan) -> Outcome {
    let mut fake = Fake::new();
    fake.sinks = plan
        .sinks
        .iter()
        .map(|(description, name)| Sink {
            description: description.map(str::to_owned),
            name: name.map(str::to_owned),
        })
        .collect();
    fake.callback_continue = plan.callback_continue;
    fake.delivers_events = plan.delivers_events;

    pulse_enum_devices::enumerate_devices(&mut fake);

    Outcome {
        trace: fake.trace,
        callbacks: fake.callbacks,
    }
}

/// The scenarios every host runs: the C's branches of the enumeration.
fn scenarios() -> Vec<(&'static str, Plan)> {
    vec![
        (
            "two sinks keep walking",
            Plan {
                context_states: vec![CONTEXT_READY],
                sinks: vec![
                    (Some("Speakers"), Some("alsa_output.speakers")),
                    (Some("Headphones"), Some("alsa_output.headphones")),
                ],
                callback_continue: true,
                delivers_events: true,
            },
        ),
        (
            "a false answer stops the callbacks after the first sink",
            Plan {
                context_states: vec![CONTEXT_READY],
                sinks: vec![
                    (Some("Speakers"), Some("alsa_output.speakers")),
                    (Some("Headphones"), Some("alsa_output.headphones")),
                ],
                callback_continue: false,
                delivers_events: true,
            },
        ),
        (
            "no sinks reports only the end of the list",
            Plan {
                context_states: vec![CONTEXT_READY],
                sinks: vec![],
                callback_continue: true,
                delivers_events: true,
            },
        ),
        (
            "a sink with NULL strings",
            Plan {
                context_states: vec![CONTEXT_READY],
                sinks: vec![(None, None)],
                callback_continue: true,
                delivers_events: true,
            },
        ),
        (
            "a failed context delivers no events",
            Plan {
                context_states: vec![CONTEXT_FAILED],
                sinks: vec![],
                callback_continue: true,
                delivers_events: false,
            },
        ),
    ]
}

/// Serializes against this file's other tests on every host and, on Linux
/// and FreeBSD, against `pulse_context_parity`'s scenarios, which drive the
/// same fake libpulse and oracle statics.
static SERIAL: Mutex<()> = Mutex::new(());

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn serial() -> (MutexGuard<'static, ()>, MutexGuard<'static, ()>) {
    let own = SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    (own, super::pulse_context_parity::serial())
}

#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
fn serial() -> MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[test]
fn the_core_matches_the_c_reference() {
    let _serial = serial();

    for (name, plan) in scenarios() {
        assert_eq!(
            rust_enumeration(&plan),
            c_enumeration(&plan),
            "scenario {name}"
        );
    }
}

#[test]
fn the_availability_answer_matches_the_c_reference() {
    assert_eq!(
        pulse_enum_devices::available(),
        // SAFETY: reads no state; the C returns the constant true.
        unsafe { oracle::oracle_obs_audio_monitoring_available() },
    );
}
