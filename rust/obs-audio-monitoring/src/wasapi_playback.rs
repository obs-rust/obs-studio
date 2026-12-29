//! Safe core of the playback half of the Windows WASAPI audio monitor
//! (#6800, unit C): `on_audio_playback()` and `process_audio_delay()` of
//! `libobs/audio-monitoring/win32/wasapi-output.c.h`.
//!
//! `on_audio_playback()` is the capture callback libobs runs for every packet
//! of a monitored source: it takes the monitor's playback lock, skips the
//! packet unless the source is still active and the stream is open, resamples
//! the packet, holds it back while it runs ahead of the source's video, and
//! otherwise writes it to the device with the source's volume. Every branch
//! that loses the stream frees it for a reconnect, and every path gives the
//! lock and the call's `struct wasapi_playback` back. The first loss is logged
//! with its HRESULT; the next ones are not until a packet has played (#8000).
//!
//! After the first loss the next packet opens the stream again. If that fails
//! too, packets are dropped until [`Retry`]'s wait is over.
//!
//! `process_audio_delay()` is the delay queue's decision for one packet: the
//! stale cut, the packet's timestamp with the source's sync offset, the video
//! stall tracker, and then the front packet's verdict — hold the packet while
//! the audio rushes, cut it while it drags and more is queued, play it
//! otherwise.
//!
//! What the core owns is every branch, their order and the values they pass.
//! What it does not own is the monitor, its COM objects, the resampler, the
//! delay deque and the call's C locals: they stay behind [`Host`], whose
//! shipped implementation (`ffi/wasapi_playback.rs` over
//! `audio-monitoring/win32/wasapi-output-adapter.c.h`) keeps every pointer on
//! its side of the ABI. The delay decisions themselves are
//! [`crate::monitor_delay`]'s, which the host applies to the fields it holds,
//! as the C's `audio_monitor_delay_*()` calls do.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

use crate::monitor_delay::{self, Verdict};
use crate::wasapi_retry::Retry;

/// `EPSILON` of `graphics/math-defs.h`: the volume is 1 within this.
pub const EPSILON: f32 = 1e-4;

/// `close_float()` of `graphics/math-defs.h`: `fabsf(f1 - f2) <= precision`.
#[must_use]
pub fn close_float(f1: f32, f2: f32, precision: f32) -> bool {
    (f1 - f2).abs() <= precision
}

/// `const struct audio_data *`: the source's packet, without the pointer.
/// `data` is the C's `data[MAX_AV_PLANES]` and `frames` its `uint32_t`.
#[derive(Clone, Copy)]
pub struct Audio<'a> {
    /// `audio_data->data`, the packet's planes.
    pub planes: &'a [*mut u8],
    /// `audio_data->frames`.
    pub frames: u32,
    /// `audio_data->timestamp`.
    pub timestamp: u64,
}

/// The COM call whose failure lost the stream, in the order of the C's
/// `enum wasapi_playback_call`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamCall {
    /// `IAudioClient::GetCurrentPadding()`.
    GetCurrentPadding,
    /// `IAudioRenderClient::GetBuffer()`.
    GetBuffer,
    /// `IAudioRenderClient::ReleaseBuffer()`.
    ReleaseBuffer,
}

/// The C state the playback rules run on. Each method is one call of
/// `wasapi-output-adapter.c.h`, and the ones that read a COM object, the
/// source or the monitor name that read.
pub trait Host {
    /// `struct audio_monitor *`.
    type Monitor: Copy;
    /// `obs_source_t *`.
    type Source: Copy;
    /// `struct wasapi_playback *`: this call's C locals.
    type Playback: Copy;

    /// `wasapi_playback_create(monitor)`: the call's locals, which
    /// [`destroy_playback()`](Host::destroy_playback) gives back.
    fn create_playback(&mut self, monitor: Self::Monitor) -> Self::Playback;
    /// `wasapi_playback_destroy(playback)`, which accepts NULL in the C.
    fn destroy_playback(&mut self, playback: Self::Playback);
    /// `TryAcquireSRWLockExclusive(&monitor->playback_mutex)`.
    fn try_lock(&mut self, monitor: Self::Monitor) -> bool;
    /// `ReleaseSRWLockExclusive(&monitor->playback_mutex)`.
    fn unlock(&mut self, monitor: Self::Monitor);
    /// `os_atomic_load_long(&source->activate_refs)`.
    fn activate_refs(&mut self, source: Self::Source) -> i64;
    /// `source->user_volume`.
    fn user_volume(&mut self, source: Self::Source) -> f32;
    /// `monitor->client != NULL`.
    fn has_client(&mut self, monitor: Self::Monitor) -> bool;
    /// Copies `obs->audio.monitoring_device_id` with `monitoring_mutex` held,
    /// called with `playback_mutex` not held (#8045).
    fn monitoring_device_id(&mut self, monitor: Self::Monitor) -> Option<Vec<u8>>;
    /// `monitor->ignore`.
    fn is_ignored(&mut self, monitor: Self::Monitor) -> bool;
    /// `monitor->playback_epoch`.
    fn playback_epoch(&mut self, monitor: Self::Monitor) -> u64;
    /// `audio_monitor_init_wasapi_with_id(monitor, id)`: the lifecycle
    /// core's open over an owned device-id snapshot, called with the playback
    /// lock held.
    fn init_wasapi_with_id(&mut self, monitor: Self::Monitor, id: Option<&[u8]>) -> bool;
    /// `audio_monitor_free_for_reconnect(monitor)`: the stream is dropped and
    /// the monitor kept, so the next packet opens it again.
    fn free_for_reconnect(&mut self, monitor: Self::Monitor);
    /// `audio_resampler_resample()` into the call's planes and frame count.
    fn resample(&mut self, playback: Self::Playback, audio: Audio<'_>) -> bool;
    /// `audio_data->timestamp - playback->ts_offset`.
    fn audio_ts(&mut self, playback: Self::Playback, audio: Audio<'_>) -> u64;
    /// `monitor->client->lpVtbl->GetCurrentPadding()`, which also stores the
    /// pad [`pad()`](Host::pad) reads.
    fn get_current_padding(&mut self, playback: Self::Playback) -> i32;
    /// The pad the last `GetCurrentPadding()` read.
    fn pad(&mut self, playback: Self::Playback) -> u32;
    /// `monitor->source_has_video`.
    fn source_has_video(&mut self, monitor: Self::Monitor) -> bool;
    /// `source->async_unbuffered && source->async_decoupled`.
    fn decoupled(&mut self, source: Self::Source) -> bool;
    /// `monitor->render->lpVtbl->GetBuffer()` into the call's output.
    fn get_buffer(&mut self, playback: Self::Playback) -> i32;
    /// `resample_data[0] *= volume` over the call's frame count and channels.
    fn apply_volume(&mut self, playback: Self::Playback, volume: f32);
    /// `memcpy(output, resample_data[0], frames * channels * sizeof(float))`.
    fn copy_to_output(&mut self, playback: Self::Playback);
    /// `monitor->render->lpVtbl->ReleaseBuffer()`.
    fn release_buffer(&mut self, playback: Self::Playback) -> i32;
    /// `monitor->stream_lost`: the loss is logged and nothing has played since.
    fn stream_lost(&mut self, monitor: Self::Monitor) -> bool;
    /// Stores `monitor->stream_lost`.
    fn set_stream_lost(&mut self, monitor: Self::Monitor, lost: bool);
    /// The warning that names the failed call and its HRESULT.
    fn log_stream_lost(&mut self, monitor: Self::Monitor, call: StreamCall, hr: i32);
    /// The line for the first packet that plays after a logged loss.
    fn log_plays_again(&mut self, monitor: Self::Monitor);
    /// When the monitor may open its device again.
    fn retry(&mut self, monitor: Self::Monitor) -> Retry;
    /// Stores [`retry()`](Host::retry).
    fn set_retry(&mut self, monitor: Self::Monitor, retry: Retry);

    /// `monitor->source->last_frame_ts`.
    fn last_frame_ts(&mut self, monitor: Self::Monitor) -> u64;
    /// `os_gettime_ns()`.
    fn now_ns(&mut self) -> u64;
    /// `audio_monitor_delay_stale(&monitor->last_recv_time, cur_time)`, which
    /// stores `cur_time` either way.
    fn stale(&mut self, monitor: Self::Monitor, cur_time: u64) -> bool;
    /// `deque_free(&monitor->delay_buffer)`.
    fn deque_clear(&mut self, monitor: Self::Monitor);
    /// `obs_source_get_sync_offset(monitor->source)`.
    fn sync_offset(&mut self, monitor: Self::Monitor) -> i64;
    /// The packet's timestamp, its frame count and its samples at the back of
    /// the delay queue.
    fn push_packet(&mut self, playback: Self::Playback, ts: u64);
    /// `audio_monitor_track_video_ts()` for the packet the call pushed.
    fn track_video_ts(&mut self, playback: Self::Playback, last_frame_ts: u64);
    /// `monitor->delay_buffer.size`.
    fn queue_size(&mut self, monitor: Self::Monitor) -> usize;
    /// The front packet's timestamp.
    fn peek_ts(&mut self, monitor: Self::Monitor) -> u64;
    /// `util_mul_div64(pad, 1000000000, monitor->sample_rate)`.
    fn pad_ns(&mut self, monitor: Self::Monitor, pad: u32) -> u64;
    /// `monitor->time_since_prev`.
    fn time_since_prev(&mut self, monitor: Self::Monitor) -> u64;
    /// Pops the front packet into the call's scratch buffer and makes it the
    /// call's output.
    fn pop_packet(&mut self, playback: Self::Playback);
}

/// `process_audio_delay()`: whether the call plays the front packet now.
///
/// `playback` is the call's C locals, whose monitor is `monitor`; `ts` is the
/// packet's timestamp and `pad` the device padding `GetCurrentPadding()` read.
pub fn process_audio_delay<H: Host>(
    host: &mut H,
    monitor: H::Monitor,
    playback: H::Playback,
    ts: u64,
    pad: u32,
) -> bool {
    let last_frame_ts = host.last_frame_ts(monitor);
    let cur_time = host.now_ns();

    // cut off audio if long-since leftover audio in delay buffer
    if host.stale(monitor, cur_time) {
        host.deque_clear(monitor);
    }

    // Signed offsets intentionally wrap in the unsigned timestamp domain.
    let ts = ts.wrapping_add(host.sync_offset(monitor).cast_unsigned());

    host.push_packet(playback, ts);
    host.track_video_ts(playback, last_frame_ts);

    while host.queue_size(monitor) != 0 {
        let cur_ts = host.peek_ts(monitor);
        let diff = monitor_delay::diff(cur_ts, host.pad_ns(monitor, pad), last_frame_ts).diff;
        let bad_diff = monitor_delay::unsynced(last_frame_ts, diff)
            || monitor_delay::stalled(host.time_since_prev(monitor));
        let verdict = monitor_delay::judge(bad_diff, diff);

        // delay audio if rushing
        if verdict == Verdict::Hold {
            return false;
        }

        host.pop_packet(playback);

        // cut audio if dragging
        if verdict == Verdict::Drag && host.queue_size(monitor) != 0 {
            continue;
        }

        return true;
    }

    false
}

/// One more failure since a packet last played: the next try has to wait.
fn wait_longer<H: Host>(host: &mut H, monitor: H::Monitor) {
    let retry = host.retry(monitor).after_failure(host.now_ns());
    host.set_retry(monitor, retry);
}

/// `on_audio_playback()`: the capture callback for one packet.
///
/// `muted` is not read: the C marks it `UNUSED_PARAMETER`, because the
/// source's volume, not the mute flag, decides what is applied.
pub fn on_audio_playback<H: Host>(
    host: &mut H,
    monitor: H::Monitor,
    source: H::Source,
    audio: Audio<'_>,
) {
    if !host.try_lock(monitor) {
        return;
    }

    let mut playback = None;
    let mut drop_stream = false;
    let mut lost = None;

    'call: {
        if host.activate_refs(source) == 0 {
            break 'call;
        }

        while !host.has_client(monitor) {
            if host.is_ignored(monitor) {
                break 'call;
            }
            let retry = host.retry(monitor);
            if retry != Retry::NONE && retry.too_early(host.now_ns()) {
                break 'call;
            }
            let epoch = host.playback_epoch(monitor);
            host.unlock(monitor);
            let id = host.monitoring_device_id(monitor);
            if !host.try_lock(monitor) {
                return;
            }
            if host.has_client(monitor) {
                break;
            }
            if host.is_ignored(monitor) {
                break 'call;
            }
            if host.playback_epoch(monitor) != epoch {
                continue;
            }
            if !host.init_wasapi_with_id(monitor, id.as_deref()) {
                host.set_stream_lost(monitor, true);
                wait_longer(host, monitor);
                drop_stream = true;
                break 'call;
            }
        }

        let locals = host.create_playback(monitor);
        playback = Some(locals);

        if !host.resample(locals, audio) {
            break 'call;
        }

        let hr = host.get_current_padding(locals);
        if hr < 0 {
            lost = Some((StreamCall::GetCurrentPadding, hr));
            break 'call;
        }

        if host.source_has_video(monitor) && !host.decoupled(source) {
            let ts = host.audio_ts(locals, audio);
            let pad = host.pad(locals);
            if !process_audio_delay(host, monitor, locals, ts, pad) {
                break 'call;
            }
        }

        let hr = host.get_buffer(locals);
        if hr < 0 {
            lost = Some((StreamCall::GetBuffer, hr));
            break 'call;
        }

        // apply volume
        let vol = host.user_volume(source);
        if !close_float(vol, 1.0, EPSILON) {
            host.apply_volume(locals, vol);
        }
        host.copy_to_output(locals);

        let hr = host.release_buffer(locals);
        if hr < 0 {
            lost = Some((StreamCall::ReleaseBuffer, hr));
            break 'call;
        }
        if host.stream_lost(monitor) {
            host.set_stream_lost(monitor, false);
            host.set_retry(monitor, Retry::NONE);
            host.log_plays_again(monitor);
        }
    }

    if let Some((call, hr)) = lost {
        if host.stream_lost(monitor) {
            wait_longer(host, monitor);
        } else {
            host.set_stream_lost(monitor, true);
            host.log_stream_lost(monitor, call, hr);
        }
    }
    if drop_stream || lost.is_some() {
        host.free_for_reconnect(monitor);
    }
    if let Some(locals) = playback {
        host.destroy_playback(locals);
    }
    host.unlock(monitor);
}
