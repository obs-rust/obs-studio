//! C ABI for `libobs/audio-monitoring/pulse/pulseaudio-enum-devices.c.h` and
//! `pulseaudio-monitoring-available.c.h` (#7058), the PulseAudio monitor's
//! device enumeration and its availability answer.
//!
//! `obs_enum_audio_monitoring_devices()` and `obs_audio_monitoring_available()`
//! are declared `EXPORT` in `obs.h`, so the staticlib defines them and
//! `libobs/cmake/rust-exports.d/obs-audio-monitoring-pulse_enum_devices.txt`
//! lists them. Everything they ask for stays on the C side of the ABI:
//!
//! - the wrapper's steps (`pulseaudio_init()`, `pulseaudio_unref()` and
//!   `pulseaudio_signal(0)`) are [`super::pulse_context`]'s shims, the ones
//!   the port of `pulseaudio-wrapper.c.h` defines;
//! - the sink list request and the call to the caller's callback are the
//!   adapter's (`pulse_enum_get_sink_info_list()` and
//!   `pulse_enum_call_callback()`), which compile
//!   `audio-monitoring/pulse/pulseaudio-enum-devices-adapter.c.h` in the
//!   `libobs.rust-pulse-enum-devices` group;
//! - `struct enum_cb` is [`EnumCb`], on the stack for the length of the call.
//!
//! `pa_sink_info` stays opaque: the adapter's `pa_sink_info_cb_t` reads the
//! sink's description and name and hands them here as `const char *`, so this
//! module never sees libpulse's struct. As in C, `cb` must not be NULL.
//!
//! The adapter and the wrapper's shims exist only on Linux and FreeBSD with
//! `ENABLE_PULSEAUDIO` (the `pulseaudio` feature), so this module compiles
//! exactly there; everywhere else it is empty, as [`super::pulse_context`]
//! is.

#![cfg(all(
    feature = "pulseaudio",
    any(target_os = "linux", target_os = "freebsd")
))]

use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr;

use super::null_monitoring::EnumDeviceCallback;
use super::pulse_context::{pulseaudio_init, pulseaudio_signal, pulseaudio_unref};
use crate::pulse_enum_devices::{self as enum_core, Host};

/// `pulse_enum_event_fn`: one sink event, `eol` libpulse's end-of-list flag,
/// `description` and `name` the sink's two strings (NULL at the end of the
/// list).
type EventFn = unsafe extern "C" fn(*mut c_void, c_int, *const c_char, *const c_char);

unsafe extern "C" {
    /// The adapter's sink list request: `pulseaudio_get_sink_info_list()`
    /// over its own `pa_sink_info_cb_t`, which calls
    /// `on_event(on_state, ...)` for every sink and then for the end of the
    /// list.
    fn pulse_enum_get_sink_info_list(on_event: EventFn, on_state: *mut c_void);
    /// The adapter's call to the caller's callback: `cb(data, description,
    /// name)`, true keeps the walk going.
    fn pulse_enum_call_callback(
        cb: EnumDeviceCallback,
        data: *mut c_void,
        description: *const c_char,
        name: *const c_char,
    ) -> bool;
}

/// `struct enum_cb`: the caller's callback and data, the walk's `cont` flag,
/// and the wrapper's steps the core asks for.
struct EnumCb {
    cb: EnumDeviceCallback,
    data: *mut c_void,
    cont: bool,
}

/// The adapter's `pulse_enum_event_fn`: one event into the core.
unsafe extern "C" fn output_info(
    state: *mut c_void,
    eol: c_int,
    description: *const c_char,
    name: *const c_char,
) {
    // SAFETY: the adapter hands back the EnumCb this module passed it, which
    // outlives the request.
    let state = unsafe { &mut *state.cast::<EnumCb>() };
    // SAFETY: the adapter hands NUL-terminated strings or NULL.
    let description = unsafe { cstr(description) };
    // SAFETY: same.
    let name = unsafe { cstr(name) };
    enum_core::output_info(state, eol != 0, description, name);
}

/// A NUL-terminated string as a `&CStr`, or `None` for NULL.
///
/// # Safety
///
/// `s` is null or a NUL-terminated string that outlives the result.
unsafe fn cstr<'a>(s: *const c_char) -> Option<&'a CStr> {
    if s.is_null() {
        None
    } else {
        // SAFETY: the caller passes a NUL-terminated string.
        Some(unsafe { CStr::from_ptr(s) })
    }
}

impl Host for EnumCb {
    fn init(&mut self) {
        pulseaudio_init();
    }

    fn get_sink_info_list(&mut self) {
        // SAFETY: the adapter calls `output_info` with this state before it
        // returns, and the state outlives the request.
        unsafe { pulse_enum_get_sink_info_list(output_info, ptr::from_mut(self).cast()) };
    }

    fn unref(&mut self) {
        pulseaudio_unref();
    }

    fn signal(&mut self) {
        pulseaudio_signal(0);
    }

    fn cont(&self) -> bool {
        self.cont
    }

    fn set_cont(&mut self, cont: bool) {
        self.cont = cont;
    }

    fn call_callback(&mut self, description: Option<&CStr>, name: Option<&CStr>) -> bool {
        // SAFETY: `cb` is the caller's non-NULL callback, `data` its pointer,
        // and both strings are NUL-terminated or NULL for the length of the
        // call.
        unsafe {
            pulse_enum_call_callback(
                self.cb,
                self.data,
                description.map_or(ptr::null(), CStr::as_ptr),
                name.map_or(ptr::null(), CStr::as_ptr),
            )
        }
    }
}

/// Same contract as C `obs_enum_audio_monitoring_devices`.
///
/// # Safety
///
/// `cb` must be a valid callback, as in C.
#[unsafe(no_mangle)]
pub extern "C" fn obs_enum_audio_monitoring_devices(cb: EnumDeviceCallback, data: *mut c_void) {
    let mut state = EnumCb {
        cb,
        data,
        cont: true,
    };
    enum_core::enumerate_devices(&mut state);
}

/// Same contract as C `obs_audio_monitoring_available`.
#[unsafe(no_mangle)]
pub extern "C" fn obs_audio_monitoring_available() -> bool {
    enum_core::available()
}
