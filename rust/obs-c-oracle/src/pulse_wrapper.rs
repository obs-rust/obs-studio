//! `oracle_*` build of
//! `libobs/audio-monitoring/pulse/pulseaudio-wrapper.c.h`
//! (oracle/pulse_wrapper.c), and the fake libpulse of
//! oracle/pulse_wrapper_shim.c that both it and the Rust port call. Tier 3 runs one side, reads its
//! trace, resets the shim, runs the other side and compares the two.

use core::ffi::{c_char, c_int, c_void};

/// `int_fast32_t`: as wide as `uint_fast32_t`, signed, on the same hosts
/// (`obs_audio_monitoring::ffi::pulse_format::uint_fast32_t`).
#[cfg(any(
    all(target_os = "linux", target_env = "gnu", target_pointer_width = "64"),
    all(target_os = "android", target_pointer_width = "64")
))]
#[allow(non_camel_case_types)]
type int_fast32_t = i64;
#[cfg(not(any(
    all(target_os = "linux", target_env = "gnu", target_pointer_width = "64"),
    all(target_os = "android", target_pointer_width = "64")
)))]
#[allow(non_camel_case_types)]
type int_fast32_t = i32;

/// `pa_context_state_t`, as the C names them.
pub const CONTEXT_UNCONNECTED: c_int = 0;
pub const CONTEXT_CONNECTING: c_int = 1;
pub const CONTEXT_AUTHORIZING: c_int = 2;
pub const CONTEXT_SETTING_NAME: c_int = 3;
pub const CONTEXT_READY: c_int = 4;
pub const CONTEXT_FAILED: c_int = 5;
pub const CONTEXT_TERMINATED: c_int = 6;

/// `pa_operation_state_t`, as the C names them.
pub const OPERATION_RUNNING: c_int = 0;
pub const OPERATION_DONE: c_int = 1;
pub const OPERATION_CANCELLED: c_int = 2;

/// The knobs of `oracle_pulse_shim_set()`, in the C's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum Knob {
    /// 1: `pa_threaded_mainloop_new()` returns a mainloop, else NULL.
    MainloopOk = 0,
    /// 1: `pa_context_new_with_proplist()` returns a context, else NULL.
    ContextOk = 1,
    /// 1: `pa_stream_new_with_proplist()` returns a stream, else NULL.
    StreamOk = 2,
    /// 1: `pa_context_subscribe()` returns an operation, else NULL.
    SubscribeOk = 3,
    /// The server's default sink name: 0 none (NULL, which the reference C
    /// cannot take), 1 `"shim_default_sink"`, 2 the empty string.
    DefaultSink = 4,
    /// What `pa_stream_connect_playback()` returns.
    PlaybackRet = 5,
    /// The `pa_stream_state_t` `pa_stream_get_state()` reports (default 2,
    /// `PA_STREAM_READY`); `pa_stream_is_corked()` and
    /// `pa_stream_disconnect()` fail in every other state.
    StreamState = 6,
}

impl Knob {
    /// This knob's index, as `oracle_pulse_shim_set()` takes it.
    pub fn index(self) -> c_int {
        self as c_int
    }
}

/// One sink `pa_context_get_sink_info_list()` reports, mirroring
/// `struct oracle_pulse_sink` of oracle/pulse_wrapper_shim.h: the description
/// and name libpulse hands the callback. NULL is the C's NULL.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PulseSink {
    pub description: *const c_char,
    pub name: *const c_char,
}

unsafe extern "C" {
    /// The original C, renamed: its five statics back to their initial
    /// values.
    pub fn oracle_pulse_reset();

    pub fn oracle_get_default_id(id: *mut *mut c_char);
    pub fn oracle_devices_match(id1: *const c_char, id2: *const c_char) -> bool;

    pub fn oracle_pulseaudio_init() -> int_fast32_t;
    pub fn oracle_pulseaudio_unref();
    pub fn oracle_pulseaudio_context_good() -> bool;
    pub fn oracle_pulseaudio_set_context_failed_callback(cb: Option<unsafe extern "C" fn()>);
    pub fn oracle_pulseaudio_lock();
    pub fn oracle_pulseaudio_unlock();
    pub fn oracle_pulseaudio_wait();
    pub fn oracle_pulseaudio_signal(wait_for_accept: c_int);
    pub fn oracle_pulseaudio_accept();

    pub fn oracle_pulseaudio_get_source_info_list(
        cb: Option<unsafe extern "C" fn()>,
        userdata: *mut c_void,
    ) -> int_fast32_t;
    pub fn oracle_pulseaudio_get_source_info(
        cb: Option<unsafe extern "C" fn()>,
        name: *const c_char,
        userdata: *mut c_void,
    ) -> int_fast32_t;
    pub fn oracle_pulseaudio_set_abandoned_callback(cb: Option<unsafe extern "C" fn() -> bool>);
    pub fn oracle_pulseaudio_wake_waiters();

    pub fn oracle_pulseaudio_get_sink_info_list(
        cb: Option<unsafe extern "C" fn()>,
        userdata: *mut c_void,
    ) -> int_fast32_t;
    pub fn oracle_pulseaudio_get_sink_info(
        cb: Option<unsafe extern "C" fn()>,
        name: *const c_char,
        userdata: *mut c_void,
    ) -> int_fast32_t;
    pub fn oracle_pulseaudio_get_server_info(
        cb: Option<unsafe extern "C" fn()>,
        userdata: *mut c_void,
    ) -> int_fast32_t;

    pub fn oracle_pulseaudio_stream_new(
        name: *const c_char,
        ss: *const c_void,
        map: *const c_void,
    ) -> *mut c_void;
    pub fn oracle_pulseaudio_connect_playback(
        s: *mut c_void,
        name: *const c_char,
        attr: *const c_void,
        flags: u32,
    ) -> int_fast32_t;
    pub fn oracle_pulseaudio_write_callback(
        p: *mut c_void,
        cb: Option<unsafe extern "C" fn()>,
        userdata: *mut c_void,
    );
    pub fn oracle_pulseaudio_set_underflow_callback(
        p: *mut c_void,
        cb: Option<unsafe extern "C" fn()>,
        userdata: *mut c_void,
    );
    pub fn oracle_pulseaudio_subscribe_sinks(
        cb: Option<unsafe extern "C" fn()>,
        userdata: *mut c_void,
    ) -> int_fast32_t;

    /// The fake libpulse: the knobs back to their defaults, both traces
    /// empty and both scripts rewound.
    pub fn oracle_pulse_shim_reset();
    pub fn oracle_pulse_shim_set(knob: c_int, value: c_int);
    /// Installs a hook that runs once at the next `pa_stream_connect_playback()`,
    /// after its trace entry and before it returns.
    pub fn oracle_pulse_shim_set_connect_hook(hook: Option<unsafe extern "C" fn()>);
    /// The states `pa_context_get_state()` reports, in order (clamped past
    /// the end); `count == 0` is a single `PA_CONTEXT_UNCONNECTED`.
    pub fn oracle_pulse_shim_context_states(states: *const c_int, count: usize);
    /// The states `pa_operation_get_state()` reports, in order (clamped past
    /// the end); `count == 0` is a single `PA_OPERATION_DONE`.
    pub fn oracle_pulse_shim_operation_states(states: *const c_int, count: usize);
    /// The sinks `pa_context_get_sink_info_list()` reports, in order, each
    /// followed by the end-of-list event (eol 1, no sink info). Once called,
    /// the fake answers the list synchronously; the strings are copied.
    pub fn oracle_pulse_shim_sinks(sinks: *const PulseSink, count: usize);
    /// Invokes the context's state callback, which asks for the next scripted
    /// state.
    pub fn oracle_pulse_shim_fire_context_state();
    /// The trace so far, one NUL-terminated line per libpulse call; resets it.
    pub fn oracle_pulse_shim_take_trace(out: *mut c_char, capacity: usize) -> usize;
}

/// The trace of the libpulse calls since the last take, one entry per line:
/// the same list whether the original C or the Rust port made the calls.
pub fn take_trace() -> Vec<String> {
    let mut buffer = vec![0 as c_char; 65536];
    // SAFETY: a writable buffer of the capacity passed.
    let len = unsafe { oracle_pulse_shim_take_trace(buffer.as_mut_ptr(), buffer.len()) };
    let bytes = buffer.get(..len).unwrap_or_default();
    let bytes: Vec<u8> = bytes.iter().map(|b| *b as u8).collect();
    String::from_utf8_lossy(&bytes)
        .lines()
        .map(str::to_owned)
        .collect()
}
