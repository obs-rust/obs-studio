//! C ABI for the playback half of
//! `libobs/audio-monitoring/win32/wasapi-output.c.h` (#6800, unit C):
//! `on_audio_playback()` and the `process_audio_delay()` it runs.
//!
//! The C keeps the monitor, its COM objects, the resampler, the delay deque
//! and this call's locals (`struct wasapi_playback`, which
//! `wasapi-output-adapter.c.h` owns); the safe core in
//! [`crate::wasapi_playback`] owns every branch and their order. One symbol is
//! exported - [`on_audio_playback()`], the capture callback the adapter
//! registers and `wasapi-output-monitor.h` declares without `EXPORT` - and
//! hidden through `rust-hidden.d`; the steps it asks for are C functions of
//! that adapter, which nothing else calls.
//!
//! No C type crosses the boundary: a monitor, a source, a playback and the
//! packet are opaque pointers, and the packet is copied field by field into
//! the C's `struct audio_data` for the steps that read it.
//!
//! Windows is the only host with that C, so the module is `#[cfg(windows)]`:
//! no other host links a shim whose steps it never defines.

use core::ffi::c_void;
use core::sync::atomic::{AtomicU64, Ordering};

use crate::wasapi_playback::{self, Audio, Host, StreamCall};
use crate::wasapi_retry::Retry;

/// `MAX_AV_PLANES` of `media-io/media-io-defs.h`.
const MAX_AV_PLANES: usize = 8;

/// `struct audio_data` of `media-io/audio-io.h`.
#[repr(C)]
struct AudioDataC {
    data: [*mut u8; MAX_AV_PLANES],
    frames: u32,
    timestamp: u64,
}

/// The C packet the core carries: the planes it was given, the frame count
/// and the timestamp.
///
/// # Safety
///
/// `audio_data` is a live `const struct audio_data *` for the returned value's
/// lifetime, as the C callback's argument is.
unsafe fn audio<'a>(audio_data: *const c_void) -> Audio<'a> {
    // SAFETY: the caller's pointer, as above.
    let data = unsafe { &*audio_data.cast::<AudioDataC>() };
    Audio {
        planes: &data.data,
        frames: data.frames,
        timestamp: data.timestamp,
    }
}

/// The C struct the adapter steps take, filled from the core's packet.
fn audio_data(audio: Audio<'_>) -> AudioDataC {
    let mut data = [core::ptr::null_mut(); MAX_AV_PLANES];
    for (slot, plane) in data.iter_mut().zip(audio.planes.iter()) {
        *slot = *plane;
    }
    AudioDataC {
        data,
        frames: audio.frames,
        timestamp: audio.timestamp,
    }
}

unsafe extern "C" {
    fn wasapi_playback_create(monitor: *mut c_void) -> *mut c_void;
    fn wasapi_playback_destroy(playback: *mut c_void);
    fn wasapi_playback_try_lock(monitor: *mut c_void) -> bool;
    fn wasapi_playback_unlock(monitor: *mut c_void);
    fn wasapi_playback_activate_refs(source: *mut c_void) -> i64;
    fn wasapi_playback_user_volume(source: *const c_void) -> f32;
    fn wasapi_playback_has_client(monitor: *const c_void) -> bool;
    fn wasapi_playback_epoch(monitor: *const c_void) -> u64;
    fn wasapi_playback_is_ignored(monitor: *const c_void) -> bool;
    fn wasapi_playback_resample(playback: *mut c_void, audio_data: *const AudioDataC) -> bool;
    fn wasapi_playback_audio_ts(playback: *const c_void, audio_data: *const AudioDataC) -> u64;
    fn wasapi_playback_get_current_padding(playback: *mut c_void) -> i32;
    fn wasapi_playback_pad(playback: *const c_void) -> u32;
    fn wasapi_playback_decoupled(source: *const c_void) -> bool;
    fn wasapi_playback_source_has_video(monitor: *const c_void) -> bool;
    fn wasapi_playback_get_buffer(playback: *mut c_void) -> i32;
    fn wasapi_playback_apply_volume(playback: *mut c_void, volume: f32);
    fn wasapi_playback_copy_to_output(playback: *mut c_void);
    fn wasapi_playback_release_buffer(playback: *mut c_void) -> i32;
    fn wasapi_playback_stream_lost(monitor: *const c_void) -> bool;
    fn wasapi_playback_set_stream_lost(monitor: *mut c_void, lost: bool);
    fn wasapi_playback_log_stream_lost(monitor: *const c_void, call: i32, hr: i32);
    fn wasapi_playback_log_plays_again(monitor: *const c_void);
    fn wasapi_monitor_retry_wait(monitor: *const c_void) -> u64;
    fn wasapi_monitor_retry_at(monitor: *const c_void) -> u64;
    fn wasapi_monitor_set_retry(monitor: *mut c_void, wait: u64, at: u64);

    fn wasapi_playback_last_frame_ts(monitor: *const c_void) -> *const u64;
    fn wasapi_playback_now_ns() -> u64;
    fn wasapi_playback_stale(monitor: *mut c_void, cur_time: u64) -> bool;
    fn wasapi_playback_deque_clear(monitor: *mut c_void);
    fn wasapi_playback_sync_offset(monitor: *const c_void) -> i64;
    fn wasapi_playback_push_packet(playback: *mut c_void, ts: u64);
    fn wasapi_playback_track_video_ts(playback: *mut c_void, last_frame_ts: u64);
    fn wasapi_playback_time_since_prev(monitor: *const c_void) -> u64;
    fn wasapi_playback_queue_size(monitor: *const c_void) -> usize;
    fn wasapi_playback_peek_ts(monitor: *mut c_void) -> u64;
    fn wasapi_playback_pad_ns(monitor: *const c_void, pad: u32) -> u64;
    fn wasapi_playback_pop_packet(playback: *mut c_void) -> u32;
}

/// The C adapter, whose functions hold every pointer and every field the core
/// reads. It has no state of its own: the call's state is
/// `struct wasapi_playback` in C.
struct Adapter;

impl Host for Adapter {
    type Monitor = *mut c_void;
    type Source = *mut c_void;
    type Playback = *mut c_void;

    fn create_playback(&mut self, monitor: Self::Monitor) -> Self::Playback {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_playback_create(monitor) }
    }

    fn destroy_playback(&mut self, playback: Self::Playback) {
        // SAFETY: the call's playback, destroyed once.
        unsafe { wasapi_playback_destroy(playback) };
    }

    fn try_lock(&mut self, monitor: Self::Monitor) -> bool {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_playback_try_lock(monitor) }
    }

    fn unlock(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor this call locked.
        unsafe { wasapi_playback_unlock(monitor) };
    }

    fn activate_refs(&mut self, source: Self::Source) -> i64 {
        // SAFETY: a source the adapter handed out.
        unsafe { wasapi_playback_activate_refs(source) }
    }

    fn user_volume(&mut self, source: Self::Source) -> f32 {
        // SAFETY: a source the adapter handed out.
        unsafe { wasapi_playback_user_volume(source) }
    }

    fn has_client(&mut self, monitor: Self::Monitor) -> bool {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_playback_has_client(monitor) }
    }

    fn is_ignored(&mut self, monitor: Self::Monitor) -> bool {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_playback_is_ignored(monitor) }
    }

    fn playback_epoch(&mut self, monitor: Self::Monitor) -> u64 {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_playback_epoch(monitor) }
    }

    fn monitoring_device_id(&mut self, _monitor: Self::Monitor) -> Option<Vec<u8>> {
        // SAFETY: called with the playback lock released; the adapter copies
        // the id under `monitoring_mutex`.
        unsafe { crate::ffi::wasapi_monitor::copy_monitoring_device_id() }
    }

    fn init_wasapi_with_id(&mut self, monitor: Self::Monitor, id: Option<&[u8]>) -> bool {
        // SAFETY: a monitor the adapter returned, with its source set, and an
        // owned snapshot copied after the playback lock was released.
        unsafe { crate::ffi::wasapi_monitor::init_wasapi_with_id(monitor, id) }
    }

    fn free_for_reconnect(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned, with its stream open.
        unsafe { crate::ffi::wasapi_monitor::audio_monitor_free_for_reconnect(monitor) };
    }

    fn resample(&mut self, playback: Self::Playback, audio: Audio<'_>) -> bool {
        let audio = audio_data(audio);
        // SAFETY: the call's playback and the packet the C callback passed.
        unsafe { wasapi_playback_resample(playback, &audio) }
    }

    fn audio_ts(&mut self, playback: Self::Playback, audio: Audio<'_>) -> u64 {
        let audio = audio_data(audio);
        // SAFETY: the call's playback and the packet the C callback passed.
        unsafe { wasapi_playback_audio_ts(playback, &audio) }
    }

    fn get_current_padding(&mut self, playback: Self::Playback) -> i32 {
        // SAFETY: the call's playback, with its monitor's client.
        unsafe { wasapi_playback_get_current_padding(playback) }
    }

    fn pad(&mut self, playback: Self::Playback) -> u32 {
        // SAFETY: the call's playback, after `get_current_padding()`.
        unsafe { wasapi_playback_pad(playback) }
    }

    fn source_has_video(&mut self, monitor: Self::Monitor) -> bool {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_playback_source_has_video(monitor) }
    }

    fn decoupled(&mut self, source: Self::Source) -> bool {
        // SAFETY: a source the adapter handed out.
        unsafe { wasapi_playback_decoupled(source) }
    }

    fn get_buffer(&mut self, playback: Self::Playback) -> i32 {
        // SAFETY: the call's playback, with its monitor's render client.
        unsafe { wasapi_playback_get_buffer(playback) }
    }

    fn apply_volume(&mut self, playback: Self::Playback, volume: f32) {
        // SAFETY: the call's playback, after `resample()`.
        unsafe { wasapi_playback_apply_volume(playback, volume) };
    }

    fn copy_to_output(&mut self, playback: Self::Playback) {
        // SAFETY: the call's playback, after `get_buffer()`.
        unsafe { wasapi_playback_copy_to_output(playback) };
    }

    fn release_buffer(&mut self, playback: Self::Playback) -> i32 {
        // SAFETY: the call's playback, after `get_buffer()`.
        unsafe { wasapi_playback_release_buffer(playback) }
    }

    fn stream_lost(&mut self, monitor: Self::Monitor) -> bool {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_playback_stream_lost(monitor) }
    }

    fn set_stream_lost(&mut self, monitor: Self::Monitor, lost: bool) {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_playback_set_stream_lost(monitor, lost) };
    }

    fn log_stream_lost(&mut self, monitor: Self::Monitor, call: StreamCall, hr: i32) {
        // `enum wasapi_playback_call`.
        let call = match call {
            StreamCall::GetCurrentPadding => 0,
            StreamCall::GetBuffer => 1,
            StreamCall::ReleaseBuffer => 2,
        };
        // SAFETY: a monitor the adapter returned, with its source set.
        unsafe { wasapi_playback_log_stream_lost(monitor, call, hr) };
    }

    fn log_plays_again(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned, with its source set.
        unsafe { wasapi_playback_log_plays_again(monitor) };
    }

    fn retry(&mut self, monitor: Self::Monitor) -> Retry {
        // SAFETY: a monitor the adapter returned; this call holds its lock.
        unsafe {
            Retry {
                wait_ns: wasapi_monitor_retry_wait(monitor),
                at_ns: wasapi_monitor_retry_at(monitor),
            }
        }
    }

    fn set_retry(&mut self, monitor: Self::Monitor, retry: Retry) {
        // SAFETY: a monitor the adapter returned; this call holds its lock.
        unsafe { wasapi_monitor_set_retry(monitor, retry.wait_ns, retry.at_ns) };
    }

    fn last_frame_ts(&mut self, monitor: Self::Monitor) -> u64 {
        // SAFETY: a monitor the adapter returned; the adapter returns the
        // address of its live source's aligned `uint64_t last_frame_ts`,
        // which the video thread stores atomically (#7089).
        unsafe { AtomicU64::from_ptr(wasapi_playback_last_frame_ts(monitor).cast_mut()) }
            .load(Ordering::Relaxed)
    }

    fn now_ns(&mut self) -> u64 {
        // SAFETY: no argument.
        unsafe { wasapi_playback_now_ns() }
    }

    fn stale(&mut self, monitor: Self::Monitor, cur_time: u64) -> bool {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_playback_stale(monitor, cur_time) }
    }

    fn deque_clear(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_playback_deque_clear(monitor) };
    }

    fn sync_offset(&mut self, monitor: Self::Monitor) -> i64 {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_playback_sync_offset(monitor) }
    }

    fn push_packet(&mut self, playback: Self::Playback, ts: u64) {
        // SAFETY: the call's playback, after `resample()`.
        unsafe { wasapi_playback_push_packet(playback, ts) };
    }

    fn track_video_ts(&mut self, playback: Self::Playback, last_frame_ts: u64) {
        // SAFETY: the call's playback, after `push_packet()`.
        unsafe { wasapi_playback_track_video_ts(playback, last_frame_ts) };
    }

    fn queue_size(&mut self, monitor: Self::Monitor) -> usize {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_playback_queue_size(monitor) }
    }

    fn peek_ts(&mut self, monitor: Self::Monitor) -> u64 {
        // SAFETY: a monitor the adapter returned, with a queued packet.
        unsafe { wasapi_playback_peek_ts(monitor) }
    }

    fn pad_ns(&mut self, monitor: Self::Monitor, pad: u32) -> u64 {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_playback_pad_ns(monitor, pad) }
    }

    fn time_since_prev(&mut self, monitor: Self::Monitor) -> u64 {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_playback_time_since_prev(monitor) }
    }

    fn pop_packet(&mut self, playback: Self::Playback) {
        // SAFETY: the call's playback, with a queued packet.
        unsafe { wasapi_playback_pop_packet(playback) };
    }
}

/// `on_audio_playback()`: the capture callback libobs runs for every packet of
/// a monitored source, one `struct audio_monitor *` per monitor.
///
/// # Safety
///
/// `param` is the `struct audio_monitor *` the adapter registered as the
/// callback's parameter, `source` the `obs_source_t *` libobs passes with it,
/// and `audio_data` a live `const struct audio_data *` for the call; the C
/// dereferences all three.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn on_audio_playback(
    param: *mut c_void,
    source: *mut c_void,
    audio_data: *const c_void,
    _muted: bool,
) {
    if param.is_null() || audio_data.is_null() {
        return;
    }
    // SAFETY: the C callback's packet, live for this call.
    let audio = unsafe { audio(audio_data) };
    wasapi_playback::on_audio_playback(&mut Adapter, param, source, audio);
}
