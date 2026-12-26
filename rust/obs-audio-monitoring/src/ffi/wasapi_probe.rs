//! C ABI for `libobs/audio-monitoring/win32/wasapi-output-probe.c.h` (#6800,
//! unit B), the Windows WASAPI audio monitor's `IAudioClient3` low-latency
//! probe.
//!
//! The C file keeps the monitor and its host, the `IAudioClient3` pointer and
//! every call that touches either; the safe core in [`crate::wasapi_probe`]
//! owns the branch, its order and the two log lines' values. One symbol is
//! exported - [`wasapi_probe_initialize_stream()`], the entry the C's
//! `wasapi_monitor_initialize_stream()` trampolines into - and hidden through
//! `rust-hidden.d`; the seven steps it asks for are C functions of the same
//! file that nothing else calls.
//!
//! No COM type crosses the boundary: a probe is an opaque pointer, and so is
//! the interface handle, which only ever travels back to the C that handed it
//! out.
//!
//! Windows is the only host with that C, so the module is `#[cfg(windows)]`:
//! no other host links a shim whose seven steps it never defines.

use core::ffi::{c_int, c_void};

use crate::wasapi_period::SharedPeriodRange;
use crate::wasapi_probe::{self, Host, Log};

/// `IAudioClient3 *`: the interface `QueryInterface()` handed out. The C keeps
/// it and releases it; this side only carries it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Client3(*mut c_void);

/// The engine period range the C fills; the C's `struct wasapi_probe_period`,
/// with [`crate::wasapi_period::SharedPeriodRange`]'s four fields in its order.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct PeriodC {
    default_frames: u32,
    fundamental_frames: u32,
    min_frames: u32,
    max_frames: u32,
}

impl From<PeriodC> for SharedPeriodRange {
    fn from(value: PeriodC) -> Self {
        Self {
            default_frames: value.default_frames,
            fundamental_frames: value.fundamental_frames,
            min_frames: value.min_frames,
            max_frames: value.max_frames,
        }
    }
}

/// [`Log`] as the C's `enum wasapi_probe_log_kind` and its three arguments.
/// The discriminants are the C enum's, not this crate's.
fn log_kind(log: Log) -> (c_int, u32, u32, i32) {
    match log {
        Log::LowLatency {
            period_frames,
            sample_rate,
        } => (0, period_frames, sample_rate, 0),
        Log::InitializeFailed { hr } => (1, 0, 0, hr),
    }
}

unsafe extern "C" {
    fn wasapi_probe_query_client3(probe: *mut c_void) -> *mut c_void;
    fn wasapi_probe_get_shared_mode_engine_period(
        probe: *mut c_void,
        client3: *mut c_void,
        period: *mut PeriodC,
    ) -> i32;
    fn wasapi_probe_initialize_shared_audio_stream(
        probe: *mut c_void,
        client3: *mut c_void,
        period_frames: u32,
    ) -> i32;
    fn wasapi_probe_sample_rate(probe: *mut c_void) -> u32;
    fn wasapi_probe_release_client3(client3: *mut c_void);
    fn wasapi_probe_initialize_legacy(probe: *mut c_void, buffer_hns: i64) -> i32;
    fn wasapi_probe_is_retrying(probe: *mut c_void) -> bool;
    fn wasapi_probe_log(
        probe: *mut c_void,
        kind: c_int,
        period_frames: u32,
        sample_rate: u32,
        hr: i32,
    );
}

/// The C's `struct wasapi_probe`: this call's host and monitor.
struct Adapter {
    probe: *mut c_void,
}

impl Host for Adapter {
    type Client3 = Client3;

    fn query_client3(&mut self) -> Option<Self::Client3> {
        // SAFETY: this call's own probe, with its monitor's client.
        let client3 = unsafe { wasapi_probe_query_client3(self.probe) };
        (!client3.is_null()).then_some(Client3(client3))
    }

    fn get_shared_mode_engine_period(
        &mut self,
        client3: Self::Client3,
    ) -> (i32, SharedPeriodRange) {
        let mut period = PeriodC::default();
        // SAFETY: the interface this call got, and a period of ours to fill.
        let hr = unsafe {
            wasapi_probe_get_shared_mode_engine_period(self.probe, client3.0, &mut period)
        };
        (hr, period.into())
    }

    fn initialize_shared_audio_stream(
        &mut self,
        client3: Self::Client3,
        period_frames: u32,
    ) -> i32 {
        // SAFETY: the interface this call got, and its host's mix format.
        unsafe { wasapi_probe_initialize_shared_audio_stream(self.probe, client3.0, period_frames) }
    }

    fn sample_rate(&mut self) -> u32 {
        // SAFETY: this call's own probe, with its host's mix format.
        unsafe { wasapi_probe_sample_rate(self.probe) }
    }

    fn release_client3(&mut self, client3: Self::Client3) {
        // SAFETY: the interface `query_client3()` handed out, released once.
        unsafe { wasapi_probe_release_client3(client3.0) };
    }

    fn initialize_legacy(&mut self, buffer_hns: i64) -> i32 {
        // SAFETY: this call's own probe, with its monitor's client and mix
        // format.
        unsafe { wasapi_probe_initialize_legacy(self.probe, buffer_hns) }
    }

    fn is_retrying(&mut self) -> bool {
        // SAFETY: this call's own probe, with its monitor.
        unsafe { wasapi_probe_is_retrying(self.probe) }
    }

    fn log(&mut self, log: Log) {
        let (kind, period_frames, sample_rate, hr) = log_kind(log);
        // SAFETY: this call's own probe, with its monitor's source.
        unsafe { wasapi_probe_log(self.probe, kind, period_frames, sample_rate, hr) };
    }
}

/// `wasapi_monitor_initialize_stream()`: the probe, one step of
/// `audio_monitor_init_wasapi()`. `probe` is the C's `struct wasapi_probe *`
/// for this call, which outlives the call.
///
/// # Safety
///
/// `probe` is a live `struct wasapi_probe *` whose `monitor` has a client and
/// whose `host` has a mix format, as the trampoline that builds it guarantees.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wasapi_probe_initialize_stream(probe: *mut c_void) -> bool {
    wasapi_probe::initialize_stream(&mut Adapter { probe })
}
