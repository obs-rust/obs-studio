//! Tier 3 parity: the Rust port of
//! `libobs/audio-monitoring/pulse/pulseaudio-wrapper.c.h` against the original
//! C (oracle/pulse_wrapper.c), both over the fake libpulse of
//! oracle/pulse_wrapper_shim.c.
//!
//! A scenario scripts the fake server (the context states and operation
//! states it reports, and its knobs), runs one side, takes the trace of every
//! libpulse call it made, runs the other side from the same script and
//! compares the two traces and the return values. Both sides therefore have
//! to make the same calls, in the same order, with the same arguments:
//! the properties of a new context and stream, `PA_CONTEXT_NOAUTOSPAWN`, the
//! `PA_SUBSCRIPTION_MASK_SINK` subscription, the readiness polls, the waits,
//! the operation loops and the teardown.
//!
//! The C tests `test_pulse_default_id`, `test_pulse_reconnect` and
//! `test_pipewire_context_fail` compile the C into themselves and stay green
//! on Linux; this file is what compares the two implementations.
//!
//! Intentional differences, excluded here and nowhere else (they are the
//! refusals of the port's module documentation, all on a NULL handle, which
//! the C dereferences and the Rust refuses):
//! - `pa_threaded_mainloop_new()` returning NULL: the C goes on with a NULL
//!   mainloop, Rust stops after the lock in `init_context()`.
//! - a NULL context or mainloop in `pulseaudio_lock()`, `unlock()`, `wait()`,
//!   `signal()`, `accept()`, `context_ready()`, the info queries, the stream
//!   calls and `subscribe_sinks()`.
//! - `pa_context_new_with_proplist()` returning NULL: the C sets the state
//!   callback and connects on it anyway, Rust skips both.
//! - the server reporting no default sink name: the C `bstrdup()`s NULL.
//!
//! Every scenario below therefore scripts a mainloop, a context and a
//! (possibly empty) default sink name.

use std::ffi::{CStr, CString, c_char, c_int};
use std::ptr;

use obs_audio_monitoring::ffi::pulse_context as rust;
use obs_c_oracle::bmem::oracle_bfree;
use obs_c_oracle::pulse_wrapper::{
    CONTEXT_FAILED, CONTEXT_READY, Knob, OPERATION_DONE, OPERATION_RUNNING, oracle_devices_match,
    oracle_get_default_id, oracle_pulse_reset, oracle_pulse_shim_context_states,
    oracle_pulse_shim_fire_context_state, oracle_pulse_shim_operation_states,
    oracle_pulse_shim_reset, oracle_pulse_shim_set, oracle_pulseaudio_accept,
    oracle_pulseaudio_connect_playback, oracle_pulseaudio_context_good,
    oracle_pulseaudio_get_server_info, oracle_pulseaudio_get_sink_info,
    oracle_pulseaudio_get_sink_info_list, oracle_pulseaudio_get_source_info,
    oracle_pulseaudio_get_source_info_list, oracle_pulseaudio_init, oracle_pulseaudio_lock,
    oracle_pulseaudio_set_abandoned_callback, oracle_pulseaudio_set_context_failed_callback,
    oracle_pulseaudio_set_underflow_callback, oracle_pulseaudio_signal,
    oracle_pulseaudio_stream_new, oracle_pulseaudio_subscribe_sinks, oracle_pulseaudio_unlock,
    oracle_pulseaudio_unref, oracle_pulseaudio_wait, oracle_pulseaudio_wake_waiters,
    oracle_pulseaudio_write_callback, take_trace,
};

use proptest::prelude::*;

/// A `pa_*_cb_t` the wrapper only forwards to libpulse and never calls: the
/// fake server drops it.
unsafe extern "C" fn forwarded_callback() {}

/// Both sides of a scenario drive the fake server's global script, and each
/// side keeps its statics in C: one scenario at a time, whatever the test
/// harness' thread count. `pulse_enum_devices_parity.rs` takes this lock too,
/// since its scenarios drive the same shim and wrapper statics.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(crate) fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The script the fake libpulse follows: the states it reports, in order, and
/// its knobs. Applied identically to both sides.
#[derive(Debug, Clone, Default)]
struct Plan {
    context_states: Vec<c_int>,
    operation_states: Vec<c_int>,
    knobs: Vec<(Knob, c_int)>,
}

impl Plan {
    fn new() -> Self {
        Self::default()
    }

    /// The states `pa_context_get_state()` reports, in order.
    fn context_states(mut self, states: &[c_int]) -> Self {
        self.context_states = states.to_vec();
        self
    }

    /// The states `pa_operation_get_state()` reports, in order.
    fn operation_states(mut self, states: &[c_int]) -> Self {
        self.operation_states = states.to_vec();
        self
    }

    /// A knob of the fake server.
    fn knob(mut self, knob: Knob, value: c_int) -> Self {
        self.knobs.push((knob, value));
        self
    }

    /// The reference C's statics and the fake server back to nothing, with
    /// this script.
    fn start_reference(&self) {
        // SAFETY: single-threaded test; no live context on either side.
        unsafe { oracle_pulse_reset() };
        self.start();
    }

    /// The fake server back to nothing, with this script. The Rust side's
    /// statics are the reference's after every scenario: each one ends with
    /// the `pulseaudio_unref()`s of the `pulseaudio_init()`s it made.
    fn start_rust(&self) {
        rust::pulseaudio_set_context_failed_callback(None);
        self.start();
    }

    fn start(&self) {
        // SAFETY: the fake server is plain memory, and both scripts outlive
        // the calls.
        unsafe {
            oracle_pulse_shim_reset();
            for &(knob, value) in &self.knobs {
                oracle_pulse_shim_set(knob.index(), value);
            }
            oracle_pulse_shim_context_states(
                self.context_states.as_ptr(),
                self.context_states.len(),
            );
            oracle_pulse_shim_operation_states(
                self.operation_states.as_ptr(),
                self.operation_states.len(),
            );
        }
    }
}

/// Runs both sides of one scenario and asserts that they made the same
/// libpulse calls and returned the same value.
fn compare<T>(plan: &Plan, reference: impl FnOnce() -> T, port: impl FnOnce() -> T) -> T
where
    T: PartialEq + std::fmt::Debug,
{
    let _serial = serial();
    plan.start_reference();
    let c = reference();
    let c_trace = take_trace();

    plan.start_rust();
    let r = port();
    let r_trace = take_trace();

    assert_eq!(c_trace, r_trace, "the libpulse calls of the two sides");
    assert_eq!(c, r, "the value the two sides returned");

    // Both sides are back to nothing, so the next scenario starts clean.
    assert!(!rust::pulseaudio_context_good());
    // SAFETY: single-threaded test.
    assert!(!unsafe { oracle_pulseaudio_context_good() });

    r
}

/// The default sink name `get_default_id()` returns, freed again.
fn default_id(reference: bool) -> String {
    let mut id: *mut c_char = ptr::null_mut();
    // SAFETY: a writable out parameter; the buffer is `bzalloc()`d from the
    // shim's static name.
    unsafe {
        if reference {
            oracle_get_default_id(&mut id);
        } else {
            rust::get_default_id(&mut id);
        }
    }
    if id.is_null() {
        return String::from("<null>");
    }
    // SAFETY: a NUL-terminated string the C or the port allocated.
    let name = unsafe { CStr::from_ptr(id) }.to_string_lossy().into_owned();
    // SAFETY: the buffer `get_default_id()` allocated, freed once.
    unsafe { oracle_bfree(id.cast()) };
    name
}

#[test]
fn init_connects_a_fresh_context() {
    let plan = Plan::new();
    let ret = compare(
        &plan,
        || {
            // SAFETY: single-threaded test.
            let ret = unsafe { oracle_pulseaudio_init() };
            unsafe { oracle_pulseaudio_unref() };
            ret
        },
        || {
            let ret = rust::pulseaudio_init();
            rust::pulseaudio_unref();
            ret
        },
    );
    assert_eq!(ret, 0);
}

#[test]
fn init_keeps_the_reference_count() {
    let plan = Plan::new();
    compare(
        &plan,
        || {
            // SAFETY: single-threaded test. Two references, one mainloop.
            unsafe {
                oracle_pulseaudio_init();
                oracle_pulseaudio_init();
                oracle_pulseaudio_unref();
                oracle_pulseaudio_unref();
            }
        },
        || {
            rust::pulseaudio_init();
            rust::pulseaudio_init();
            rust::pulseaudio_unref();
            rust::pulseaudio_unref();
        },
    );
}

#[test]
fn init_reuses_a_good_context() {
    let plan = Plan::new().context_states(&[CONTEXT_READY]);
    compare(
        &plan,
        || {
            // SAFETY: single-threaded test. The second init finds the context
            // ready and leaves it alone.
            unsafe {
                oracle_pulseaudio_init();
                oracle_pulseaudio_init();
                oracle_pulseaudio_unref();
                oracle_pulseaudio_unref();
            }
        },
        || {
            rust::pulseaudio_init();
            rust::pulseaudio_init();
            rust::pulseaudio_unref();
            rust::pulseaudio_unref();
        },
    );
}

#[test]
fn init_retires_a_failed_context() {
    let plan = Plan::new().context_states(&[CONTEXT_FAILED, CONTEXT_READY]);
    compare(
        &plan,
        || {
            // SAFETY: single-threaded test. The second init finds the context
            // failed, disconnects it and replaces it.
            unsafe {
                oracle_pulseaudio_init();
                oracle_pulseaudio_init();
                oracle_pulseaudio_unref();
                oracle_pulseaudio_unref();
            }
        },
        || {
            rust::pulseaudio_init();
            rust::pulseaudio_init();
            rust::pulseaudio_unref();
            rust::pulseaudio_unref();
        },
    );
}

#[test]
fn context_good_reports_the_state() {
    for (state, expected) in [(CONTEXT_READY, true), (CONTEXT_FAILED, false)] {
        let plan = Plan::new().context_states(&[state]);
        let good = compare(
            &plan,
            || {
                // SAFETY: single-threaded test.
                unsafe {
                    oracle_pulseaudio_init();
                    let good = oracle_pulseaudio_context_good();
                    oracle_pulseaudio_unref();
                    good
                }
            },
            || {
                rust::pulseaudio_init();
                let good = rust::pulseaudio_context_good();
                rust::pulseaudio_unref();
                good
            },
        );
        assert_eq!(good, expected, "state {state}");
    }
}

#[test]
fn default_id_names_the_default_sink() {
    let _serial = serial();
    let plan = Plan::new().knob(Knob::DefaultSink, 1);
    plan.start_reference();
    let c = default_id(true);
    let c_trace = take_trace();
    plan.start_rust();
    let r = default_id(false);
    let r_trace = take_trace();
    assert_eq!(c_trace, r_trace, "the libpulse calls of the two sides");
    assert_eq!(c, r, "the default sink name");
    assert_eq!(r, "shim_default_sink");
}

#[test]
fn default_id_without_a_name_is_empty() {
    let _serial = serial();
    let plan = Plan::new().knob(Knob::DefaultSink, 2);
    plan.start_reference();
    let c = default_id(true);
    let c_trace = take_trace();
    plan.start_rust();
    let r = default_id(false);
    let r_trace = take_trace();
    assert_eq!(c_trace, r_trace, "the libpulse calls of the two sides");
    assert_eq!(c, r, "the default sink name");
    assert_eq!(r, "");
}

#[test]
fn devices_match_reports_the_ids() {
    let plan = Plan::new().knob(Knob::DefaultSink, 1);
    // `pulseaudio_monitor_devices_match()`: `id1` verbatim, `id2` with
    // `.monitor` appended, and `"default"` on either side is the fake
    // server's name with `.monitor`.
    for (id1, id2, expected) in [
        ("abc", "abc", false),
        ("abc.monitor", "abc", true),
        ("abc", "abd", false),
        ("default", "shim_default_sink", true),
        ("default", "shim_default_sink.monitor", false),
    ] {
        let (id1, id2) = (CString::new(id1).unwrap(), CString::new(id2).unwrap());
        let matched = compare(
            &plan,
            || {
                // SAFETY: single-threaded test; both strings outlive the call.
                unsafe { oracle_devices_match(id1.as_ptr(), id2.as_ptr()) }
            },
            || {
                // SAFETY: single-threaded test; both strings outlive the call.
                unsafe { rust::devices_match(id1.as_ptr(), id2.as_ptr()) }
            },
        );
        assert_eq!(
            matched,
            expected,
            "{} against {}",
            id1.to_string_lossy(),
            id2.to_string_lossy()
        );
    }
}

#[test]
fn server_info_query_runs_the_loop() {
    let plan = Plan::new().operation_states(&[OPERATION_RUNNING, OPERATION_DONE]);
    let ret = compare(
        &plan,
        || {
            // SAFETY: single-threaded test; no callback to forward.
            unsafe {
                oracle_pulseaudio_init();
                let ret = oracle_pulseaudio_get_server_info(None, ptr::null_mut());
                oracle_pulseaudio_unref();
                ret
            }
        },
        || {
            rust::pulseaudio_init();
            let ret = rust::pulseaudio_get_server_info(None, ptr::null_mut());
            rust::pulseaudio_unref();
            ret
        },
    );
    assert_eq!(ret, 0);
}

#[test]
fn info_queries_wait_until_done() {
    let plan =
        Plan::new().operation_states(&[OPERATION_RUNNING, OPERATION_RUNNING, OPERATION_DONE]);
    let name = CString::new("device").unwrap();
    compare(
        &plan,
        || {
            // SAFETY: single-threaded test; the name outlives the calls.
            unsafe {
                oracle_pulseaudio_init();
                let mut ret = oracle_pulseaudio_get_source_info_list(None, ptr::null_mut());
                ret += oracle_pulseaudio_get_sink_info_list(None, ptr::null_mut());
                ret += oracle_pulseaudio_get_source_info(None, name.as_ptr(), ptr::null_mut());
                ret += oracle_pulseaudio_get_sink_info(None, name.as_ptr(), ptr::null_mut());
                oracle_pulseaudio_unref();
                ret
            }
        },
        || {
            // SAFETY: single-threaded test; the name outlives the calls.
            unsafe {
                rust::pulseaudio_init();
                let mut ret = rust::pulseaudio_get_source_info_list(None, ptr::null_mut());
                ret += rust::pulseaudio_get_sink_info_list(None, ptr::null_mut());
                ret += rust::pulseaudio_get_source_info(None, name.as_ptr(), ptr::null_mut());
                ret += rust::pulseaudio_get_sink_info(None, name.as_ptr(), ptr::null_mut());
                rust::pulseaudio_unref();
                ret
            }
        },
    );
}

/// How often `give_up_on_the_second_ask` was asked in this scenario.
static ASKS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// An abandoned callback that lets the request wait once, then gives it up.
unsafe extern "C" fn give_up_on_the_second_ask() -> bool {
    ASKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= 1
}

/// obs-rust/obs-studio#7981: a request whose caller gives up while the server
/// does not answer is cancelled and fails, and the wake signals the mainloop,
/// on both sides.
#[test]
fn an_abandoned_request_is_cancelled() {
    let plan = Plan::new().operation_states(&[OPERATION_RUNNING]);
    let name = CString::new("device").unwrap();
    compare(
        &plan,
        || {
            ASKS.store(0, std::sync::atomic::Ordering::Relaxed);
            // SAFETY: single-threaded test; the name outlives the calls.
            unsafe {
                oracle_pulseaudio_set_abandoned_callback(Some(give_up_on_the_second_ask));
                oracle_pulseaudio_wake_waiters();
                oracle_pulseaudio_init();
                oracle_pulseaudio_wake_waiters();
                let ret = oracle_pulseaudio_get_sink_info(None, name.as_ptr(), ptr::null_mut());
                oracle_pulseaudio_set_abandoned_callback(None);
                oracle_pulseaudio_unref();
                (ret, ASKS.load(std::sync::atomic::Ordering::Relaxed))
            }
        },
        || {
            ASKS.store(0, std::sync::atomic::Ordering::Relaxed);
            // SAFETY: single-threaded test; the name outlives the calls.
            unsafe {
                rust::pulseaudio_set_abandoned_callback(Some(give_up_on_the_second_ask));
                rust::pulseaudio_wake_waiters();
                rust::pulseaudio_init();
                rust::pulseaudio_wake_waiters();
                let ret = rust::pulseaudio_get_sink_info(None, name.as_ptr(), ptr::null_mut());
                rust::pulseaudio_set_abandoned_callback(None);
                rust::pulseaudio_unref();
                (ret, ASKS.load(std::sync::atomic::Ordering::Relaxed))
            }
        },
    );
}

#[test]
fn stream_lifecycle_forwards_the_device() {
    let plan = Plan::new().knob(Knob::PlaybackRet, -1);
    let name = CString::new("OBS Monitor").unwrap();
    let device = CString::new("alsa_output.default").unwrap();
    let (created, ret) = compare(
        &plan,
        || {
            // SAFETY: single-threaded test; the strings outlive the calls.
            unsafe {
                oracle_pulseaudio_init();
                let stream = oracle_pulseaudio_stream_new(name.as_ptr(), ptr::null(), ptr::null());
                let ret =
                    oracle_pulseaudio_connect_playback(stream, device.as_ptr(), ptr::null(), 0);
                oracle_pulseaudio_write_callback(stream, Some(forwarded_callback), ptr::null_mut());
                oracle_pulseaudio_set_underflow_callback(
                    stream,
                    Some(forwarded_callback),
                    ptr::null_mut(),
                );
                oracle_pulseaudio_unref();
                (!stream.is_null(), ret)
            }
        },
        || {
            // SAFETY: single-threaded test; the strings outlive the calls.
            unsafe {
                rust::pulseaudio_init();
                let stream = rust::pulseaudio_stream_new(name.as_ptr(), ptr::null(), ptr::null());
                let ret =
                    rust::pulseaudio_connect_playback(stream, device.as_ptr(), ptr::null(), 0);
                rust::pulseaudio_write_callback(stream, Some(forwarded_callback), ptr::null_mut());
                rust::pulseaudio_set_underflow_callback(
                    stream,
                    Some(forwarded_callback),
                    ptr::null_mut(),
                );
                rust::pulseaudio_unref();
                (!stream.is_null(), ret)
            }
        },
    );
    assert!(created);
    assert_eq!(ret, -1);
}

#[test]
fn subscribe_sinks_asks_for_sinks() {
    let plan = Plan::new();
    let ret = compare(
        &plan,
        || {
            // SAFETY: single-threaded test; the callback is only forwarded.
            unsafe {
                oracle_pulseaudio_init();
                let ret =
                    oracle_pulseaudio_subscribe_sinks(Some(forwarded_callback), ptr::null_mut());
                oracle_pulseaudio_unref();
                ret
            }
        },
        || {
            rust::pulseaudio_init();
            let ret = rust::pulseaudio_subscribe_sinks(Some(forwarded_callback), ptr::null_mut());
            rust::pulseaudio_unref();
            ret
        },
    );
    assert_eq!(ret, 0);
}

#[test]
fn subscribe_sinks_without_an_operation_fails() {
    let plan = Plan::new().knob(Knob::SubscribeOk, 0);
    let ret = compare(
        &plan,
        || {
            // SAFETY: single-threaded test.
            unsafe {
                oracle_pulseaudio_init();
                let ret = oracle_pulseaudio_subscribe_sinks(None, ptr::null_mut());
                oracle_pulseaudio_unref();
                ret
            }
        },
        || {
            rust::pulseaudio_init();
            let ret = rust::pulseaudio_subscribe_sinks(None, ptr::null_mut());
            rust::pulseaudio_unref();
            ret
        },
    );
    assert_eq!(ret, -1);
}

/// The failed-context callback runs for a failed context alone, and the
/// mainloop is signalled at every change.
#[test]
fn a_failed_context_calls_back() {
    static CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    unsafe extern "C" fn failed() {
        CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    /// The calls after each of four state changes.
    fn changes() -> [u32; 4] {
        CALLS.store(0, std::sync::atomic::Ordering::Relaxed);
        [(); 4].map(|()| {
            // SAFETY: single-threaded test; the context is live.
            unsafe { oracle_pulse_shim_fire_context_state() };
            CALLS.load(std::sync::atomic::Ordering::Relaxed)
        })
    }

    // Connecting, ready, failed and terminated.
    let plan = Plan::new().context_states(&[1, 4, 5, 6]);
    let calls = compare(
        &plan,
        || {
            // SAFETY: single-threaded test.
            unsafe {
                oracle_pulseaudio_set_context_failed_callback(Some(failed));
                oracle_pulseaudio_init();
                let calls = changes();
                oracle_pulseaudio_set_context_failed_callback(None);
                oracle_pulseaudio_unref();
                calls
            }
        },
        || {
            rust::pulseaudio_set_context_failed_callback(Some(failed));
            rust::pulseaudio_init();
            let calls = changes();
            rust::pulseaudio_set_context_failed_callback(None);
            rust::pulseaudio_unref();
            calls
        },
    );
    assert_eq!(calls, [0, 0, 1, 1]);
}

#[test]
fn mainloop_lock_signal_and_accept() {
    let plan = Plan::new();
    compare(
        &plan,
        || {
            // SAFETY: single-threaded test.
            unsafe {
                oracle_pulseaudio_set_context_failed_callback(None);
                oracle_pulseaudio_init();
                oracle_pulseaudio_lock();
                oracle_pulseaudio_unlock();
                oracle_pulseaudio_wait();
                oracle_pulseaudio_signal(1);
                oracle_pulseaudio_accept();
                oracle_pulseaudio_unref();
            }
        },
        || {
            rust::pulseaudio_set_context_failed_callback(None);
            rust::pulseaudio_init();
            rust::pulseaudio_lock();
            rust::pulseaudio_unlock();
            rust::pulseaudio_wait();
            rust::pulseaudio_signal(1);
            rust::pulseaudio_accept();
            rust::pulseaudio_unref();
        },
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(64)))]

    /// Random server behaviour over one run of every call, so a state the
    /// scenarios above do not script still has to be handled the same way.
    /// The scripts end with `PA_CONTEXT_READY` and `PA_OPERATION_DONE`: the
    /// fake server holds its last state, and `pulseaudio_context_ready()`
    /// waits on a good-but-not-ready state forever.
    #[test]
    fn random_server_states_match(
        mut context in prop::collection::vec(0..=6i32, 0..=6),
        mut operations in prop::collection::vec(prop::sample::select(vec![OPERATION_RUNNING, OPERATION_DONE]), 0..=6),
        playback in any::<i32>(),
        default_sink in 1..=2i32,
        subscribe_ok in 0..=1i32,
    ) {
        context.push(CONTEXT_READY);
        operations.push(OPERATION_DONE);
        let plan = Plan::new()
            .context_states(&context)
            .operation_states(&operations)
            .knob(Knob::PlaybackRet, playback)
            .knob(Knob::DefaultSink, default_sink)
            .knob(Knob::SubscribeOk, subscribe_ok);
        let name = CString::new("OBS Monitor").unwrap();
        let device = CString::new("alsa_output.default").unwrap();
        compare(
            &plan,
            || {
                // SAFETY: single-threaded test; the strings outlive the calls.
                unsafe {
                    oracle_pulseaudio_init();
                    let good = oracle_pulseaudio_context_good();
                    let info = oracle_pulseaudio_get_server_info(None, ptr::null_mut());
                    let stream =
                        oracle_pulseaudio_stream_new(name.as_ptr(), ptr::null(), ptr::null());
                    let ret =
                        oracle_pulseaudio_connect_playback(stream, device.as_ptr(), ptr::null(), 0);
                    let subscribed = oracle_pulseaudio_subscribe_sinks(None, ptr::null_mut());
                    oracle_pulseaudio_unref();
                    (
                        good,
                        !stream.is_null(),
                        info,
                        ret,
                        subscribed,
                    )
                }
            },
            || {
                // SAFETY: single-threaded test; the strings outlive the calls.
                unsafe {
                    rust::pulseaudio_init();
                    let good = rust::pulseaudio_context_good();
                    let info = rust::pulseaudio_get_server_info(None, ptr::null_mut());
                    let stream =
                        rust::pulseaudio_stream_new(name.as_ptr(), ptr::null(), ptr::null());
                    let ret =
                        rust::pulseaudio_connect_playback(stream, device.as_ptr(), ptr::null(), 0);
                    let subscribed = rust::pulseaudio_subscribe_sinks(None, ptr::null_mut());
                    rust::pulseaudio_unref();
                    (
                        good,
                        !stream.is_null(),
                        info,
                        ret,
                        subscribed,
                    )
                }
            },
        );
    }
}
